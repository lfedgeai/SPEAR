//! Gateway trigger submission HTTP handlers for SPEAR Metadata Server
//! SPEAR 元数据服务器的 gateway trigger 提交 HTTP 处理器
//!
//! These handlers expose explicit non-session trigger entry points that reuse the same
//! idle-instance-first admission and invoke semantics as the endpoint gateway.
//! 这些处理器暴露显式的非 session trigger 入口，并复用与 endpoint gateway 相同的
//! idle-instance-first admission 与 invoke 语义。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use serde::{Deserialize, Serialize};
use tonic::Request;

use super::common::ErrorResponse;
use crate::proto::sms::GetTaskRequest;
use crate::sms::gateway::admission::GatewayTriggerAdmissionError;
use crate::sms::gateway::trigger::{submit_gateway_trigger_for_task, GatewayTriggerSubmitError};
use crate::sms::gateway::GatewayState;
use crate::sms::session_trigger_store::{GatewayTriggerCallKind, TriggerSourceKind};

/// Public response returned after submitting an explicit gateway trigger.
/// 显式 gateway trigger 提交成功后返回的公开响应。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SubmitGatewayTriggerResponse {
    pub trigger_id: String,
    pub session_id: Option<String>,
    pub task_id: String,
    pub source: String,
    pub call_kind: String,
    pub requires_bootstrapped_instance: bool,
    pub function_name: String,
    pub timeout_ms: i64,
    pub status: String,
    pub execution_id: String,
}

/// Public request accepted by explicit detached gateway trigger endpoints.
/// 显式 detached gateway trigger 入口接受的公开请求。
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SubmitGatewayTriggerRequest {
    pub target_function: Option<String>,
}

/// Submit one explicit `system` trigger for the task.
/// 为某个任务提交一次显式 `system` trigger。
pub async fn submit_task_system_trigger(
    State(gateway_state): State<GatewayState>,
    Path(task_id): Path<String>,
    request: Option<Json<SubmitGatewayTriggerRequest>>,
) -> Result<(StatusCode, Json<SubmitGatewayTriggerResponse>), (StatusCode, Json<ErrorResponse>)> {
    submit_task_detached_trigger(
        gateway_state,
        task_id,
        TriggerSourceKind::System,
        request.map(|Json(payload)| payload).unwrap_or_default(),
    )
    .await
}

/// Submit one explicit `schedule` trigger for the task.
/// 为某个任务提交一次显式 `schedule` trigger。
pub async fn submit_task_schedule_trigger(
    State(gateway_state): State<GatewayState>,
    Path(task_id): Path<String>,
    request: Option<Json<SubmitGatewayTriggerRequest>>,
) -> Result<(StatusCode, Json<SubmitGatewayTriggerResponse>), (StatusCode, Json<ErrorResponse>)> {
    submit_task_detached_trigger(
        gateway_state,
        task_id,
        TriggerSourceKind::Schedule,
        request.map(|Json(payload)| payload).unwrap_or_default(),
    )
    .await
}

/// Submit one explicit `webhook` trigger for the task.
/// 为某个任务提交一次显式 `webhook` trigger。
pub async fn submit_task_webhook_trigger(
    State(gateway_state): State<GatewayState>,
    Path(task_id): Path<String>,
    request: Option<Json<SubmitGatewayTriggerRequest>>,
) -> Result<(StatusCode, Json<SubmitGatewayTriggerResponse>), (StatusCode, Json<ErrorResponse>)> {
    submit_task_detached_trigger(
        gateway_state,
        task_id,
        TriggerSourceKind::Webhook,
        request.map(|Json(payload)| payload).unwrap_or_default(),
    )
    .await
}

