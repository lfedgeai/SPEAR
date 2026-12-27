//! Assignment-driven AI backend controller.
//! 基于 assignment 的 AI backend 控制器。

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use prost_types::value::Kind as ProstValueKind;
use reqwest::Client;
use tokio::time::{interval, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tonic::transport::Channel;

use crate::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient;
use crate::proto::sms::{
    AiBackendHosting, AiBackendNodeStatus, AiBackendNodeStatusRecord, BackendInfo,
    ListAiBackendAssignmentsRequest, ReportAiBackendNodeStatusesRequest,
    ResolvedAiBackendAssignment,
};
use crate::spearlet::ai::backend_assembly::{
    apply_runtime_overrides, available_backend_info, verify_backend_spec_for_runtime,
};
use crate::spearlet::ai::credential_resolver::CredentialResolver;
use crate::spearlet::ai::dynamic_backend_registry::{
    global_dynamic_backends, DynamicBackendSource,
};
use crate::spearlet::ai::remote_preflight::{default_requested_checks, preflight_remote_backend};
use crate::spearlet::backend_reporter::BackendReportTrigger;
use crate::spearlet::config::SpearletConfig;
use crate::spearlet::controller::Controller;
use crate::spearlet::local_models::llamacpp::LlamaCppSupervisor;
use crate::spearlet::local_models::runtime::LocalRuntimeKind;
use crate::spearlet::local_models::vllm::{VllmPreparedAssignment, VllmSupervisor};

/// Controller that materializes control-plane assignments into runtime backends.
/// 将控制面 assignment 落地为运行时 backend 的控制器。
pub struct BackendAssignmentController {
    config: Arc<SpearletConfig>,
    sms_channel: Channel,
    poll_interval: Duration,
    http: Client,
    llamacpp: LlamaCppSupervisor,
    vllm: VllmSupervisor,
    cancel: CancellationToken,
    backend_report_trigger: BackendReportTrigger,
}

/// Verify that control-plane assignment identity matches the attached runtime spec.
/// 校验控制面 assignment 身份与附带的运行时 spec 是否一致。
fn verify_assignment_identity(
    backend: &crate::proto::sms::AiBackendRecord,
    spec: &crate::proto::sms::BackendSpec,
) -> Result<(), String> {
    if backend.api_profile.trim() != spec.api_profile.trim() {
        return Err(format!(
            "assignment api_profile '{}' does not match spec.api_profile '{}'",
            backend.api_profile.trim(),
            spec.api_profile.trim()
        ));
    }
    if backend.provider_name.trim() != spec.provider_name.trim() {
        return Err(format!(
            "assignment provider_name '{}' does not match spec.provider_name '{}'",
            backend.provider_name.trim(),
            spec.provider_name.trim()
        ));
    }
    verify_backend_spec_for_runtime(spec)
}

/// Typed llama.cpp assignment params derived from backend metadata.
/// 从 backend metadata 派生的强类型 llama.cpp assignment 参数。
#[derive(Debug, Clone)]
struct LlamaCppAssignmentParams {
    raw: std::collections::HashMap<String, String>,
    should_pull: bool,
}

impl LlamaCppAssignmentParams {
    /// Build typed llama.cpp params from optional backend metadata.
    /// 从可选 backend metadata 构建强类型 llama.cpp 参数。
    fn from_metadata(metadata: Option<&prost_types::Struct>) -> Self {
        let raw = metadata_to_string_map(metadata);
        let should_pull = compute_llamacpp_should_pull(&raw);
        Self { raw, should_pull }
    }

    /// Borrow the raw metadata map for downstream supervisor calls.
    /// 为下游 supervisor 调用借出原始 metadata 映射。
    fn raw(&self) -> &std::collections::HashMap<String, String> {
        &self.raw
    }

    /// Whether controller reconcile expects a pull/download stage.
    /// 控制器收敛是否预期会经过拉取/下载阶段。
    fn should_pull(&self) -> bool {
        self.should_pull
    }
}

/// Typed vLLM assignment params derived from backend metadata.
/// 从 backend metadata 派生的强类型 vLLM assignment 参数。
#[derive(Debug, Clone)]
struct VllmAssignmentParams {
    raw: std::collections::HashMap<String, String>,
}

impl VllmAssignmentParams {
    /// Build typed vLLM params from spec and optional backend metadata.
    /// 基于 spec 与可选 backend metadata 构建强类型 vLLM 参数。
    fn from_spec_and_metadata(
        _spec: &crate::proto::sms::BackendSpec,
        metadata: Option<&prost_types::Struct>,
    ) -> Self {
        let raw = metadata_to_string_map(metadata);
        Self { raw }
    }

    /// Borrow the raw metadata map for downstream supervisor calls.
    /// 为下游 supervisor 调用借出原始 metadata 映射。
    fn raw(&self) -> &std::collections::HashMap<String, String> {
        &self.raw
    }
}

impl BackendAssignmentController {
    /// Create a new assignment controller.
    /// 创建新的 assignment 控制器。
    pub fn new(
        config: Arc<SpearletConfig>,
        sms_channel: Channel,
        poll_interval: Duration,
        backend_report_trigger: BackendReportTrigger,
    ) -> Arc<Self> {
        Arc::new(Self {
            http: Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .danger_accept_invalid_certs(config.ai.insecure_skip_verify)
                .build()
                .unwrap_or_else(|_| Client::new()),
            llamacpp: LlamaCppSupervisor::new(config.as_ref()),
            vllm: VllmSupervisor::new(config.as_ref()),
            config,
            sms_channel,
            poll_interval: poll_interval.max(Duration::from_secs(1)),
            cancel: CancellationToken::new(),
            backend_report_trigger,
        })
    }

    async fn run_loop(&self) {
        let node_uuid = self.config.compute_node_uuid();
        let mut ticker = interval(self.poll_interval);
        let mut backoff_ms: u64 = 200;

        loop {
            if self.cancel.is_cancelled() {
                return;
            }

            let mut client = AiBackendControlPlaneServiceClient::new(self.sms_channel.clone());
            match self.sync_once(&mut client, &node_uuid).await {
                Ok(()) => {
                    backoff_ms = 200;
                    tokio::select! { _ = self.cancel.cancelled() => return, _ = ticker.tick() => {} }
                }
                Err(error) => {
                    tracing::warn!(error = %error, node_uuid = %node_uuid, "AI backend assignment sync failed");
                    tokio::select! { _ = self.cancel.cancelled() => return, _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {} }
                    backoff_ms = (backoff_ms * 2).min(10_000);
                }
            }
        }
    }

    async fn sync_once(
        &self,
        client: &mut AiBackendControlPlaneServiceClient<Channel>,
        node_uuid: &str,
    ) -> Result<(), tonic::Status> {
        let response = client
            .list_ai_backend_assignments(ListAiBackendAssignmentsRequest {
                node_uuid: node_uuid.to_string(),
            })
            .await?
            .into_inner();

        let mut runtime_backends = Vec::new();
        let mut statuses = Vec::new();
        let mut live_local_ids = std::collections::HashSet::new();
        for assignment in response.assignments.iter() {
            let status = self
                .materialize_assignment(
                    client,
                    assignment,
                    &mut runtime_backends,
                    &mut live_local_ids,
                    node_uuid,
                )
                .await;
            if let Some(status) = status {
                statuses.push(status);
            }
        }
        self.llamacpp.stop_removed(&live_local_ids).await;

        global_dynamic_backends()
            .set_backends(DynamicBackendSource::AiControlPlane, runtime_backends);
        self.backend_report_trigger.trigger();

        client
            .report_ai_backend_node_statuses(ReportAiBackendNodeStatusesRequest {
                node_uuid: node_uuid.to_string(),
                statuses,
            })
            .await?;

        Ok(())
    }

    /// Materialize one assignment into runtime state and node status.
    /// 把单个 assignment 落地为运行时状态与节点状态。
    async fn materialize_assignment(
        &self,
        client: &mut AiBackendControlPlaneServiceClient<Channel>,
        assignment: &ResolvedAiBackendAssignment,
        runtime_backends: &mut Vec<BackendInfo>,
        live_local_ids: &mut std::collections::HashSet<String>,
        node_uuid: &str,
    ) -> Option<AiBackendNodeStatusRecord> {
        let backend = assignment.backend.as_ref()?;
        let placement = assignment.placement.as_ref()?;
        let spec = backend.spec.as_ref()?;
        let now_ms = Utc::now().timestamp_millis();

        if let Err(error) = verify_assignment_identity(backend, spec) {
            return Some(error_status_for_backend(
                backend, spec, node_uuid, now_ms, error,
            ));
        }

        let hosting =
            AiBackendHosting::try_from(backend.hosting).unwrap_or(AiBackendHosting::Unspecified);

        if hosting == AiBackendHosting::Remote {
            let mut runtime_spec = spec.clone();
            apply_runtime_overrides(
                &mut runtime_spec,
                placement.weight_override,
                placement.priority_override,
            );
            if let Err(error) = verify_assignment_identity(backend, &runtime_spec) {
                return Some(error_status_for_backend(
                    backend,
                    &runtime_spec,
                    node_uuid,
                    now_ms,
                    error,
                ));
            }
            let resolver = crate::spearlet::ai::credential_resolver::global()
                .unwrap_or_else(|| CredentialResolver::from_config(self.config.as_ref()));
            let requested_checks = default_requested_checks(&runtime_spec);
            let report =
                preflight_remote_backend(&self.http, &resolver, &runtime_spec, &requested_checks)
                    .await;
            if report.success {
                runtime_backends.push(available_backend_info(runtime_spec.clone()));
                return Some(ready_status_for_runtime_spec(
                    backend,
                    &runtime_spec,
                    node_uuid,
                    now_ms,
                ));
            }
            let report_message = report.message;
            let failed_status = if report
                .error_code
                .as_deref()
                .is_some_and(|code| code == "credential_not_synced")
            {
                pending_status_for_backend(
                    backend,
                    &runtime_spec,
                    node_uuid,
                    now_ms,
                    report_message.clone(),
                )
            } else {
                error_status_for_backend(backend, &runtime_spec, node_uuid, now_ms, report_message)
            };
            return Some(failed_status);
        }

        let deployment_id = backend.backend_id.clone();
        live_local_ids.insert(deployment_id.clone());

        self.reconcile_local_assignment(
            LocalRuntimeKind::from_api_profile(&spec.api_profile),
            client,
            backend,
            placement,
            spec,
            runtime_backends,
            node_uuid,
            now_ms,
        )
        .await
    }

    /// Reconcile one local assignment through the typed runtime family selector.
    /// 通过强类型运行时家族选择器收敛单个 local assignment。
    async fn reconcile_local_assignment(
        &self,
        runtime: LocalRuntimeKind,
        client: &mut AiBackendControlPlaneServiceClient<Channel>,
        backend: &crate::proto::sms::AiBackendRecord,
        placement: &crate::proto::sms::AiBackendPlacementRecord,
        spec: &crate::proto::sms::BackendSpec,
        runtime_backends: &mut Vec<BackendInfo>,
        node_uuid: &str,
        now_ms: i64,
    ) -> Option<AiBackendNodeStatusRecord> {
        match runtime {
            LocalRuntimeKind::LlamaCpp => {
                self.reconcile_llamacpp_assignment(
                    client,
                    backend,
                    placement,
                    spec,
                    runtime_backends,
                    node_uuid,
                    now_ms,
                )
                .await
            }
            LocalRuntimeKind::Vllm => self.reconcile_vllm_assignment(
                backend,
                placement,
                spec,
                runtime_backends,
                node_uuid,
                now_ms,
            ).await,
            LocalRuntimeKind::Unsupported(profile) => Some(pending_status_for_backend(
                backend,
                spec,
                node_uuid,
                now_ms,
                format!(
                    "local runtime for api_profile {} is not implemented in backend_assignment_controller yet",
                    profile
                ),
            )),
        }
    }

    /// Reconcile one llama.cpp local assignment.
    /// 收敛单个 llama.cpp local assignment。
    async fn reconcile_llamacpp_assignment(
        &self,
        client: &mut AiBackendControlPlaneServiceClient<Channel>,
        backend: &crate::proto::sms::AiBackendRecord,
        placement: &crate::proto::sms::AiBackendPlacementRecord,
        spec: &crate::proto::sms::BackendSpec,
        runtime_backends: &mut Vec<BackendInfo>,
        node_uuid: &str,
        now_ms: i64,
    ) -> Option<AiBackendNodeStatusRecord> {
        let model = spec.model.trim();
        if model.is_empty() {
            return Some(error_status_for_backend(
                backend,
                spec,
                node_uuid,
                now_ms,
                "local ai backend requires spec.model".to_string(),
            ));
        }

        let deployment_id = backend.backend_id.clone();
        let params = LlamaCppAssignmentParams::from_metadata(backend.metadata.as_ref());
        let should_pull = params.should_pull();
        let spec_key = local_assignment_spec_key(backend, placement, params.raw());
        let initial_reason = if should_pull { "pulling" } else { "starting" }.to_string();
        self.report_single_status(
            client,
            node_uuid,
            reconciling_status_for_backend(backend, spec, node_uuid, now_ms, initial_reason),
        )
        .await;

        let start = tokio::time::Instant::now();
        let mut ticker = tokio::time::interval(Duration::from_secs(10));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut fut = std::pin::pin!(self.llamacpp.ensure_server(
            &self.http,
            &deployment_id,
            &spec_key,
            model,
            params.raw()
        ));
        loop {
            tokio::select! {
                res = &mut fut => match res {
            Ok(endpoint) => {
                    // Supervisor owns process readiness, not backend identity.
                    // Supervisor 负责进程就绪，不负责 backend 身份。
                    let mut runtime_spec = spec.clone();
                    runtime_spec.base_url = endpoint;
                    apply_runtime_overrides(
                        &mut runtime_spec,
                        placement.weight_override,
                        placement.priority_override,
                    );
                    if let Err(error) = verify_assignment_identity(backend, &runtime_spec) {
                        break Some(error_status_for_backend(
                            backend,
                            &runtime_spec,
                            node_uuid,
                            now_ms,
                            error,
                        ));
                    }
                    runtime_backends.push(available_backend_info(runtime_spec.clone()));
                    break Some(ready_status_for_runtime_spec(
                        backend,
                        &runtime_spec,
                        node_uuid,
                        now_ms,
                    ));
            }
            Err(error) => break Some(error_status_for_backend(
                backend,
                spec,
                node_uuid,
                now_ms,
                error,
            )),
                },
                _ = ticker.tick() => {
                    let elapsed_s = start.elapsed().as_secs();
                    let reason = if should_pull {
                        format!("pulling ({elapsed_s}s)")
                    } else {
                        format!("starting ({elapsed_s}s)")
                    };
                    self.report_single_status(
                        client,
                        node_uuid,
                        reconciling_status_for_backend(backend, spec, node_uuid, now_ms, reason),
                    )
                    .await;
                }
            }
        }
    }

    /// Reconcile one vLLM local assignment.
    /// 收敛单个 vLLM local assignment。
    async fn reconcile_vllm_assignment(
        &self,
        backend: &crate::proto::sms::AiBackendRecord,
        placement: &crate::proto::sms::AiBackendPlacementRecord,
        spec: &crate::proto::sms::BackendSpec,
        runtime_backends: &mut Vec<BackendInfo>,
        node_uuid: &str,
        now_ms: i64,
    ) -> Option<AiBackendNodeStatusRecord> {
        let params = VllmAssignmentParams::from_spec_and_metadata(spec, backend.metadata.as_ref());
        match self.vllm.prepare_assignment(spec, params.raw()) {
            VllmPreparedAssignment::ExternalEndpoint(endpoint) => {
                let mut runtime_spec = spec.clone();
                runtime_spec.base_url = endpoint.base_url;
                apply_runtime_overrides(
                    &mut runtime_spec,
                    placement.weight_override,
                    placement.priority_override,
                );
                if let Err(error) = verify_assignment_identity(backend, &runtime_spec) {
                    return Some(error_status_for_backend(
                        backend,
                        &runtime_spec,
                        node_uuid,
                        now_ms,
                        error,
                    ));
                }
                // An endpoint declaration alone cannot make a local service Ready.
                // 仅声明 endpoint 不足以让本地服务进入 Ready。
                let resolver = crate::spearlet::ai::credential_resolver::global()
                    .unwrap_or_else(|| CredentialResolver::from_config(self.config.as_ref()));
                let report = preflight_remote_backend(
                    &self.http,
                    &resolver,
                    &runtime_spec,
                    &default_requested_checks(&runtime_spec),
                )
                .await;
                if !report.success {
                    return Some(error_status_for_backend(
                        backend,
                        &runtime_spec,
                        node_uuid,
                        now_ms,
                        report.message,
                    ));
                }
                runtime_backends.push(available_backend_info(runtime_spec.clone()));
                Some(ready_status_for_runtime_spec(
                    backend,
                    &runtime_spec,
                    node_uuid,
                    now_ms,
                ))
            }
            VllmPreparedAssignment::Unsupported { reason } => Some(error_status_for_backend(
                backend, spec, node_uuid, now_ms, reason,
            )),
        }
    }

    /// Report a single node status without interrupting reconcile on transient failures.
    /// 上报单条节点状态；若出现瞬时失败，不中断当前收敛流程。
    async fn report_single_status(
        &self,
        client: &mut AiBackendControlPlaneServiceClient<Channel>,
        node_uuid: &str,
        status: AiBackendNodeStatusRecord,
    ) {
        if let Err(error) = client
            .report_ai_backend_node_statuses(ReportAiBackendNodeStatusesRequest {
                node_uuid: node_uuid.to_string(),
                statuses: vec![status],
            })
            .await
        {
            tracing::warn!(error = %error, node_uuid = %node_uuid, "AI backend status progress report failed");
        }
    }
}

#[async_trait::async_trait]
impl Controller for BackendAssignmentController {
    fn name(&self) -> &'static str {
        "backend_assignment_controller"
    }

    async fn serve(&self) -> std::io::Result<()> {
        self.run_loop().await;
        // No reconciliation can republish a backend after cleanup.
        // 清理开始后，不再有对账操作重新发布 backend。
        self.llamacpp.stop_all().await;
        global_dynamic_backends().clear(DynamicBackendSource::AiControlPlane);
        Ok(())
    }

    fn shutdown(&self) {
        self.cancel.cancel();
    }
}

