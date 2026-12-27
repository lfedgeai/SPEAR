//! Gateway trigger submission / 网关触发提交。
use super::{
    admission::{prepare_gateway_trigger_admission, GatewayTriggerAdmissionError},
    GatewayState,
};
use crate::proto::sms::{GetExecutionRequest, Task};
use crate::sms::session_trigger_store::{
    GatewayFailureClass, GatewayTriggerCallKind, TriggerSourceKind,
};
use std::{collections::HashMap, time::Duration};
use tonic::Request;
use tracing::warn;
use uuid::Uuid;
const EXECUTION_START_TIMEOUT: Duration = Duration::from_secs(10);
const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Result returned after a gateway trigger has been submitted successfully.
/// gateway trigger 成功提交后的返回结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SubmittedGatewayTrigger {
    pub trigger_id: String,
    pub execution_id: String,
}

/// Structured submit errors surfaced by explicit gateway trigger entry points.
/// 显式 gateway trigger 入口暴露的结构化提交错误。
#[derive(Debug)]
pub(crate) enum GatewayTriggerSubmitError {
    Admission(GatewayTriggerAdmissionError),
    InvalidTriggerShape(String),
    UnsupportedCallKind(String),
    ExecutionStartFailed(String),
    InvokeFailed(String),
}

impl GatewayTriggerSubmitError {
    /// Stable error code exposed to HTTP clients and logs.
    /// 暴露给 HTTP 客户端和日志的稳定错误码。
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Admission(error) => error.code(),
            Self::InvalidTriggerShape(_) => "INVALID_TRIGGER_SHAPE",
            Self::UnsupportedCallKind(_) => "UNSUPPORTED_TRIGGER_CALL_KIND",
            Self::ExecutionStartFailed(_) => "EXECUTION_START_FAILED",
            Self::InvokeFailed(_) => "INVOKE_FAILED",
        }
    }

    /// Human-readable message used by HTTP surfaces.
    /// 供 HTTP 暴露面使用的人类可读错误信息。
    pub(crate) fn message(&self) -> String {
        match self {
            Self::Admission(error) => error.message(),
            Self::InvalidTriggerShape(message)
            | Self::UnsupportedCallKind(message)
            | Self::ExecutionStartFailed(message)
            | Self::InvokeFailed(message) => message.clone(),
        }
    }
}

/// Validate the logical trigger shape before admission or invoke work starts.
/// 在进入 admission 或 invoke 之前校验 trigger 的逻辑形状是否合法。
fn validate_gateway_trigger_strategy(
    source: TriggerSourceKind,
    session_id: Option<&str>,
    call_kind: GatewayTriggerCallKind,
) -> Result<(), GatewayTriggerSubmitError> {
    match (source, session_id) {
        (TriggerSourceKind::Session, None) => {
            return Err(GatewayTriggerSubmitError::InvalidTriggerShape(
                "session trigger must carry session_id".to_string(),
            ));
        }
        (
            TriggerSourceKind::Schedule | TriggerSourceKind::Webhook | TriggerSourceKind::System,
            Some(_),
        ) => {
            return Err(GatewayTriggerSubmitError::InvalidTriggerShape(
                "detached trigger must not carry session_id".to_string(),
            ));
        }
        _ => {}
    }

    if source == TriggerSourceKind::Session && call_kind != GatewayTriggerCallKind::DefaultEntry {
        return Err(GatewayTriggerSubmitError::UnsupportedCallKind(
            "session trigger currently supports default_entry only".to_string(),
        ));
    }

    Ok(())
}
pub(crate) async fn submit_gateway_trigger_for_task(
    state: &GatewayState,
    task: &Task,
    source: TriggerSourceKind,
    session_id: Option<&str>,
    function_name: &str,
) -> Result<SubmittedGatewayTrigger, GatewayTriggerSubmitError> {
    let task_id = task.task_id.as_str();
    let request_id = Uuid::new_v4().to_string();
    let execution_id = Uuid::new_v4().to_string();
    let call_kind = GatewayTriggerCallKind::from_function_name(function_name);
    validate_gateway_trigger_strategy(source, session_id, call_kind)?;
    let trigger = state.session_trigger_store.create_trigger(
        session_id,
        task_id,
        source,
        call_kind,
        function_name,
        0,
    );

    let admission = match prepare_gateway_trigger_admission(state, task, call_kind).await {
        Ok(plan) => plan,
        Err(error) => {
            let message = error.message();
            state.session_trigger_store.mark_trigger_failed(
                &trigger.trigger_id,
                error.failure_class(),
                &message,
            );
            return Err(GatewayTriggerSubmitError::Admission(error));
        }
    };

    for node in admission {
        match invoke_on_node(
            &node.ip_address,
            node.port,
            task_id,
            &request_id,
            &execution_id,
            source,
            session_id,
            &trigger.trigger_id,
            call_kind,
            function_name,
        )
        .await
        {
            Ok(_) => {
                if let Err(error) = wait_execution_visible(state, &execution_id).await {
                    state.session_trigger_store.mark_trigger_failed(
                        &trigger.trigger_id,
                        GatewayFailureClass::ExecutionStartFailed,
                        &error,
                    );
                    return Err(GatewayTriggerSubmitError::ExecutionStartFailed(error));
                }
                state
                    .session_trigger_store
                    .mark_trigger_submitted(&trigger.trigger_id, &execution_id);
                return Ok(SubmittedGatewayTrigger {
                    trigger_id: trigger.trigger_id,
                    execution_id,
                });
            }
            Err(e) => {
                warn!(
                    task_id = %task_id,
                    node_uuid = %node.uuid,
                    error = %e,
                    "endpoint gateway invoke on idle-instance node failed, trying next candidate"
                );
            }
        }
    }

    let message = "all idle-instance nodes failed".to_string();
    state.session_trigger_store.mark_trigger_failed(
        &trigger.trigger_id,
        GatewayFailureClass::InvokeFailed,
        &message,
    );
    Err(GatewayTriggerSubmitError::InvokeFailed(message))
}