/// Submit one explicit detached trigger for the task.
/// 为某个任务提交一次显式的 detached trigger。
async fn submit_task_detached_trigger(
    gateway_state: GatewayState,
    task_id: String,
    source: TriggerSourceKind,
    request: SubmitGatewayTriggerRequest,
) -> Result<(StatusCode, Json<SubmitGatewayTriggerResponse>), (StatusCode, Json<ErrorResponse>)> {
    let (call_kind, function_name) = resolve_trigger_target_function(&request)?;
    let task = load_task_for_gateway_trigger(&gateway_state, &task_id).await?;
    let submitted =
        submit_gateway_trigger_for_task(&gateway_state, &task, source, None, &function_name)
            .await
            .map_err(gateway_trigger_submit_error_response)?;

    Ok((
        StatusCode::ACCEPTED,
        Json(SubmitGatewayTriggerResponse {
            trigger_id: submitted.trigger_id,
            session_id: None,
            task_id,
            source: source.as_str().to_string(),
            call_kind: call_kind.as_str().to_string(),
            requires_bootstrapped_instance: call_kind.requires_bootstrapped_instance(),
            function_name,
            timeout_ms: 0,
            status: "submitted".to_string(),
            execution_id: submitted.execution_id,
        }),
    ))
}

/// Resolve the public detached-trigger target function into the internal invocation function.
/// 将公开 detached-trigger 请求中的目标函数解析为内部实际调用的函数名。
fn resolve_trigger_target_function(
    request: &SubmitGatewayTriggerRequest,
) -> Result<(GatewayTriggerCallKind, String), (StatusCode, Json<ErrorResponse>)> {
    let Some(target_function) = request.target_function.as_deref() else {
        return Ok((
            GatewayTriggerCallKind::DefaultEntry,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME.to_string(),
        ));
    };
    let normalized = target_function.trim();
    if normalized.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "INVALID_TARGET_FUNCTION".to_string(),
                message: "target_function must not be empty".to_string(),
            }),
        ));
    }
    Ok((
        GatewayTriggerCallKind::from_function_name(normalized),
        normalized.to_string(),
    ))
}

/// Load a task before explicit trigger submission so the handler can reuse the task-scoped
/// admission and invoke helpers.
/// 在显式 trigger 提交前加载任务，以便 handler 复用 task 级 admission 和 invoke helper。
async fn load_task_for_gateway_trigger(
    gateway_state: &GatewayState,
    task_id: &str,
) -> Result<crate::proto::sms::Task, (StatusCode, Json<ErrorResponse>)> {
    let request = Request::new(GetTaskRequest {
        task_id: task_id.to_string(),
    });
    match gateway_state.task_client.clone().get_task(request).await {
        Ok(response) => {
            let resp = response.into_inner();
            let Some(task) = resp.item.and_then(|item| item.task) else {
                return Err((
                    StatusCode::NOT_FOUND,
                    Json(ErrorResponse {
                        error: "TASK_NOT_FOUND".to_string(),
                        message: "Task not found".to_string(),
                    }),
                ));
            };
            Ok(task)
        }
        Err(error) => Err((
            StatusCode::BAD_GATEWAY,
            Json(ErrorResponse {
                error: "GET_TASK_FAILED".to_string(),
                message: format!("Failed to get task: {error}"),
            }),
        )),
    }
}

/// Convert a structured gateway trigger submit error into the public HTTP error surface.
/// 将结构化 gateway trigger 提交错误转换为公开 HTTP 错误返回。
fn gateway_trigger_submit_error_response(
    error: GatewayTriggerSubmitError,
) -> (StatusCode, Json<ErrorResponse>) {
    (
        error.http_status(),
        Json(ErrorResponse {
            error: error.code().to_string(),
            message: error.message(),
        }),
    )
}