/// Compute whether llama.cpp reconcile is expected to perform a pull step.
/// 计算 llama.cpp 收敛是否预期会执行拉取阶段。
fn compute_llamacpp_should_pull(params: &std::collections::HashMap<String, String>) -> bool {
    !params
        .get("server_mode")
        .map(|value| value.trim().eq_ignore_ascii_case("raw"))
        .unwrap_or(false)
        && !params
            .get("skip_download")
            .map(|value| parse_metadata_truthy(value))
            .unwrap_or(false)
}

/// Parse a truthy metadata value used by local assignment helpers.
/// 解析 local assignment helper 使用的 metadata 真值字符串。
fn parse_metadata_truthy(value: &str) -> bool {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        _ => false,
    }
}

/// Build a ready status from a runtime spec.
/// 基于运行时 spec 构建 ready 状态。
fn ready_status_for_runtime_spec(
    backend: &crate::proto::sms::AiBackendRecord,
    runtime_spec: &crate::proto::sms::BackendSpec,
    node_uuid: &str,
    now_ms: i64,
) -> AiBackendNodeStatusRecord {
    AiBackendNodeStatusRecord {
        backend_id: backend.backend_id.clone(),
        node_uuid: node_uuid.to_string(),
        observed_generation: backend.generation,
        status: AiBackendNodeStatus::Ready as i32,
        status_reason: String::new(),
        runtime_backend_name: runtime_spec.name.clone(),
        endpoint: runtime_spec.base_url.clone(),
        available: true,
        operations: runtime_spec.operations.clone(),
        features: runtime_spec.features.clone(),
        transports: runtime_spec.transports.clone(),
        last_heartbeat_at_ms: now_ms,
    }
}

