//! Gateway runtime read-model HTTP handlers for SPEAR Metadata Server
//! SPEAR 元数据服务器的 gateway runtime 读模型 HTTP 处理器
//!
//! These handlers expose the in-process session/trigger control-plane snapshots created by the
//! endpoint gateway so operators and future UIs can inspect structured outcomes directly.
//! 这些处理器暴露 endpoint gateway 创建的进程内 session/trigger 控制面快照，
//! 让运维侧和未来 UI 可以直接查看结构化 outcome。

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
};
use serde::{Deserialize, Serialize};

use super::common::ErrorResponse;
use crate::sms::gateway::GatewayState;
use crate::sms::session_trigger_store::{
    GatewayReadPageTokenError, GatewaySessionRecord, GatewaySessionStatus, GatewayTriggerRecord,
    GatewayTriggerStatus,
};

const DEFAULT_GATEWAY_RUNTIME_LIMIT: usize = 50;
const MAX_GATEWAY_RUNTIME_LIMIT: usize = 200;

/// Query parameters for gateway session snapshots under one task.
/// 某个任务下 gateway session 快照查询参数。
#[derive(Debug, Deserialize)]
pub struct ListGatewaySessionsQuery {
    pub endpoint: Option<String>,
    pub status: Option<String>,
    pub limit: Option<usize>,
    pub page_token: Option<String>,
}

/// Query parameters for gateway trigger snapshots under one task.
/// 某个任务下 gateway trigger 快照查询参数。
#[derive(Debug, Deserialize)]
pub struct ListGatewayTriggersQuery {
    pub session_id: Option<String>,
    pub status: Option<String>,
    pub limit: Option<usize>,
    pub page_token: Option<String>,
}

/// Query parameters for one gateway session detail view.
/// 单条 gateway session 详情视图的查询参数。
#[derive(Debug, Deserialize)]
pub struct GetGatewaySessionDetailQuery {
    pub trigger_limit: Option<usize>,
    pub trigger_page_token: Option<String>,
}

/// Public session snapshot returned by the read API.
/// 读接口返回的公开 session 快照。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GatewaySessionSnapshotResponse {
    pub session_id: String,
    pub task_id: String,
    pub endpoint: String,
    pub source: String,
    pub status: String,
    pub failure_class: Option<String>,
    pub close_code: u16,
    pub close_reason: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub disconnected_at_ms: i64,
}

/// Public trigger snapshot returned by the read API.
/// 读接口返回的公开 trigger 快照。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GatewayTriggerSnapshotResponse {
    pub trigger_id: String,
    pub session_id: Option<String>,
    pub task_id: String,
    pub source: String,
    pub call_kind: String,
    pub requires_bootstrapped_instance: bool,
    pub function_name: String,
    pub timeout_ms: i64,
    pub status: String,
    pub failure_class: Option<String>,
    pub execution_id: String,
    pub error_message: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Session list response for one task.
/// 某个任务的 session 列表响应。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ListGatewaySessionsResponse {
    pub sessions: Vec<GatewaySessionSnapshotResponse>,
    pub next_page_token: String,
    pub has_more: bool,
    pub retention_limited: bool,
    pub evicted_before_created_at_ms: i64,
    pub retention_limit: usize,
}

/// Trigger list response for one task.
/// 某个任务的 trigger 列表响应。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ListGatewayTriggersResponse {
    pub triggers: Vec<GatewayTriggerSnapshotResponse>,
    pub next_page_token: String,
    pub has_more: bool,
    pub retention_limited: bool,
    pub evicted_before_created_at_ms: i64,
    pub retention_limit: usize,
}

/// Aggregated detail view for one gateway session and its related triggers.
/// 单条 gateway session 及其关联 trigger 的聚合详情视图。
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GatewaySessionDetailResponse {
    pub session: GatewaySessionSnapshotResponse,
    pub triggers: Vec<GatewayTriggerSnapshotResponse>,
    pub next_page_token: String,
    pub has_more: bool,
    pub retention_limited: bool,
    pub evicted_before_created_at_ms: i64,
    pub retention_limit: usize,
}

