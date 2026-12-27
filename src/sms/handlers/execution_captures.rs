use crate::proto::sms::ListExecutionArtifactsRequest;
use crate::sms::execution_artifacts::{build_execution_capture_manifest, StoredExecutionArtifact};
use crate::sms::gateway::GatewayState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;

/// Return the execution capture manifest exposed through archive artifacts.
/// 返回通过 archive artifacts 暴露出来的 execution capture manifest。
pub async fn get_execution_captures_admin(
    State(state): State<GatewayState>,
    Path(execution_id): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let mut client = state.execution_artifact_client.clone();
    let artifacts = list_capture_artifacts(&mut client, &execution_id).await?;
    let manifest = build_execution_capture_manifest(&execution_id, artifacts);
    if manifest.captures.is_empty() {
        return Ok(Json(json!({
            "found": false,
            "execution_id": execution_id,
            "manifest": {
                "execution_id": execution_id,
                "captures": [],
                "next_capture_index": 1,
            }
        })));
    }
    Ok(Json(json!({
        "found": true,
        "execution_id": execution_id,
        "manifest": manifest,
    })))
}

async fn list_capture_artifacts(
    client: &mut crate::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient<
        tonic::transport::Channel,
    >,
    execution_id: &str,
) -> Result<Vec<StoredExecutionArtifact>, StatusCode> {
    let mut page_token = String::new();
    let mut artifacts = Vec::new();
    loop {
        let response = client
            .list_execution_artifacts(ListExecutionArtifactsRequest {
                execution_id: execution_id.to_string(),
                prefix: "backend_calls/capture-".to_string(),
                limit: 1000,
                page_token: page_token.clone(),
            })
            .await
            .map_err(map_artifact_service_status_to_http)?
            .into_inner();
        artifacts.extend(
            response
                .artifacts
                .into_iter()
                .map(|artifact| StoredExecutionArtifact {
                    execution_id: artifact.execution_id,
                    path: artifact.path,
                    blob_key: String::new(),
                    content_type: normalize_proto_optional_string(artifact.content_type),
                    content_encoding: normalize_proto_optional_string(artifact.content_encoding),
                    size_bytes: artifact.size_bytes,
                    created_at_ms: artifact.created_at_ms.max(0) as u64,
                    metadata: artifact.metadata,
                }),
        );
        if response.next_page_token.trim().is_empty() {
            break;
        }
        page_token = response.next_page_token;
    }
    Ok(artifacts)
}