impl GatewayTriggerAdmissionError {
    /// HTTP status used by the connect admission path.
    /// connect admission 路径使用的 HTTP 状态码。
    pub(super) fn http_status(&self) -> StatusCode {
        match self {
            Self::ExecutionIndex(_) | Self::NodeLookup(_) => StatusCode::BAD_GATEWAY,
            Self::NoIdleInstance | Self::NoBootstrappedIdleInstance | Self::NoReadyNode => {
                StatusCode::SERVICE_UNAVAILABLE
            }
        }
    }
}
impl GatewayTriggerSubmitError {
    /// HTTP status used by explicit trigger submission APIs.
    /// 显式 trigger 提交 API 使用的 HTTP 状态码。
    pub(crate) fn http_status(&self) -> StatusCode {
        match self {
            Self::Admission(error) => error.http_status(),
            Self::InvalidTriggerShape(_) | Self::UnsupportedCallKind(_) => StatusCode::BAD_REQUEST,
            Self::ExecutionStartFailed(_) => StatusCode::BAD_GATEWAY,
            Self::InvokeFailed(_) => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_trigger_submit_error_response_preserves_status_and_code() {
        let (status, body) = gateway_trigger_submit_error_response(
            GatewayTriggerSubmitError::InvokeFailed("all idle-instance nodes failed".to_string()),
        );
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body.error, "INVOKE_FAILED");
        assert_eq!(body.message, "all idle-instance nodes failed");
    }

    #[test]
    fn detached_trigger_response_uses_requested_source() {
        let response = SubmitGatewayTriggerResponse {
            trigger_id: "trigger-1".to_string(),
            session_id: None,
            task_id: "task-1".to_string(),
            source: TriggerSourceKind::Schedule.as_str().to_string(),
            call_kind: GatewayTriggerCallKind::DefaultEntry.as_str().to_string(),
            requires_bootstrapped_instance: false,
            function_name: crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME.to_string(),
            timeout_ms: 0,
            status: "submitted".to_string(),
            execution_id: "exe-1".to_string(),
        };
        assert_eq!(response.source, "schedule");
        assert_eq!(response.call_kind, "default_entry");
        assert!(!response.requires_bootstrapped_instance);
        assert_eq!(response.session_id, None);
    }

    #[test]
    fn resolve_trigger_target_function_defaults_to_entry_function() {
        let request = SubmitGatewayTriggerRequest::default();
        let (call_kind, function_name) = resolve_trigger_target_function(&request).unwrap();
        assert_eq!(call_kind, GatewayTriggerCallKind::DefaultEntry);
        assert_eq!(
            function_name,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME
        );
    }

    #[test]
    fn resolve_trigger_target_function_accepts_explicit_non_main_target() {
        let request = SubmitGatewayTriggerRequest {
            target_function: Some("handle_event".to_string()),
        };
        let (call_kind, function_name) = resolve_trigger_target_function(&request).unwrap();
        assert_eq!(call_kind, GatewayTriggerCallKind::RemoteFunction);
        assert_eq!(function_name, "handle_event");
    }

    #[test]
    fn resolve_trigger_target_function_rejects_blank_target() {
        let request = SubmitGatewayTriggerRequest {
            target_function: Some("  ".to_string()),
        };
        let (status, body) = resolve_trigger_target_function(&request).unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.error, "INVALID_TARGET_FUNCTION");
    }

    #[test]
    fn detached_trigger_response_supports_webhook_source() {
        let response = SubmitGatewayTriggerResponse {
            trigger_id: "trigger-1".to_string(),
            session_id: None,
            task_id: "task-1".to_string(),
            source: TriggerSourceKind::Webhook.as_str().to_string(),
            call_kind: GatewayTriggerCallKind::RemoteFunction.as_str().to_string(),
            requires_bootstrapped_instance: true,
            function_name: "handle_webhook".to_string(),
            timeout_ms: 0,
            status: "submitted".to_string(),
            execution_id: "exe-1".to_string(),
        };
        assert_eq!(response.source, "webhook");
        assert_eq!(response.call_kind, "remote_function");
        assert!(response.requires_bootstrapped_instance);
        assert_eq!(response.function_name, "handle_webhook");
        assert_eq!(response.session_id, None);
    }

    #[test]
    fn resolve_trigger_target_function_keeps_default_entry_kind_for_explicit_default_name() {
        let request = SubmitGatewayTriggerRequest {
            target_function: Some(
                crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME.to_string(),
            ),
        };
        let (call_kind, function_name) = resolve_trigger_target_function(&request).unwrap();
        assert_eq!(call_kind, GatewayTriggerCallKind::DefaultEntry);
        assert_eq!(
            function_name,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME
        );
    }
}