async fn invoke_on_node(
    ip_address: &str,
    port: i32,
    task_id: &str,
    request_id: &str,
    execution_id: &str,
    source: TriggerSourceKind,
    session_id: Option<&str>,
    trigger_id: &str,
    call_kind: GatewayTriggerCallKind,
    function_name: &str,
) -> Result<(), String> {
    use crate::proto::spearlet::{
        invocation_service_client::InvocationServiceClient, ExecutionMode, InvokeRequest, Payload,
    };

    let url = format!("http://{}:{}", ip_address, port);
    let channel = tonic::transport::Channel::from_shared(url)
        .map_err(|e| format!("invalid node url: {e}"))?
        .connect_lazy();
    let mut invc = InvocationServiceClient::new(channel);

    let req = InvokeRequest {
        invocation_id: request_id.to_string(),
        execution_id: execution_id.to_string(),
        task_id: task_id.to_string(),
        function_name: function_name.to_string(),
        input: Some(Payload {
            content_type: "application/octet-stream".to_string(),
            data: Vec::new(),
        }),
        headers: HashMap::new(),
        environment: HashMap::new(),
        timeout_ms: 0,
        session_id: session_id.unwrap_or_default().to_string(),
        mode: ExecutionMode::Async as i32,
        force_new_instance: false,
        metadata: HashMap::from([
            ("spear.endpoint_gateway".to_string(), "true".to_string()),
            (
                "spear.trigger_source".to_string(),
                source.as_str().to_string(),
            ),
            (
                "spear.trigger_call_kind".to_string(),
                call_kind.as_str().to_string(),
            ),
            (
                "spear.trigger_requires_bootstrap".to_string(),
                call_kind.requires_bootstrapped_instance().to_string(),
            ),
            ("spear.trigger_id".to_string(), trigger_id.to_string()),
        ]),
    };

    tokio::time::timeout(UPSTREAM_CONNECT_TIMEOUT, invc.invoke(req))
        .await
        .map_err(|_| "invoke timeout".to_string())?
        .map_err(|e| format!("invoke error: {e}"))?;

    Ok(())
}

async fn wait_execution_visible(state: &GatewayState, execution_id: &str) -> Result<(), String> {
    wait_visible(EXECUTION_START_TIMEOUT, || async {
        state
            .execution_index_client
            .clone()
            .get_execution(Request::new(GetExecutionRequest {
                execution_id: execution_id.to_owned(),
            }))
            .await
            .map(|r| r.into_inner().found)
            .map_err(|e| format!("execution_index error: {e}"))
    })
    .await
}

// Bound the entire wait, including a stalled RPC. / 截止时间涵盖整个等待，包括阻塞的 RPC。
async fn wait_visible<F: std::future::Future<Output = Result<bool, String>>>(
    budget: Duration,
    mut lookup: impl FnMut() -> F,
) -> Result<(), String> {
    tokio::time::timeout(budget, async {
        loop {
            if lookup().await? {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .map_err(|_| "execution not visible in time".to_owned())?
}

#[cfg(test)]
mod tests;