/// Build a pending status from canonical backend information.
/// 基于规范 backend 信息构建 pending 状态。
fn pending_status_for_backend(
    backend: &crate::proto::sms::AiBackendRecord,
    spec: &crate::proto::sms::BackendSpec,
    node_uuid: &str,
    now_ms: i64,
    message: String,
) -> AiBackendNodeStatusRecord {
    AiBackendNodeStatusRecord {
        backend_id: backend.backend_id.clone(),
        node_uuid: node_uuid.to_string(),
        observed_generation: backend.generation,
        status: AiBackendNodeStatus::Pending as i32,
        status_reason: message,
        runtime_backend_name: String::new(),
        endpoint: String::new(),
        available: false,
        operations: spec.operations.clone(),
        features: spec.features.clone(),
        transports: spec.transports.clone(),
        last_heartbeat_at_ms: now_ms,
    }
}

/// Build a reconciling status from canonical backend information.
/// 基于规范 backend 信息构建 reconciling 状态。
fn reconciling_status_for_backend(
    backend: &crate::proto::sms::AiBackendRecord,
    spec: &crate::proto::sms::BackendSpec,
    node_uuid: &str,
    now_ms: i64,
    message: String,
) -> AiBackendNodeStatusRecord {
    AiBackendNodeStatusRecord {
        backend_id: backend.backend_id.clone(),
        node_uuid: node_uuid.to_string(),
        observed_generation: backend.generation,
        status: AiBackendNodeStatus::Reconciling as i32,
        status_reason: message,
        runtime_backend_name: String::new(),
        endpoint: String::new(),
        available: false,
        operations: spec.operations.clone(),
        features: spec.features.clone(),
        transports: spec.transports.clone(),
        last_heartbeat_at_ms: now_ms,
    }
}