/// List gateway session snapshots for one task.
/// 列出某个任务的 gateway session 快照。
pub async fn list_task_gateway_sessions(
    State(gateway_state): State<GatewayState>,
    Path(task_id): Path<String>,
    Query(query): Query<ListGatewaySessionsQuery>,
) -> Result<Json<ListGatewaySessionsResponse>, (StatusCode, Json<ErrorResponse>)> {
    let status = parse_gateway_session_status(query.status.as_deref())?;
    let limit = normalize_limit(query.limit);
    let sessions_page = gateway_state
        .session_trigger_store
        .list_sessions_for_task(
            &task_id,
            query.endpoint.as_deref(),
            status,
            limit,
            query.page_token.as_deref(),
        )
        .map_err(map_gateway_page_token_error)?;
    let sessions = sessions_page
        .records
        .into_iter()
        .map(session_snapshot_response)
        .collect();
    Ok(Json(ListGatewaySessionsResponse {
        sessions,
        next_page_token: sessions_page.next_page_token.unwrap_or_default(),
        has_more: sessions_page.has_more,
        retention_limited: sessions_page.retention.retention_limited,
        evicted_before_created_at_ms: sessions_page.retention.evicted_before_created_at_ms,
        retention_limit: sessions_page.retention.retention_limit,
    }))
}

/// List gateway trigger snapshots for one task.
/// 列出某个任务的 gateway trigger 快照。
pub async fn list_task_gateway_triggers(
    State(gateway_state): State<GatewayState>,
    Path(task_id): Path<String>,
    Query(query): Query<ListGatewayTriggersQuery>,
) -> Result<Json<ListGatewayTriggersResponse>, (StatusCode, Json<ErrorResponse>)> {
    let status = parse_gateway_trigger_status(query.status.as_deref())?;
    let limit = normalize_limit(query.limit);
    let triggers_page = gateway_state
        .session_trigger_store
        .list_triggers_for_task(
            &task_id,
            query.session_id.as_deref(),
            status,
            limit,
            query.page_token.as_deref(),
        )
        .map_err(map_gateway_page_token_error)?;
    let triggers = triggers_page
        .records
        .into_iter()
        .map(trigger_snapshot_response)
        .collect();
    Ok(Json(ListGatewayTriggersResponse {
        triggers,
        next_page_token: triggers_page.next_page_token.unwrap_or_default(),
        has_more: triggers_page.has_more,
        retention_limited: triggers_page.retention.retention_limited,
        evicted_before_created_at_ms: triggers_page.retention.evicted_before_created_at_ms,
        retention_limit: triggers_page.retention.retention_limit,
    }))
}

/// Get one aggregated gateway session detail for a task.
/// 获取某个任务下单条 gateway session 的聚合详情。
pub async fn get_task_gateway_session_detail(
    State(gateway_state): State<GatewayState>,
    Path((task_id, session_id)): Path<(String, String)>,
    Query(query): Query<GetGatewaySessionDetailQuery>,
) -> Result<Json<GatewaySessionDetailResponse>, (StatusCode, Json<ErrorResponse>)> {
    let Some(session) = gateway_state.session_trigger_store.get_session(&session_id) else {
        return Err(gateway_runtime_not_found(
            "GATEWAY_SESSION_NOT_FOUND",
            format!("gateway session not found: {session_id}"),
        ));
    };
    if session.task_id != task_id {
        return Err(gateway_runtime_not_found(
            "GATEWAY_SESSION_NOT_FOUND",
            format!("gateway session not found under task: {session_id}"),
        ));
    }
    let trigger_limit = normalize_limit(query.trigger_limit);
    let triggers_page = gateway_state
        .session_trigger_store
        .list_triggers_for_task(
            &task_id,
            Some(&session_id),
            None,
            trigger_limit,
            query.trigger_page_token.as_deref(),
        )
        .map_err(map_gateway_page_token_error)?;
    let triggers = triggers_page
        .records
        .into_iter()
        .map(trigger_snapshot_response)
        .collect();
    Ok(Json(GatewaySessionDetailResponse {
        session: session_snapshot_response(session),
        triggers,
        next_page_token: triggers_page.next_page_token.unwrap_or_default(),
        has_more: triggers_page.has_more,
        retention_limited: triggers_page.retention.retention_limited,
        evicted_before_created_at_ms: triggers_page.retention.evicted_before_created_at_ms,
        retention_limit: triggers_page.retention.retention_limit,
    }))
}

