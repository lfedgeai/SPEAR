use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::proto::sms::{
    GetGlobalExecutionArchiveSettingsRequest, UpdateGlobalExecutionArchiveSettingsRequest,
};
use crate::sms::gateway::GatewayState;

/// Request body for updating execution archive settings / 更新 execution archive 设置的请求体
#[derive(Debug, Deserialize)]
pub(crate) struct UpdateExecutionArchiveSettingsBody {
    pub execution_artifacts_enabled: bool,
}

/// Response payload for execution archive settings / execution archive 设置响应
#[derive(Debug, Serialize)]
pub(crate) struct ExecutionArchiveSettingsResponse {
    pub settings: ExecutionArchiveSettingsJson,
}

/// JSON shape returned to Web Admin / 返回给 Web Admin 的 JSON 结构
#[derive(Debug, Serialize)]
pub(crate) struct ExecutionArchiveSettingsJson {
    pub execution_artifacts_enabled: bool,
    pub updated_at_ms: i64,
}

/// Read the persisted execution archive settings / 读取持久化的 execution archive 设置
pub(crate) async fn get_execution_archive_settings_admin(
    state: GatewayState,
) -> Result<Json<ExecutionArchiveSettingsResponse>, StatusCode> {
    let mut client = state.global_settings_client.clone();
    let response = client
        .get_global_execution_archive_settings(GetGlobalExecutionArchiveSettingsRequest {})
        .await
        .map_err(grpc_status_to_http)?
        .into_inner();
    Ok(Json(ExecutionArchiveSettingsResponse {
        settings: settings_json(response.settings),
    }))
}

/// Update the persisted execution archive settings / 更新持久化的 execution archive 设置
pub(crate) async fn update_execution_archive_settings_admin(
    state: GatewayState,
    Json(body): Json<UpdateExecutionArchiveSettingsBody>,
) -> Result<Json<ExecutionArchiveSettingsResponse>, StatusCode> {
    let mut client = state.global_settings_client.clone();
    let response = client
        .update_global_execution_archive_settings(UpdateGlobalExecutionArchiveSettingsRequest {
            execution_artifacts_enabled: body.execution_artifacts_enabled,
        })
        .await
        .map_err(grpc_status_to_http)?
        .into_inner();
    Ok(Json(ExecutionArchiveSettingsResponse {
        settings: settings_json(response.settings),
    }))
}

fn settings_json(
    settings: Option<crate::proto::sms::GlobalExecutionArchiveSettings>,
) -> ExecutionArchiveSettingsJson {
    let settings = settings.unwrap_or(crate::proto::sms::GlobalExecutionArchiveSettings {
        execution_artifacts_enabled: true,
        updated_at_ms: 0,
    });
    ExecutionArchiveSettingsJson {
        execution_artifacts_enabled: settings.execution_artifacts_enabled,
        updated_at_ms: settings.updated_at_ms,
    }
}