/// Build an error status from canonical backend information.
/// 基于规范 backend 信息构建 error 状态。
fn error_status_for_backend(
    backend: &crate::proto::sms::AiBackendRecord,
    spec: &crate::proto::sms::BackendSpec,
    node_uuid: &str,
    now_ms: i64,
    message: String,
) -> AiBackendNodeStatusRecord {
    AiBackendNodeStatusRecord {
        backend_id: backend.backend_id.clone(),
        node_uuid: node_uuid.to_string(),
        observed_generation: backend.generation,
        status: AiBackendNodeStatus::Error as i32,
        status_reason: message,
        runtime_backend_name: String::new(),
        endpoint: String::new(),
        available: false,
        operations: spec.operations.clone(),
        features: spec.features.clone(),
        transports: spec.transports.clone(),
        last_heartbeat_at_ms: now_ms,
    }
}

/// Convert metadata Struct into string params for local drivers.
/// 把 metadata Struct 转成 local driver 使用的字符串参数表。
fn metadata_to_string_map(
    value: Option<&prost_types::Struct>,
) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let Some(value) = value else {
        return out;
    };
    for (key, value) in value.fields.iter() {
        if let Some(stringified) = stringify_prost_value(value) {
            out.insert(key.clone(), stringified);
        }
    }
    out
}

