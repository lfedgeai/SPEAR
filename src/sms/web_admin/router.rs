use axum::{
    extract::{Path, Query},
    routing::{delete, get, post, put},
    Json, Router,
};

use crate::sms::gateway::GatewayState;
use crate::sms::handlers::{
    delete_object, download_execution_artifact_admin, download_execution_logs_admin,
    download_object, get_execution_artifact_admin, get_execution_captures_admin,
    get_execution_logs_admin, get_object_admin_meta, get_object_consumers,
    get_object_storage_status, get_task_gateway_session_detail, list_execution_artifacts_admin,
    list_objects, list_task_gateway_sessions, list_task_gateway_triggers, pin_object,
    release_object, retain_object, unpin_object, upload_object, GetGatewaySessionDetailQuery,
    ListGatewaySessionsQuery, ListGatewayTriggersQuery,
};

use super::types::{ListQuery, PageTokenQuery, StreamQuery};

pub fn create_admin_router(state: GatewayState) -> Router {
    Router::new()
        .route("/", get(super::admin_index))
        .route("/admin", get(super::admin_index))
        .route("/admin/", get(super::admin_index))
        .route("/admin/static/{*path}", get(super::admin_static))
        .route(
            "/admin/api/dashboard",
            get({
                let state = state.clone();
                move || super::dashboard::get_dashboard(state.clone())
            }),
        )
        .route(
            "/admin/api/dashboard/terminations",
            get({
                let state = state.clone();
                move |query| super::dashboard::terminations(state.clone(), query)
            }),
        )
        .route(
            "/admin/api/nodes",
            get({
                let state = state.clone();
                move |q: Query<ListQuery>| super::list_nodes(state.clone(), q)
            }),
        )
        .route(
            "/admin/api/nodes/{uuid}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_node_detail(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/nodes/{uuid}/ai/credentials",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_node_ai_credential_sync(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/nodes/stream",
            get({
                let state = state.clone();
                move |q: Query<StreamQuery>| super::nodes_stream(state.clone(), q)
            }),
        )
        .route(
            "/admin/api/stats",
            get({
                let state = state.clone();
                move || super::get_stats(state.clone())
            }),
        )
        .route(
            "/admin/api/settings/execution-archive",
            get({
                let state = state.clone();
                move || super::get_execution_archive_settings_admin(state.clone())
            }),
        )
        .route(
            "/admin/api/settings/execution-archive",
            put({
                let state = state.clone();
                move |body: Json<super::UpdateExecutionArchiveSettingsBody>| {
                    super::update_execution_archive_settings_admin(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/nodes/{uuid}/backends",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_node_backends(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/ai-backends",
            get({
                let state = state.clone();
                move |q: Query<super::types::AiBackendsQuery>| {
                    super::list_ai_backends_admin(state.clone(), q)
                }
            }),
        )
        .route(
            "/admin/api/ai-backends",
            post({
                let state = state.clone();
                move |body: Json<super::AiBackendWriteBody>| {
                    super::create_ai_backend_admin(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/ai-backends/preflight",
            post({
                let state = state.clone();
                move |body: Json<super::AiBackendPreflightBody>| {
                    super::preflight_ai_backend_admin(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/ai-backends/{backend_id}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_ai_backend_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/ai-backends/{backend_id}",
            put({
                let state = state.clone();
                move |p: Path<String>, body: Json<super::AiBackendWriteBody>| {
                    super::update_ai_backend_admin(state.clone(), p, body)
                }
            }),
        )
        .route(
            "/admin/api/ai-backends/{backend_id}",
            delete({
                let state = state.clone();
                move |p: Path<String>| super::delete_ai_backend_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/ai-backends/{backend_id}/desired-state",
            post({
                let state = state.clone();
                move |p: Path<String>, body: Json<super::SetAiBackendDesiredStateBody>| {
                    super::set_ai_backend_desired_state_admin(state.clone(), p, body)
                }
            }),
        )
        .route(
            "/admin/api/ai-backend-placements",
            get({
                let state = state.clone();
                move |q: Query<super::AiBackendPlacementsQuery>| {
                    super::list_ai_backend_placements_admin(state.clone(), q)
                }
            }),
        )
        .route(
            "/admin/api/ai-backend-placements",
            post({
                let state = state.clone();
                move |body: Json<super::AiBackendPlacementWriteBody>| {
                    super::upsert_ai_backend_placement_admin(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/ai-backend-placements/{placement_id}",
            delete({
                let state = state.clone();
                move |p: Path<String>| super::delete_ai_backend_placement_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/ai-backend-assignments/{node_uuid}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::list_ai_backend_assignments_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/ai-backend-statuses/{backend_id}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::list_ai_backend_node_statuses_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/ai-model-views",
            get({
                let state = state.clone();
                move |q: Query<super::types::AiModelViewsQuery>| {
                    super::list_ai_model_views_admin(state.clone(), q)
                }
            }),
        )
        .route(
            "/admin/api/credentials",
            get({
                let state = state.clone();
                move |query| super::list_credentials_admin(state.clone(), query)
            }),
        )
        .route(
            "/admin/api/credentials",
            post({
                let state = state.clone();
                move |body: Json<super::UpsertCredentialBody>| {
                    super::upsert_credential_admin(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/credentials/{name}",
            delete({
                let state = state.clone();
                move |p: Path<String>| super::delete_credential_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/ai/credentials",
            get({
                let state = state.clone();
                move |query| super::list_credentials_admin(state.clone(), query)
            }),
        )
        .route(
            "/admin/api/ai/credentials",
            post({
                let state = state.clone();
                move |body: Json<super::UpsertCredentialBody>| {
                    super::upsert_credential_admin(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/ai/credentials/{name}",
            delete({
                let state = state.clone();
                move |p: Path<String>| super::delete_credential_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/mcp/servers",
            get({
                let state = state.clone();
                move |query| super::list_mcp_servers(state.clone(), query)
            }),
        )
        .route(
            "/admin/api/mcp/servers/{server_id}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_mcp_server(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/mcp/servers",
            post({
                let state = state.clone();
                move |body: Json<super::McpServerUpsertBody>| {
                    super::upsert_mcp_server(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/mcp/servers/preview",
            post({
                let state = state.clone();
                move |body: Json<super::McpServerPreviewBody>| {
                    super::preview_mcp_server(state.clone(), body)
                }
            }),
        )
        .route(
            "/admin/api/mcp/servers/{server_id}",
            delete({
                let state = state.clone();
                move |p: Path<String>| super::delete_mcp_server(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/tasks",
            get({
                let state = state.clone();
                move |q: Query<ListQuery>| super::list_tasks(state.clone(), q)
            }),
        )
        .route(
            "/admin/api/tasks",
            post({
                let state = state.clone();
                move |payload: axum::extract::Json<super::CreateTaskBody>| {
                    super::create_task(state.clone(), payload)
                }
            }),
        )
        .route(
            "/admin/api/tasks/{task_id}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_task_detail(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/tasks/{task_id}",
            delete({
                let state = state.clone();
                move |p: Path<String>, payload: axum::extract::Json<super::DeleteTaskBody>| {
                    super::delete_task_admin(state.clone(), p, payload)
                }
            }),
        )
        .route(
            "/admin/api/tasks/{task_id}/instances",
            get({
                let state = state.clone();
                move |p: Path<String>, q: Query<PageTokenQuery>| {
                    super::list_task_instances_admin(state.clone(), p, q)
                }
            }),
        )
        .route(
            "/admin/api/tasks/{task_id}/gateway-sessions",
            get({
                let state = state.clone();
                move |p: Path<String>, q: Query<ListGatewaySessionsQuery>| {
                    list_task_gateway_sessions(axum::extract::State(state.clone()), p, q)
                }
            }),
        )
        .route(
            "/admin/api/tasks/{task_id}/gateway-sessions/{session_id}",
            get({
                let state = state.clone();
                move |p: Path<(String, String)>, q: Query<GetGatewaySessionDetailQuery>| {
                    get_task_gateway_session_detail(axum::extract::State(state.clone()), p, q)
                }
            }),
        )
        .route(
            "/admin/api/tasks/{task_id}/gateway-triggers",
            get({
                let state = state.clone();
                move |p: Path<String>, q: Query<ListGatewayTriggersQuery>| {
                    list_task_gateway_triggers(axum::extract::State(state.clone()), p, q)
                }
            }),
        )
        .route(
            "/admin/api/instances/{instance_id}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_instance_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/instances/{instance_id}/executions",
            get({
                let state = state.clone();
                move |p: Path<String>, q: Query<PageTokenQuery>| {
                    super::list_instance_executions_admin(state.clone(), p, q)
                }
            }),
        )
        .route(
            "/admin/api/instances/{instance_id}/destroy",
            post({
                let state = state.clone();
                move |p: Path<String>, body: axum::extract::Json<super::DestroyInstanceBody>| {
                    super::destroy_instance_admin(state.clone(), p, body)
                }
            }),
        )
        .route(
            "/admin/api/invocations",
            post({
                let state = state.clone();
                move |payload: axum::extract::Json<super::CreateExecutionBody>| {
                    super::create_invocation(state.clone(), payload)
                }
            }),
        )
        .route(
            "/admin/api/executions",
            get({
                let state = state.clone();
                move |q: Query<super::types::ExecutionHistoryQuery>| {
                    super::list_execution_history_admin(state.clone(), q)
                }
            }),
        )
        // Limit request bytes as well as batch size before archive cleanup.
        // 归档清理前同时限制请求字节数和批量条数。
        .route(
            "/admin/api/executions/batch-delete",
            post({
                let state = state.clone();
                move |body: Json<super::execution_delete::BatchDeleteBody>| {
                    super::execution_delete::delete_batch(state.clone(), body)
                }
            })
            .layer(axum::extract::DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/admin/api/executions/{execution_id}",
            get({
                let state = state.clone();
                move |p: Path<String>| super::get_execution_admin(state.clone(), p)
            })
            .delete({
                let state = state.clone();
                move |p: Path<String>| super::delete_execution_admin(state.clone(), p)
            }),
        )
        .route(
            "/admin/api/executions/{execution_id}/terminate",
            post({
                let state = state.clone();
                move |p: Path<String>, body: axum::extract::Json<super::TerminateExecutionBody>| {
                    super::terminate_execution_admin(state.clone(), p, body)
                }
            }),
        )
        .route(
            "/admin/api/executions/{execution_id}/logs",
            get(get_execution_logs_admin),
        )
        .route(
            "/admin/api/executions/{execution_id}/logs/download",
            get(download_execution_logs_admin),
        )
        .route(
            "/admin/api/executions/{execution_id}/artifacts",
            get(list_execution_artifacts_admin),
        )
        .route(
            "/admin/api/executions/{execution_id}/captures",
            get(get_execution_captures_admin),
        )
        .route(
            "/admin/api/executions/{execution_id}/artifacts/meta/{*artifact_path}",
            get(get_execution_artifact_admin),
        )
        .route(
            "/admin/api/executions/{execution_id}/artifacts/content/{*artifact_path}",
            get(download_execution_artifact_admin),
        )
        .route("/admin/api/objects", get(list_objects))
        .route("/admin/api/objects", post(upload_object))
        .route("/admin/api/objects/{key}", get(get_object_admin_meta))
        .route("/admin/api/objects/{key}", delete(delete_object))
        .route(
            "/admin/api/objects/{key}/consumers",
            get(get_object_consumers),
        )
        .route("/admin/api/objects/{key}/content", get(download_object))
        .route("/admin/api/objects/{key}/retain", post(retain_object))
        .route("/admin/api/objects/{key}/release", post(release_object))
        .route("/admin/api/objects/{key}/pin", post(pin_object))
        .route("/admin/api/objects/{key}/unpin", post(unpin_object))
        .route(
            "/admin/api/object-storage/status",
            get(get_object_storage_status),
        )
        .merge(super::project_admin::routes())
        .merge(super::project_fs_admin::routes())
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Method, Request, StatusCode},
    };
    use std::sync::Arc;
    use tokio_util::sync::CancellationToken;
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::proto::sms::{
        admin_credential_service_client::AdminCredentialServiceClient,
        backend_registry_service_client::BackendRegistryServiceClient,
        execution_index_service_client::ExecutionIndexServiceClient,
        execution_registry_service_client::ExecutionRegistryServiceClient,
        instance_registry_service_client::InstanceRegistryServiceClient,
        mcp_registry_service_client::McpRegistryServiceClient,
        node_service_client::NodeServiceClient, placement_service_client::PlacementServiceClient,
        task_service_client::TaskServiceClient,
    };
    use crate::sms::gateway::{ExecutionStreamRegistry, GatewayState};

    /// Build one admin-router state that includes the gateway runtime read model.
    /// 构造一个包含 gateway runtime 读模型的管理端路由状态。
    async fn create_mock_gateway_state() -> GatewayState {
        let channel =
            tonic::transport::Channel::from_static("http://localhost:50051").connect_lazy();
        let objects_dir = std::env::temp_dir()
            .join(format!("spear-admin-objects-{}", Uuid::new_v4()))
            .to_string_lossy()
            .to_string();

        GatewayState {
            project_client: crate::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
            project_fs_client: crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
            config: Arc::new(crate::sms::config::SmsConfig::default()),
            node_client: NodeServiceClient::new(channel.clone()),
            task_client: TaskServiceClient::new(channel.clone()),
            task_assignment_client: crate::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(channel.clone()),
            placement_client: PlacementServiceClient::new(channel.clone()),
            instance_registry_client: InstanceRegistryServiceClient::new(channel.clone()),
            execution_registry_client: ExecutionRegistryServiceClient::new(channel.clone()),
            execution_index_client: ExecutionIndexServiceClient::new(channel.clone()),
            execution_artifact_client:
                crate::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(channel.clone()),
            global_settings_client:
                crate::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(
                    channel.clone(),
                ),
            mcp_registry_client: McpRegistryServiceClient::new(channel.clone()),
            backend_registry_client: BackendRegistryServiceClient::new(channel.clone()),
            ai_backend_control_plane_client:
                crate::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::new(channel.clone()),
            admin_credential_client: AdminCredentialServiceClient::new(channel.clone()),
            session_trigger_store: crate::sms::session_trigger_store::SessionTriggerStore::default(),
            execution_stream_registry: ExecutionStreamRegistry::new(),
            cancel_token: CancellationToken::new(),
            max_upload_bytes: 64 * 1024 * 1024,
            blob_store: crate::sms::blob_store::local_fs_blob_store(objects_dir, std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(crate::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
            object_consumer_repository:
                crate::sms::object_consumers::test_object_consumer_repository(),
        }
    }

    #[tokio::test]
    async fn admin_router_exposes_gateway_runtime_routes() {
        let app = create_admin_router(create_mock_gateway_state().await);
        let probes = vec![
            (
                Method::GET,
                "/admin/api/tasks/task-1/gateway-sessions?limit=10",
                vec![StatusCode::OK, StatusCode::BAD_REQUEST],
            ),
            (
                Method::GET,
                "/admin/api/tasks/task-1/gateway-triggers?limit=10",
                vec![StatusCode::OK, StatusCode::BAD_REQUEST],
            ),
            (
                Method::GET,
                "/admin/api/tasks/task-1/gateway-sessions/session-1?trigger_limit=10",
                vec![
                    StatusCode::OK,
                    StatusCode::NOT_FOUND,
                    StatusCode::BAD_REQUEST,
                ],
            ),
        ];

        for (method, uri, matched_statuses) in probes {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method.clone())
                        .uri(uri)
                        .body(Body::empty())
                        .expect("build request"),
                )
                .await
                .expect("route request");
            assert!(
                matched_statuses.contains(&response.status()),
                "admin route {} {} should be matched, got {}",
                method,
                uri,
                response.status()
            );
        }
    }
}