fn grpc_status_to_http(status: tonic::Status) -> StatusCode {
    match status.code() {
        tonic::Code::InvalidArgument => StatusCode::BAD_REQUEST,
        tonic::Code::NotFound => StatusCode::NOT_FOUND,
        tonic::Code::FailedPrecondition => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::json;
    use tonic::transport::{Channel, Server};
    use tower::ServiceExt;

    use crate::proto::sms::{
        admin_credential_service_client::AdminCredentialServiceClient,
        ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient,
        backend_registry_service_client::BackendRegistryServiceClient,
        execution_artifact_service_client::ExecutionArtifactServiceClient,
        execution_index_service_client::ExecutionIndexServiceClient,
        execution_registry_service_client::ExecutionRegistryServiceClient,
        global_settings_service_client::GlobalSettingsServiceClient,
        global_settings_service_server::GlobalSettingsServiceServer,
        instance_registry_service_client::InstanceRegistryServiceClient,
        mcp_registry_service_client::McpRegistryServiceClient,
        node_service_client::NodeServiceClient, placement_service_client::PlacementServiceClient,
        task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient,
        task_service_client::TaskServiceClient,
    };
    use crate::sms::blob_store::local_fs_blob_store;
    use crate::sms::config::SmsConfig;
    use crate::sms::gateway::ExecutionStreamRegistry;
    use crate::sms::service::SmsServiceImpl;
    use crate::sms::services::{node_service::NodeService, resource_service::ResourceService};
    use crate::sms::web_admin::create_admin_router;
    use crate::storage::kv::KvStoreConfig;
    use tempfile::TempDir;
    use tokio::net::TcpListener;
    use tokio::sync::RwLock;
    use tokio_stream::wrappers::TcpListenerStream;
    use tokio_util::sync::CancellationToken;

    struct SettingsHarness {
        router: axum::Router,
        _grpc_cancel: CancellationToken,
        _blob_dir: TempDir,
        _logs_dir: TempDir,
    }

    async fn make_harness() -> SettingsHarness {
        let blob_dir = tempfile::tempdir().expect("temp blob dir");
        let logs_dir = tempfile::tempdir().expect("temp logs dir");
        let mut config = SmsConfig::default();
        config.database.db_type = "memory".to_string();
        config.index_kv = Some(KvStoreConfig::memory());
        config.object_storage.local_fs.root_dir = blob_dir.path().to_string_lossy().to_string();
        config.execution_logs_dir = logs_dir.path().to_string_lossy().to_string();

        let service = SmsServiceImpl::new(
            Arc::new(RwLock::new(NodeService::new())),
            Arc::new(ResourceService::new()),
            Arc::new(config.clone()),
        )
        .await
        .unwrap();

        let grpc_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind grpc listener");
        let grpc_addr = grpc_listener.local_addr().expect("grpc addr");
        let grpc_cancel = CancellationToken::new();
        let grpc_cancel_clone = grpc_cancel.clone();
        let service_clone = service.clone();
        tokio::spawn(async move {
            let _ = Server::builder()
                .add_service(GlobalSettingsServiceServer::new(service_clone))
                .serve_with_incoming_shutdown(
                    TcpListenerStream::new(grpc_listener),
                    grpc_cancel_clone.cancelled(),
                )
                .await;
        });

        let channel = Channel::from_shared(format!("http://{}", grpc_addr))
            .expect("grpc url")
            .connect()
            .await
            .expect("connect grpc");

        let router = create_admin_router(crate::sms::gateway::GatewayState {
            project_client: crate::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
            project_fs_client: crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
            config: Arc::new(config),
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
            ai_backend_control_plane_client: AiBackendControlPlaneServiceClient::new(
                channel.clone(),
            ),
            admin_credential_client: AdminCredentialServiceClient::new(channel.clone()),
            session_trigger_store: crate::sms::session_trigger_store::SessionTriggerStore::default(
            ),
            execution_stream_registry: ExecutionStreamRegistry::new(),
            cancel_token: CancellationToken::new(),
            max_upload_bytes: 8 * 1024 * 1024,
            blob_store: local_fs_blob_store(blob_dir.path().to_string_lossy().to_string(), std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(crate::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
            object_consumer_repository:
                crate::sms::object_consumers::test_object_consumer_repository(),
        });

        SettingsHarness {
            router,
            _grpc_cancel: grpc_cancel,
            _blob_dir: blob_dir,
            _logs_dir: logs_dir,
        }
    }

    #[tokio::test]
    async fn admin_can_get_and_update_execution_archive_settings() {
        let harness = make_harness().await;

        let initial = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/admin/api/settings/execution-archive")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("get settings response");
        assert_eq!(initial.status(), StatusCode::OK);

        let update = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/admin/api/settings/execution-archive")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "execution_artifacts_enabled": false }).to_string(),
                    ))
                    .expect("request"),
            )
            .await
            .expect("update settings response");
        assert_eq!(update.status(), StatusCode::OK);

        let body = axum::body::to_bytes(update.into_body(), usize::MAX)
            .await
            .expect("read body");
        let value: serde_json::Value = serde_json::from_slice(&body).expect("parse response body");
        assert_eq!(
            value,
            json!({
                "settings": {
                    "execution_artifacts_enabled": false,
                    "updated_at_ms": value["settings"]["updated_at_ms"].as_i64().expect("ts")
                }
            })
        );
    }
}