/// Convert a protobuf Value into a compact string when possible.
/// 在可能的情况下把 protobuf Value 转成紧凑字符串。
fn stringify_prost_value(value: &prost_types::Value) -> Option<String> {
    match value.kind.as_ref()? {
        ProstValueKind::NullValue(_) => None,
        ProstValueKind::BoolValue(inner) => Some(inner.to_string()),
        ProstValueKind::NumberValue(inner) => Some(inner.to_string()),
        ProstValueKind::StringValue(inner) => Some(inner.clone()),
        ProstValueKind::StructValue(_) | ProstValueKind::ListValue(_) => None,
    }
}

/// Build a stable local spec fingerprint from control-plane state.
/// 基于控制面状态构建稳定的 local spec 指纹。
fn local_assignment_spec_key(
    backend: &crate::proto::sms::AiBackendRecord,
    placement: &crate::proto::sms::AiBackendPlacementRecord,
    params: &std::collections::HashMap<String, String>,
) -> String {
    let mut sorted_params = params.iter().collect::<Vec<_>>();
    sorted_params.sort_by(|left, right| left.0.cmp(right.0));
    let rendered = sorted_params
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    format!(
        "backend_id={};generation={};placement={};weight={:?};priority={:?};params={}",
        backend.backend_id,
        backend.generation,
        placement.placement_id,
        placement.weight_override,
        placement.priority_override,
        rendered
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_backend_types::{
        API_PROFILE_LLAMACPP_LOCAL_HTTP, API_PROFILE_OLLAMA_CHAT_HTTP,
        API_PROFILE_QWEN_REALTIME_ASR_WS, API_PROFILE_VLLM_LOCAL_HTTP,
        API_PROFILE_VLLM_OPENAI_COMPATIBLE_HTTP, BACKEND_PROVIDER_OLLAMA, BACKEND_PROVIDER_OPENAI,
        BACKEND_PROVIDER_VLLM,
    };
    use crate::proto::sms::{
        AiBackendDesiredState, AiBackendManagementMode, AiBackendPlacementRecord, AiBackendRecord,
        BackendOrigin, BackendSpec,
    };
    use axum::{routing::get, Json, Router};
    use serde_json::{json, Value};
    use tokio::net::TcpListener;
    use tonic::transport::Endpoint;

    fn sample_assignment(
        hosting: AiBackendHosting,
        api_profile: &str,
    ) -> ResolvedAiBackendAssignment {
        let (provider_name, model, operations, transports, base_url) = match api_profile {
            API_PROFILE_OLLAMA_CHAT_HTTP => (
                BACKEND_PROVIDER_OLLAMA.to_string(),
                "gpt-4.1".to_string(),
                vec!["chat_completions".to_string()],
                vec!["http".to_string()],
                "https://example.com".to_string(),
            ),
            API_PROFILE_LLAMACPP_LOCAL_HTTP => (
                crate::ai_backend_types::BACKEND_PROVIDER_LLAMACPP.to_string(),
                "qwen".to_string(),
                vec!["chat_completions".to_string()],
                vec!["http".to_string()],
                String::new(),
            ),
            API_PROFILE_VLLM_LOCAL_HTTP | API_PROFILE_VLLM_OPENAI_COMPATIBLE_HTTP => (
                BACKEND_PROVIDER_VLLM.to_string(),
                "gpt-4.1".to_string(),
                vec!["chat_completions".to_string()],
                vec!["http".to_string()],
                "https://example.com".to_string(),
            ),
            _ => (
                BACKEND_PROVIDER_OPENAI.to_string(),
                "gpt-4.1".to_string(),
                vec!["chat_completions".to_string()],
                vec!["http".to_string()],
                "https://example.com".to_string(),
            ),
        };
        ResolvedAiBackendAssignment {
            backend: Some(AiBackendRecord {
                backend_id: "backend-1".to_string(),
                display_name: "Backend 1".to_string(),
                provider_name: provider_name.clone(),
                model: model.clone(),
                hosting: hosting as i32,
                api_profile: api_profile.to_string(),
                desired_state: AiBackendDesiredState::Enabled as i32,
                management_mode: AiBackendManagementMode::SmsRemote as i32,
                credential_ref: Some("cred-1".to_string()),
                spec: Some(BackendSpec {
                    name: "backend-backend-1".to_string(),
                    api_profile: api_profile.to_string(),
                    operations,
                    features: vec!["stream".to_string()],
                    transports,
                    weight: 100,
                    priority: 0,
                    base_url,
                    provider_name: provider_name,
                    model,
                    hosting: match hosting {
                        AiBackendHosting::Local => {
                            crate::proto::sms::BackendHosting::NodeLocal as i32
                        }
                        AiBackendHosting::Remote => {
                            crate::proto::sms::BackendHosting::Remote as i32
                        }
                        AiBackendHosting::Unspecified => {
                            crate::proto::sms::BackendHosting::Unspecified as i32
                        }
                    },
                    credential_ref: "cred-1".to_string(),
                    origin: BackendOrigin::Sms as i32,
                    deployment_id: String::new(),
                }),
                labels: Default::default(),
                metadata: None,
                generation: 2,
                created_at_ms: 1,
                updated_at_ms: 2,
            }),
            placement: Some(AiBackendPlacementRecord {
                placement_id: "placement-1".to_string(),
                backend_id: "backend-1".to_string(),
                node_uuid: "node-1".to_string(),
                desired_state: AiBackendDesiredState::Enabled as i32,
                weight_override: Some(50),
                priority_override: Some(7),
                generation: 1,
                created_at_ms: 1,
                updated_at_ms: 2,
            }),
        }
    }

    fn sample_assignment_with_metadata(
        hosting: AiBackendHosting,
        backend_kind: &str,
        metadata: prost_types::Struct,
    ) -> ResolvedAiBackendAssignment {
        let mut assignment = sample_assignment(hosting, backend_kind);
        assignment.backend.as_mut().unwrap().metadata = Some(metadata);
        assignment
    }

    fn clear_assignment_base_url(
        mut assignment: ResolvedAiBackendAssignment,
    ) -> ResolvedAiBackendAssignment {
        if let Some(backend) = assignment.backend.as_mut() {
            if let Some(spec) = backend.spec.as_mut() {
                spec.base_url.clear();
            }
        }
        assignment
    }

    fn test_controller() -> Arc<BackendAssignmentController> {
        BackendAssignmentController::new(
            Arc::new(crate::spearlet::config::SpearletConfig::default()),
            Endpoint::from_static("http://127.0.0.1:1").connect_lazy(),
            Duration::from_secs(1),
            BackendReportTrigger::default(),
        )
    }

    fn test_client() -> AiBackendControlPlaneServiceClient<Channel> {
        AiBackendControlPlaneServiceClient::new(
            Endpoint::from_static("http://127.0.0.1:1").connect_lazy(),
        )
    }

    async fn start_json_server(
        path: &'static str,
        payload: Value,
    ) -> (tokio::task::JoinHandle<()>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let app = Router::new().route(
            path,
            get(move || {
                let payload = payload.clone();
                async move { Json(payload) }
            }),
        );
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        (handle, format!("http://{}", addr))
    }

    #[tokio::test]
    async fn materializes_remote_assignment_into_runtime_backend() {
        let (handle, base_url) = start_json_server(
            "/api/tags",
            json!({
                "models": [{"name": "gpt-4.1"}]
            }),
        )
        .await;
        let controller = test_controller();
        let mut client = test_client();
        let mut runtime_backends = Vec::new();
        let mut live_local_ids = std::collections::HashSet::new();
        let mut assignment =
            sample_assignment(AiBackendHosting::Remote, API_PROFILE_OLLAMA_CHAT_HTTP);
        let backend = assignment.backend.as_mut().expect("backend");
        backend.provider_name = BACKEND_PROVIDER_OLLAMA.to_string();
        backend.credential_ref = None;
        let spec = backend.spec.as_mut().expect("spec");
        spec.api_profile = API_PROFILE_OLLAMA_CHAT_HTTP.to_string();
        spec.provider_name = BACKEND_PROVIDER_OLLAMA.to_string();
        spec.base_url = base_url;
        spec.credential_ref.clear();
        let status = controller
            .materialize_assignment(
                &mut client,
                &assignment,
                &mut runtime_backends,
                &mut live_local_ids,
                "node-1",
            )
            .await
            .expect("status");

        assert_eq!(runtime_backends.len(), 1);
        assert_eq!(runtime_backends[0].spec.as_ref().unwrap().weight, 50);
        assert_eq!(runtime_backends[0].spec.as_ref().unwrap().priority, 7);
        assert_eq!(status.status, AiBackendNodeStatus::Ready as i32);
        assert!(status.available);
        handle.abort();
    }

    #[tokio::test]
    async fn rejects_assignment_with_record_spec_identity_mismatch_before_reconcile() {
        let controller = test_controller();
        let mut client = test_client();
        let mut runtime_backends = Vec::new();
        let mut live_local_ids = std::collections::HashSet::new();
        let mut assignment =
            sample_assignment(AiBackendHosting::Remote, API_PROFILE_QWEN_REALTIME_ASR_WS);
        let backend = assignment.backend.as_mut().expect("backend");
        backend.provider_name = BACKEND_PROVIDER_OPENAI.to_string();
        let spec = backend.spec.as_mut().expect("spec");
        spec.provider_name = "different-provider".to_string();
        spec.model = "qwen3-asr-flash-realtime".to_string();
        spec.operations = vec!["speech_to_text".to_string()];
        spec.transports = vec!["websocket".to_string()];

        let status = controller
            .materialize_assignment(
                &mut client,
                &assignment,
                &mut runtime_backends,
                &mut live_local_ids,
                "node-1",
            )
            .await
            .expect("status");

        assert!(runtime_backends.is_empty());
        assert_eq!(status.status, AiBackendNodeStatus::Error as i32);
        assert!(status.status_reason.contains(
            "assignment provider_name 'openai' does not match spec.provider_name 'different-provider'"
        ));
    }

    #[tokio::test]
    async fn keeps_unsupported_local_assignment_out_of_runtime_registry_for_now() {
        let controller = test_controller();
        let mut client = test_client();
        let mut runtime_backends = Vec::new();
        let mut live_local_ids = std::collections::HashSet::new();
        let status = controller
            .materialize_assignment(
                &mut client,
                &clear_assignment_base_url(sample_assignment(
                    AiBackendHosting::Local,
                    API_PROFILE_VLLM_LOCAL_HTTP,
                )),
                &mut runtime_backends,
                &mut live_local_ids,
                "node-1",
            )
            .await
            .expect("status");

        assert!(runtime_backends.is_empty());
        assert_eq!(status.status, AiBackendNodeStatus::Error as i32);
        assert!(!status.available);
    }

    #[tokio::test]
    async fn reports_unsupported_vllm_process_launch_as_error() {
        let controller = test_controller();
        let mut client = test_client();
        let mut runtime_backends = Vec::new();
        let mut live_local_ids = std::collections::HashSet::new();
        let status = controller
            .materialize_assignment(
                &mut client,
                &clear_assignment_base_url(sample_assignment(
                    AiBackendHosting::Local,
                    API_PROFILE_VLLM_LOCAL_HTTP,
                )),
                &mut runtime_backends,
                &mut live_local_ids,
                "node-1",
            )
            .await
            .expect("status");

        assert!(runtime_backends.is_empty());
        assert_eq!(status.status, AiBackendNodeStatus::Error as i32);
        assert!(status.status_reason.contains("vLLM"));
    }

    #[tokio::test]
    async fn materializes_vllm_external_endpoint_assignments_into_runtime_backend() {
        let (server, base_url) =
            start_json_server("/v1/models", json!({"data": [{"id": "gpt-4.1"}]})).await;
        let controller = test_controller();
        let mut client = test_client();
        let mut runtime_backends = Vec::new();
        let mut live_local_ids = std::collections::HashSet::new();
        let metadata = prost_types::Struct {
            fields: [(
                "mode".to_string(),
                prost_types::Value {
                    kind: Some(ProstValueKind::StringValue("external_endpoint".to_string())),
                },
            )]
            .into_iter()
            .collect(),
        };
        let mut assignment = sample_assignment_with_metadata(
            AiBackendHosting::Local,
            API_PROFILE_VLLM_LOCAL_HTTP,
            metadata,
        );
        assignment.backend.as_mut().unwrap().credential_ref = None;
        assignment
            .backend
            .as_mut()
            .unwrap()
            .spec
            .as_mut()
            .unwrap()
            .credential_ref
            .clear();
        assignment.backend.as_mut().unwrap().provider_name = "custom-vllm-gateway".into();
        assignment
            .backend
            .as_mut()
            .unwrap()
            .spec
            .as_mut()
            .unwrap()
            .provider_name = "custom-vllm-gateway".into();
        assignment
            .backend
            .as_mut()
            .and_then(|backend| backend.spec.as_mut())
            .expect("backend spec")
            .base_url = format!("{base_url}/v1");
        let status = controller
            .materialize_assignment(
                &mut client,
                &assignment,
                &mut runtime_backends,
                &mut live_local_ids,
                "node-1",
            )
            .await
            .expect("status");

        assert_eq!(runtime_backends.len(), 1);
        assert_eq!(
            runtime_backends[0]
                .spec
                .as_ref()
                .expect("runtime spec")
                .base_url,
            format!("{base_url}/v1")
        );
        assert_eq!(status.status, AiBackendNodeStatus::Ready as i32);
        assert!(status.available);
        assert_eq!(
            runtime_backends[0].spec.as_ref().unwrap().provider_name,
            "custom-vllm-gateway"
        );
        assert_eq!(
            runtime_backends[0].spec.as_ref().unwrap().api_profile,
            API_PROFILE_VLLM_LOCAL_HTTP
        );
        server.abort();
    }

    #[tokio::test]
    async fn vllm_missing_model_never_becomes_ready() {
        let (server, base_url) = start_json_server("/v1/models", json!({"data": []})).await;
        let controller = test_controller();
        let mut assignment =
            sample_assignment(AiBackendHosting::Local, API_PROFILE_VLLM_LOCAL_HTTP);
        let backend = assignment.backend.as_mut().unwrap();
        backend.credential_ref = None;
        let spec = backend.spec.as_mut().unwrap();
        spec.credential_ref.clear();
        spec.base_url = format!("{base_url}/v1");
        let mut runtime_backends = Vec::new();
        let status = controller
            .materialize_assignment(
                &mut test_client(),
                &assignment,
                &mut runtime_backends,
                &mut std::collections::HashSet::new(),
                "node-1",
            )
            .await
            .unwrap();
        assert!(runtime_backends.is_empty());
        assert_eq!(status.status, AiBackendNodeStatus::Error as i32);
        assert!(!status.available);
        server.abort();
    }

    #[test]
    fn metadata_to_string_map_keeps_flat_scalars() {
        let mut fields = std::collections::BTreeMap::new();
        fields.insert(
            "threads".to_string(),
            prost_types::Value {
                kind: Some(ProstValueKind::StringValue("8".to_string())),
            },
        );
        fields.insert(
            "skip_download".to_string(),
            prost_types::Value {
                kind: Some(ProstValueKind::BoolValue(true)),
            },
        );

        let metadata = prost_types::Struct {
            fields: fields.into_iter().collect(),
        };
        let params = metadata_to_string_map(Some(&metadata));

        assert_eq!(params.get("threads").map(String::as_str), Some("8"));
        assert_eq!(
            params.get("skip_download").map(String::as_str),
            Some("true")
        );
    }

    #[test]
    fn llamacpp_assignment_params_capture_should_pull() {
        let mut fields = std::collections::BTreeMap::new();
        fields.insert(
            "skip_download".to_string(),
            prost_types::Value {
                kind: Some(ProstValueKind::BoolValue(true)),
            },
        );
        let metadata = prost_types::Struct {
            fields: fields.into_iter().collect(),
        };

        let params = LlamaCppAssignmentParams::from_metadata(Some(&metadata));
        assert_eq!(
            params.raw().get("skip_download").map(String::as_str),
            Some("true")
        );
        assert!(!params.should_pull());
    }

    #[test]
    fn vllm_assignment_params_preserve_metadata_scalars() {
        let spec = BackendSpec {
            name: String::new(),
            api_profile: API_PROFILE_VLLM_OPENAI_COMPATIBLE_HTTP.to_string(),
            operations: vec!["chat".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
            weight: 1,
            priority: 0,
            base_url: String::new(),
            provider_name: BACKEND_PROVIDER_VLLM.to_string(),
            model: "foo".to_string(),
            hosting: crate::proto::sms::BackendHosting::NodeLocal as i32,
            credential_ref: String::new(),
            origin: BackendOrigin::Sms as i32,
            deployment_id: String::new(),
        };
        let mut fields = std::collections::BTreeMap::new();
        fields.insert(
            "mode".to_string(),
            prost_types::Value {
                kind: Some(ProstValueKind::StringValue("external_endpoint".to_string())),
            },
        );
        let metadata = prost_types::Struct {
            fields: fields.into_iter().collect(),
        };

        let params = VllmAssignmentParams::from_spec_and_metadata(&spec, Some(&metadata));
        assert_eq!(
            params.raw().get("mode").map(String::as_str),
            Some("external_endpoint")
        );
    }

    #[test]
    fn selects_local_runtime_from_profile_with_custom_identity() {
        let spec = BackendSpec {
            name: String::new(),
            api_profile: API_PROFILE_VLLM_OPENAI_COMPATIBLE_HTTP.to_string(),
            operations: vec!["chat".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
            weight: 1,
            priority: 0,
            base_url: String::new(),
            provider_name: "custom-runtime-provider".to_string(),
            model: "foo".to_string(),
            hosting: crate::proto::sms::BackendHosting::NodeLocal as i32,
            credential_ref: String::new(),
            origin: BackendOrigin::Sms as i32,
            deployment_id: String::new(),
        };

        let mut llamacpp_spec = spec.clone();
        llamacpp_spec.api_profile = API_PROFILE_LLAMACPP_LOCAL_HTTP.to_string();
        assert_eq!(
            LocalRuntimeKind::from_api_profile(&llamacpp_spec.api_profile),
            LocalRuntimeKind::LlamaCpp
        );
        assert_eq!(
            LocalRuntimeKind::from_api_profile(&spec.api_profile),
            LocalRuntimeKind::Vllm
        );
    }

    #[test]
    fn compute_llamacpp_should_pull_respects_server_mode_and_skip_download() {
        let mut params = std::collections::HashMap::new();
        assert!(compute_llamacpp_should_pull(&params));

        params.insert("server_mode".to_string(), "raw".to_string());
        assert!(!compute_llamacpp_should_pull(&params));

        params.remove("server_mode");
        params.insert("skip_download".to_string(), "1".to_string());
        assert!(!compute_llamacpp_should_pull(&params));
    }

    #[test]
    fn reconciling_status_uses_reconciling_enum_and_reason() {
        let assignment =
            sample_assignment(AiBackendHosting::Local, API_PROFILE_LLAMACPP_LOCAL_HTTP);
        let backend = assignment.backend.as_ref().unwrap();
        let spec = backend.spec.as_ref().unwrap();

        let status =
            reconciling_status_for_backend(backend, spec, "node-1", 123, "starting".to_string());

        assert_eq!(status.status, AiBackendNodeStatus::Reconciling as i32);
        assert_eq!(status.status_reason, "starting");
        assert!(!status.available);
    }
}