fn map_artifact_service_status_to_http(status: tonic::Status) -> StatusCode {
    match status.code() {
        tonic::Code::InvalidArgument => StatusCode::BAD_REQUEST,
        tonic::Code::NotFound => StatusCode::NOT_FOUND,
        tonic::Code::FailedPrecondition => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn normalize_proto_optional_string(value: String) -> Option<String> {
    let value = value.trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use crate::proto::sms::{
        admin_credential_service_client::AdminCredentialServiceClient,
        ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient,
        backend_registry_service_client::BackendRegistryServiceClient,
        execution_artifact_service_client::ExecutionArtifactServiceClient,
        execution_artifact_service_server::ExecutionArtifactServiceServer,
        execution_index_service_client::ExecutionIndexServiceClient,
        execution_registry_service_client::ExecutionRegistryServiceClient,
        instance_registry_service_client::InstanceRegistryServiceClient,
        mcp_registry_service_client::McpRegistryServiceClient,
        node_service_client::NodeServiceClient, placement_service_client::PlacementServiceClient,
        task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient,
        task_service_client::TaskServiceClient, PutExecutionArtifactRequest,
    };
    use crate::sms::blob_store::local_fs_blob_store;
    use crate::sms::config::SmsConfig;
    use crate::sms::gateway::ExecutionStreamRegistry;
    use crate::sms::service::SmsServiceImpl;
    use crate::sms::services::{node_service::NodeService, resource_service::ResourceService};
    use crate::sms::web_admin::create_admin_router;
    use crate::storage::kv::KvStoreConfig;
    use axum::body::{self, Body};
    use axum::http::{Request, StatusCode};
    use axum::Router;
    use std::collections::HashMap;
    use std::sync::Arc;
    use tempfile::TempDir;
    use tokio::net::TcpListener;
    use tokio::sync::RwLock;
    use tokio_stream::wrappers::TcpListenerStream;
    use tokio_util::sync::CancellationToken;
    use tonic::transport::{Channel, Server};
    use tower::ServiceExt;

    struct CaptureAdminHarness {
        router: Router,
        artifact_client: ExecutionArtifactServiceClient<Channel>,
        grpc_cancel: CancellationToken,
        _blob_dir: TempDir,
        _logs_dir: TempDir,
    }

    impl Drop for CaptureAdminHarness {
        fn drop(&mut self) {
            self.grpc_cancel.cancel();
        }
    }

    async fn make_harness() -> CaptureAdminHarness {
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
                .add_service(ExecutionArtifactServiceServer::new(service_clone))
                .serve_with_incoming_shutdown(
                    TcpListenerStream::new(grpc_listener),
                    grpc_cancel_clone.cancelled(),
                )
                .await;
        });

        let channel = Channel::from_shared(format!("http://{}", grpc_addr))
            .expect("grpc uri")
            .connect()
            .await
            .expect("connect grpc channel");
        let artifact_client = ExecutionArtifactServiceClient::new(channel.clone());
        let router = create_admin_router(crate::sms::gateway::GatewayState {
            project_client: crate::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
            project_fs_client: crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
            config: Arc::new(config),
            instance_registry_client: InstanceRegistryServiceClient::new(channel.clone()),
            node_client: NodeServiceClient::new(channel.clone()),
            task_client: TaskServiceClient::new(channel.clone()),
            task_assignment_client: TaskPlacementAssignmentServiceClient::new(channel.clone()),
            placement_client: PlacementServiceClient::new(channel.clone()),
            execution_registry_client: ExecutionRegistryServiceClient::new(channel.clone()),
            execution_index_client: ExecutionIndexServiceClient::new(channel.clone()),
            execution_artifact_client: ExecutionArtifactServiceClient::new(channel.clone()),
            global_settings_client:
                crate::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(
                    channel.clone(),
                ),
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

        CaptureAdminHarness {
            router,
            artifact_client,
            grpc_cancel,
            _blob_dir: blob_dir,
            _logs_dir: logs_dir,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn get_execution_captures_admin_groups_authoritative_capture_artifacts() {
        let mut harness = make_harness().await;
        harness
            .artifact_client
            .put_execution_artifact(PutExecutionArtifactRequest {
                execution_id: "exec-captures-1".to_string(),
                path: "backend_calls/capture-1/request.json".to_string(),
                content_type: "application/json".to_string(),
                content_encoding: String::new(),
                metadata: HashMap::from([
                    ("layer".to_string(), "request".to_string()),
                    ("mode".to_string(), "single".to_string()),
                    ("captured_at_ms".to_string(), "123".to_string()),
                ]),
                body: br#"{"messages":[]}"#.to_vec(),
            })
            .await
            .expect("put request artifact");
        harness
            .artifact_client
            .put_execution_artifact(PutExecutionArtifactRequest {
                execution_id: "exec-captures-1".to_string(),
                path: "backend_calls/capture-1/semantic.json".to_string(),
                content_type: "application/json".to_string(),
                content_encoding: String::new(),
                metadata: HashMap::from([
                    ("layer".to_string(), "semantic".to_string()),
                    ("mode".to_string(), "single".to_string()),
                    ("captured_at_ms".to_string(), "123".to_string()),
                ]),
                body: br#"{"backend":"stub"}"#.to_vec(),
            })
            .await
            .expect("put semantic artifact");

        let response = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/admin/api/executions/exec-captures-1/captures")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("captures response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("response body");
        let json: serde_json::Value = serde_json::from_slice(&body).expect("captures json");
        assert_eq!(json["found"], true);
        assert_eq!(json["manifest"]["captures"][0]["capture_index"], 1);
        assert_eq!(
            json["manifest"]["captures"][0]["metadata"]["mode"],
            "single"
        );
        assert_eq!(
            json["manifest"]["captures"][0]["artifacts"][0]["layer"],
            "semantic"
        );
        assert_eq!(
            json["manifest"]["captures"][0]["artifacts"][1]["layer"],
            "request"
        );
        assert_eq!(json["manifest"]["next_capture_index"], 2);
    }
}