/// Parse the public gateway session status filter.
/// 解析公开的 gateway session 状态过滤值。
fn parse_gateway_session_status(
    status: Option<&str>,
) -> Result<Option<GatewaySessionStatus>, (StatusCode, Json<ErrorResponse>)> {
    let Some(status) = status else {
        return Ok(None);
    };
    match status.trim().to_ascii_lowercase().as_str() {
        "open" => Ok(Some(GatewaySessionStatus::Open)),
        "closed" => Ok(Some(GatewaySessionStatus::Closed)),
        _ => Err(invalid_gateway_runtime_filter(
            "INVALID_GATEWAY_SESSION_STATUS",
            format!("unsupported gateway session status filter: {status}"),
        )),
    }
}

/// Parse the public gateway trigger status filter.
/// 解析公开的 gateway trigger 状态过滤值。
fn parse_gateway_trigger_status(
    status: Option<&str>,
) -> Result<Option<GatewayTriggerStatus>, (StatusCode, Json<ErrorResponse>)> {
    let Some(status) = status else {
        return Ok(None);
    };
    match status.trim().to_ascii_lowercase().as_str() {
        "pending" => Ok(Some(GatewayTriggerStatus::Pending)),
        "submitted" => Ok(Some(GatewayTriggerStatus::Submitted)),
        "failed" => Ok(Some(GatewayTriggerStatus::Failed)),
        _ => Err(invalid_gateway_runtime_filter(
            "INVALID_GATEWAY_TRIGGER_STATUS",
            format!("unsupported gateway trigger status filter: {status}"),
        )),
    }
}

/// Normalize the caller-provided list limit into a safe bounded value.
/// 将调用方给出的列表限制归一化为安全的有界值。
fn normalize_limit(limit: Option<usize>) -> usize {
    limit
        .unwrap_or(DEFAULT_GATEWAY_RUNTIME_LIMIT)
        .clamp(1, MAX_GATEWAY_RUNTIME_LIMIT)
}

fn map_gateway_page_token_error(
    error: GatewayReadPageTokenError,
) -> (StatusCode, Json<ErrorResponse>) {
    match error {
        GatewayReadPageTokenError::InvalidFormat => invalid_gateway_runtime_filter(
            "INVALID_GATEWAY_PAGE_TOKEN",
            "invalid gateway runtime page token".to_string(),
        ),
    }
}

/// Build a consistent bad-request error for gateway runtime read filters.
/// 为 gateway runtime 读过滤条件构造统一的 bad-request 错误。
fn invalid_gateway_runtime_filter(
    code: &str,
    message: String,
) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse {
            error: code.to_string(),
            message,
        }),
    )
}

/// Build a consistent not-found error for gateway runtime read APIs.
/// 为 gateway runtime 读接口构造统一的 not-found 错误。
fn gateway_runtime_not_found(code: &str, message: String) -> (StatusCode, Json<ErrorResponse>) {
    (
        StatusCode::NOT_FOUND,
        Json(ErrorResponse {
            error: code.to_string(),
            message,
        }),
    )
}

/// Convert an internal session record into its public snapshot form.
/// 将内部 session 记录转换为公开快照格式。
fn session_snapshot_response(record: GatewaySessionRecord) -> GatewaySessionSnapshotResponse {
    GatewaySessionSnapshotResponse {
        session_id: record.session_id,
        task_id: record.task_id,
        endpoint: record.endpoint,
        source: record.source.as_str().to_string(),
        status: record.status.as_str().to_string(),
        failure_class: record.failure_class.map(|value| value.as_str().to_string()),
        close_code: record.close_code,
        close_reason: record.close_reason,
        created_at_ms: record.created_at_ms,
        updated_at_ms: record.updated_at_ms,
        disconnected_at_ms: record.disconnected_at_ms,
    }
}

/// Convert an internal trigger record into its public snapshot form.
/// 将内部 trigger 记录转换为公开快照格式。
fn trigger_snapshot_response(record: GatewayTriggerRecord) -> GatewayTriggerSnapshotResponse {
    GatewayTriggerSnapshotResponse {
        trigger_id: record.trigger_id,
        session_id: record.session_id,
        task_id: record.task_id,
        source: record.source.as_str().to_string(),
        call_kind: record.call_kind.as_str().to_string(),
        requires_bootstrapped_instance: record.call_kind.requires_bootstrapped_instance(),
        function_name: record.function_name,
        timeout_ms: record.timeout_ms,
        status: record.status.as_str().to_string(),
        failure_class: record.failure_class.map(|value| value.as_str().to_string()),
        execution_id: record.execution_id,
        error_message: record.error_message,
        created_at_ms: record.created_at_ms,
        updated_at_ms: record.updated_at_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{
        admin_credential_service_client::AdminCredentialServiceClient,
        backend_registry_service_client::BackendRegistryServiceClient,
        execution_artifact_service_client::ExecutionArtifactServiceClient,
        execution_index_service_client::ExecutionIndexServiceClient,
        execution_registry_service_client::ExecutionRegistryServiceClient,
        global_settings_service_client::GlobalSettingsServiceClient,
        instance_registry_service_client::InstanceRegistryServiceClient,
        mcp_registry_service_client::McpRegistryServiceClient,
        node_service_client::NodeServiceClient, placement_service_client::PlacementServiceClient,
        task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient,
        task_service_client::TaskServiceClient,
    };
    use crate::sms::session_trigger_store::{
        GatewayFailureClass, GatewayTriggerCallKind, SessionTriggerStore, TriggerSourceKind,
    };
    use std::sync::Arc;
    use tokio_util::sync::CancellationToken;
    use uuid::Uuid;

    /// Create a minimal gateway state for handler unit tests.
    /// 为 handler 单测创建最小网关状态。
    async fn test_gateway_state(store: SessionTriggerStore) -> GatewayState {
        let channel =
            tonic::transport::Channel::from_static("http://localhost:50051").connect_lazy();
        let objects_dir = std::env::temp_dir()
            .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
            .to_string_lossy()
            .to_string();
        GatewayState {
            project_client: crate::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
            project_fs_client: crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
            config: Arc::new(crate::sms::config::SmsConfig::default()),
            node_client: NodeServiceClient::new(channel.clone()),
            task_client: TaskServiceClient::new(channel.clone()),
            task_assignment_client: TaskPlacementAssignmentServiceClient::new(channel.clone()),
            placement_client: PlacementServiceClient::new(channel.clone()),
            instance_registry_client: InstanceRegistryServiceClient::new(channel.clone()),
            execution_registry_client: ExecutionRegistryServiceClient::new(channel.clone()),
            execution_index_client: ExecutionIndexServiceClient::new(channel.clone()),
            execution_artifact_client: ExecutionArtifactServiceClient::new(channel.clone()),
            global_settings_client: GlobalSettingsServiceClient::new(channel.clone()),
            mcp_registry_client: McpRegistryServiceClient::new(channel.clone()),
            backend_registry_client: BackendRegistryServiceClient::new(channel.clone()),
            ai_backend_control_plane_client:
                crate::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::new(channel.clone()),
            admin_credential_client: AdminCredentialServiceClient::new(channel.clone()),
            session_trigger_store: store,
            execution_stream_registry: crate::sms::gateway::ExecutionStreamRegistry::new(),
            cancel_token: CancellationToken::new(),
            max_upload_bytes: 64 * 1024 * 1024,
            blob_store: crate::sms::blob_store::local_fs_blob_store(objects_dir, std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(crate::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
            object_consumer_repository:
                crate::sms::object_consumers::test_object_consumer_repository(),
        }
    }

    #[tokio::test]
    async fn task_gateway_sessions_query_returns_structured_snapshots() {
        let store = SessionTriggerStore::default();
        let session = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        store.close_session_with_failure(
            &session.session_id,
            GatewayFailureClass::UpstreamUnavailable,
            1013,
            "upstream unavailable",
        );
        let response = list_task_gateway_sessions(
            State(test_gateway_state(store).await),
            Path("task-1".to_string()),
            Query(ListGatewaySessionsQuery {
                endpoint: Some("demo-agent".to_string()),
                status: Some("closed".to_string()),
                limit: Some(10),
                page_token: None,
            }),
        )
        .await
        .expect("query should succeed")
        .0;
        assert_eq!(response.sessions.len(), 1);
        assert_eq!(response.sessions[0].status, "closed");
        assert!(!response.has_more);
        assert!(response.next_page_token.is_empty());
        assert!(!response.retention_limited);
        assert_eq!(response.evicted_before_created_at_ms, 0);
        assert_eq!(response.retention_limit, 256);
        assert_eq!(
            response.sessions[0].failure_class.as_deref(),
            Some("upstream_unavailable")
        );
    }

    #[tokio::test]
    async fn task_gateway_triggers_query_returns_structured_snapshots() {
        let store = SessionTriggerStore::default();
        let session = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        let trigger = store.create_trigger(
            Some(&session.session_id),
            "task-1",
            TriggerSourceKind::Session,
            GatewayTriggerCallKind::DefaultEntry,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME,
            0,
        );
        store.mark_trigger_failed(
            &trigger.trigger_id,
            GatewayFailureClass::NoIdleInstance,
            "task has no idle instances available",
        );
        let response = list_task_gateway_triggers(
            State(test_gateway_state(store).await),
            Path("task-1".to_string()),
            Query(ListGatewayTriggersQuery {
                session_id: Some(session.session_id.clone()),
                status: Some("failed".to_string()),
                limit: Some(10),
                page_token: None,
            }),
        )
        .await
        .expect("query should succeed")
        .0;
        assert_eq!(response.triggers.len(), 1);
        assert_eq!(response.triggers[0].status, "failed");
        assert!(!response.has_more);
        assert!(response.next_page_token.is_empty());
        assert!(!response.retention_limited);
        assert_eq!(response.evicted_before_created_at_ms, 0);
        assert_eq!(response.retention_limit, 1024);
        assert_eq!(
            response.triggers[0].session_id.as_deref(),
            Some(session.session_id.as_str())
        );
        assert_eq!(
            response.triggers[0].failure_class.as_deref(),
            Some("no_idle_instance")
        );
        assert_eq!(response.triggers[0].call_kind, "default_entry");
        assert!(!response.triggers[0].requires_bootstrapped_instance);
    }

    #[tokio::test]
    async fn gateway_session_detail_query_returns_session_and_related_triggers() {
        let store = SessionTriggerStore::default();
        let session = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        let trigger = store.create_trigger(
            Some(&session.session_id),
            "task-1",
            TriggerSourceKind::Session,
            GatewayTriggerCallKind::DefaultEntry,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME,
            0,
        );
        store.mark_trigger_submitted(&trigger.trigger_id, "exe-1");

        let response = get_task_gateway_session_detail(
            State(test_gateway_state(store).await),
            Path(("task-1".to_string(), session.session_id.clone())),
            Query(GetGatewaySessionDetailQuery {
                trigger_limit: Some(10),
                trigger_page_token: None,
            }),
        )
        .await
        .expect("detail query should succeed")
        .0;
        assert_eq!(response.session.session_id, session.session_id);
        assert_eq!(response.triggers.len(), 1);
        assert!(!response.has_more);
        assert!(response.next_page_token.is_empty());
        assert!(!response.retention_limited);
        assert_eq!(response.evicted_before_created_at_ms, 0);
        assert_eq!(response.retention_limit, 1024);
        assert_eq!(
            response.triggers[0].session_id.as_deref(),
            Some(response.session.session_id.as_str())
        );
        assert_eq!(response.triggers[0].execution_id, "exe-1");
    }

    #[tokio::test]
    async fn gateway_session_detail_query_rejects_foreign_task_lookup() {
        let store = SessionTriggerStore::default();
        let session = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        let err = get_task_gateway_session_detail(
            State(test_gateway_state(store).await),
            Path(("task-2".to_string(), session.session_id)),
            Query(GetGatewaySessionDetailQuery {
                trigger_limit: None,
                trigger_page_token: None,
            }),
        )
        .await
        .expect_err("foreign task lookup should fail");
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn invalid_gateway_runtime_filters_return_bad_request() {
        let err = list_task_gateway_sessions(
            State(test_gateway_state(SessionTriggerStore::default()).await),
            Path("task-1".to_string()),
            Query(ListGatewaySessionsQuery {
                endpoint: None,
                status: Some("weird".to_string()),
                limit: None,
                page_token: None,
            }),
        )
        .await
        .expect_err("invalid filter should fail");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn task_gateway_triggers_query_supports_detached_triggers() {
        let store = SessionTriggerStore::default();
        let trigger = store.create_trigger(
            None,
            "task-1",
            TriggerSourceKind::Schedule,
            GatewayTriggerCallKind::RemoteFunction,
            "handle_event",
            0,
        );
        store.mark_trigger_submitted(&trigger.trigger_id, "exe-1");
        let response = list_task_gateway_triggers(
            State(test_gateway_state(store).await),
            Path("task-1".to_string()),
            Query(ListGatewayTriggersQuery {
                session_id: None,
                status: Some("submitted".to_string()),
                limit: Some(10),
                page_token: None,
            }),
        )
        .await
        .expect("query should succeed")
        .0;
        assert_eq!(response.triggers.len(), 1);
        assert_eq!(response.triggers[0].source, "schedule");
        assert_eq!(response.triggers[0].session_id, None);
        assert_eq!(response.triggers[0].call_kind, "remote_function");
        assert!(response.triggers[0].requires_bootstrapped_instance);
        assert_eq!(response.triggers[0].function_name, "handle_event");
    }

    #[tokio::test]
    async fn task_gateway_sessions_query_returns_stable_pagination_metadata() {
        let store = SessionTriggerStore::default();
        let first = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        let second = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);

        let first_page = list_task_gateway_sessions(
            State(test_gateway_state(store.clone()).await),
            Path("task-1".to_string()),
            Query(ListGatewaySessionsQuery {
                endpoint: Some("demo-agent".to_string()),
                status: None,
                limit: Some(1),
                page_token: None,
            }),
        )
        .await
        .expect("first page should succeed")
        .0;
        assert_eq!(first_page.sessions.len(), 1);
        assert!(first_page.has_more);
        assert!(!first_page.next_page_token.is_empty());
        assert_eq!(first_page.sessions[0].session_id, second.session_id);

        let second_page = list_task_gateway_sessions(
            State(test_gateway_state(store).await),
            Path("task-1".to_string()),
            Query(ListGatewaySessionsQuery {
                endpoint: Some("demo-agent".to_string()),
                status: None,
                limit: Some(1),
                page_token: Some(first_page.next_page_token),
            }),
        )
        .await
        .expect("second page should succeed")
        .0;
        assert_eq!(second_page.sessions.len(), 1);
        assert!(!second_page.has_more);
        assert!(second_page.next_page_token.is_empty());
        assert_eq!(second_page.sessions[0].session_id, first.session_id);
    }

    #[tokio::test]
    async fn task_gateway_sessions_query_surfaces_retention_watermark() {
        let store = SessionTriggerStore::with_limits(
            crate::sms::session_trigger_store::SessionTriggerStoreLimits {
                max_sessions_per_task: 1,
                max_triggers_per_task: 1024,
                max_sessions_total: 4096,
                max_triggers_total: 16384,
            },
        );
        let first = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        let _second = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);

        let response = list_task_gateway_sessions(
            State(test_gateway_state(store).await),
            Path("task-1".to_string()),
            Query(ListGatewaySessionsQuery {
                endpoint: Some("demo-agent".to_string()),
                status: None,
                limit: Some(10),
                page_token: None,
            }),
        )
        .await
        .expect("query should succeed")
        .0;
        assert!(response.retention_limited);
        assert_eq!(response.evicted_before_created_at_ms, first.created_at_ms);
        assert_eq!(response.retention_limit, 1);
    }

    #[tokio::test]
    async fn invalid_gateway_page_token_returns_bad_request() {
        let err = list_task_gateway_triggers(
            State(test_gateway_state(SessionTriggerStore::default()).await),
            Path("task-1".to_string()),
            Query(ListGatewayTriggersQuery {
                session_id: None,
                status: None,
                limit: Some(10),
                page_token: Some("not-a-valid-token".to_string()),
            }),
        )
        .await
        .expect_err("invalid page token should fail");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }
}
