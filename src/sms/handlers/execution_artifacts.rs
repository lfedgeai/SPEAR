use crate::proto::sms::{
    DownloadExecutionArtifactRequest, GetExecutionArtifactRequest, ListExecutionArtifactsRequest,
};
use crate::sms::gateway::GatewayState;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_ENCODING, CONTENT_TYPE};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

/// Query parameters for listing execution artifacts.
/// 列出 execution artifacts 的查询参数。
#[derive(Debug, Deserialize)]
pub struct ListExecutionArtifactsQuery {
    pub prefix: Option<String>,
    pub limit: Option<usize>,
    pub page_token: Option<String>,
}

/// List artifacts attached to one execution through the admin API.
/// 通过管理端 API 列出单个 execution 附带的 artifacts。
pub async fn list_execution_artifacts_admin(
    State(state): State<GatewayState>,
    Path(execution_id): Path<String>,
    Query(q): Query<ListExecutionArtifactsQuery>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let mut client = state.execution_artifact_client.clone();
    let response = client
        .list_execution_artifacts(ListExecutionArtifactsRequest {
            execution_id: execution_id.clone(),
            prefix: q.prefix.unwrap_or_default(),
            limit: q.limit.unwrap_or(200).clamp(1, 1000) as u32,
            page_token: q.page_token.unwrap_or_default(),
        })
        .await
        .map_err(grpc_status_to_http)?
        .into_inner();
    let artifacts = response
        .artifacts
        .into_iter()
        .map(|artifact| {
            json!({
                "execution_id": artifact.execution_id,
                "path": artifact.path,
                "content_type": if artifact.content_type.is_empty() { serde_json::Value::Null } else { json!(artifact.content_type) },
                "content_encoding": if artifact.content_encoding.is_empty() { serde_json::Value::Null } else { json!(artifact.content_encoding) },
                "size_bytes": artifact.size_bytes,
                "created_at_ms": artifact.created_at_ms,
                "metadata": artifact.metadata,
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "success": true,
        "execution_id": execution_id,
        "artifacts": artifacts,
        "next_page_token": response.next_page_token,
    })))
}

/// Return one execution artifact metadata row through the admin API.
/// 通过管理端 API 返回单个 execution artifact 的元数据。
pub async fn get_execution_artifact_admin(
    State(state): State<GatewayState>,
    Path((execution_id, artifact_path)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let mut client = state.execution_artifact_client.clone();
    let response = client
        .get_execution_artifact(GetExecutionArtifactRequest {
            execution_id: execution_id.clone(),
            path: artifact_path.clone(),
        })
        .await
        .map_err(grpc_status_to_http)?
        .into_inner();
    let Some(artifact) = response.artifact.filter(|_| response.found) else {
        return Ok(Json(json!({
            "found": false,
            "execution_id": execution_id,
            "path": artifact_path,
        })));
    };
    Ok(Json(json!({
        "found": true,
        "artifact": {
            "execution_id": artifact.execution_id,
            "path": artifact.path,
            "content_type": if artifact.content_type.is_empty() { serde_json::Value::Null } else { json!(artifact.content_type) },
            "content_encoding": if artifact.content_encoding.is_empty() { serde_json::Value::Null } else { json!(artifact.content_encoding) },
            "size_bytes": artifact.size_bytes,
            "created_at_ms": artifact.created_at_ms,
            "metadata": artifact.metadata,
        }
    })))
}

/// Download execution artifact content through the admin API.
/// 通过管理端 API 下载 execution artifact 内容。
pub async fn download_execution_artifact_admin(
    State(state): State<GatewayState>,
    Path((execution_id, artifact_path)): Path<(String, String)>,
) -> Result<impl IntoResponse, StatusCode> {
    let mut client = state.execution_artifact_client.clone();
    let response = client
        .download_execution_artifact(DownloadExecutionArtifactRequest {
            execution_id,
            path: artifact_path,
        })
        .await
        .map_err(grpc_status_to_http)?
        .into_inner();
    if !response.found {
        return Err(StatusCode::NOT_FOUND);
    }
    let mut builder = axum::response::Response::builder().header(
        CONTENT_TYPE,
        if response.content_type.trim().is_empty() {
            "application/octet-stream"
        } else {
            response.content_type.as_str()
        },
    );
    if !response.content_encoding.trim().is_empty() {
        builder = builder.header(CONTENT_ENCODING, response.content_encoding.as_str());
    }
    let response = builder
        .body(Body::from(response.body))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(response)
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
    use super::*;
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
    use axum::http::{header, Request, StatusCode};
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

    struct ArtifactAdminHarness {
        router: Router,
        artifact_client: ExecutionArtifactServiceClient<Channel>,
        grpc_cancel: CancellationToken,
        _blob_dir: TempDir,
        _logs_dir: TempDir,
    }

    impl Drop for ArtifactAdminHarness {
        fn drop(&mut self) {
            self.grpc_cancel.cancel();
        }
    }

    async fn make_harness() -> ArtifactAdminHarness {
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
            .expect("grpc url")
            .connect()
            .await
            .expect("connect grpc");
        let state = GatewayState {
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
        };

        ArtifactAdminHarness {
            router: create_admin_router(state),
            artifact_client: ExecutionArtifactServiceClient::new(channel),
            grpc_cancel,
            _blob_dir: blob_dir,
            _logs_dir: logs_dir,
        }
    }

    async fn seed_artifact(
        client: &mut ExecutionArtifactServiceClient<Channel>,
        execution_id: &str,
        path: &str,
        content_type: &str,
        content_encoding: &str,
        metadata: HashMap<String, String>,
        body: Vec<u8>,
    ) {
        client
            .put_execution_artifact(PutExecutionArtifactRequest {
                execution_id: execution_id.to_string(),
                path: path.to_string(),
                content_type: content_type.to_string(),
                content_encoding: content_encoding.to_string(),
                metadata,
                body,
            })
            .await
            .expect("seed artifact");
    }

    #[tokio::test]
    async fn admin_artifact_routes_round_trip_list_get_and_download() {
        let mut harness = make_harness().await;
        let execution_id = "exec-artifact-admin-1";
        let artifact_path = "backend_calls/capture-1/semantic.json";
        let artifact_body = br#"{"capture":{"mode":"tool_loop","capture_index":"1"}}"#.to_vec();
        seed_artifact(
            &mut harness.artifact_client,
            execution_id,
            artifact_path,
            "application/json",
            "gzip",
            HashMap::from([
                ("capture_index".to_string(), "1".to_string()),
                ("mode".to_string(), "tool_loop".to_string()),
            ]),
            artifact_body.clone(),
        )
        .await;

        let list_resp = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/admin/api/executions/{}/artifacts?prefix=backend_calls/",
                        execution_id
                    ))
                    .body(Body::empty())
                    .expect("list request"),
            )
            .await
            .expect("list response");
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list_json: serde_json::Value = serde_json::from_slice(
            &body::to_bytes(list_resp.into_body(), 1024 * 1024)
                .await
                .expect("list body"),
        )
        .expect("list json");
        assert_eq!(list_json["success"], serde_json::Value::Bool(true));
        assert_eq!(list_json["execution_id"], execution_id);
        assert_eq!(list_json["artifacts"][0]["path"], artifact_path);
        assert_eq!(
            list_json["artifacts"][0]["content_type"],
            "application/json"
        );
        assert_eq!(list_json["artifacts"][0]["content_encoding"], "gzip");

        let get_resp = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/admin/api/executions/{}/artifacts/meta/{}",
                        execution_id, artifact_path
                    ))
                    .body(Body::empty())
                    .expect("get request"),
            )
            .await
            .expect("get response");
        assert_eq!(get_resp.status(), StatusCode::OK);
        let get_json: serde_json::Value = serde_json::from_slice(
            &body::to_bytes(get_resp.into_body(), 1024 * 1024)
                .await
                .expect("get body"),
        )
        .expect("get json");
        assert_eq!(get_json["found"], serde_json::Value::Bool(true));
        assert_eq!(get_json["artifact"]["path"], artifact_path);
        assert_eq!(get_json["artifact"]["metadata"]["mode"], "tool_loop");

        let download_resp = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/admin/api/executions/{}/artifacts/content/{}",
                        execution_id, artifact_path
                    ))
                    .body(Body::empty())
                    .expect("download request"),
            )
            .await
            .expect("download response");
        assert_eq!(download_resp.status(), StatusCode::OK);
        assert_eq!(
            download_resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(
            download_resp
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|value| value.to_str().ok()),
            Some("gzip")
        );
        let download_body = body::to_bytes(download_resp.into_body(), 1024 * 1024)
            .await
            .expect("download body");
        assert_eq!(download_body.as_ref(), artifact_body.as_slice());
    }

    #[tokio::test]
    async fn admin_artifact_routes_report_missing_metadata_and_content() {
        let harness = make_harness().await;
        let execution_id = "exec-artifact-admin-missing";
        let artifact_path = "backend_calls/capture-9/semantic.json";

        let get_resp = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/admin/api/executions/{}/artifacts/meta/{}",
                        execution_id, artifact_path
                    ))
                    .body(Body::empty())
                    .expect("get missing request"),
            )
            .await
            .expect("get missing response");
        assert_eq!(get_resp.status(), StatusCode::OK);
        let get_json: serde_json::Value = serde_json::from_slice(
            &body::to_bytes(get_resp.into_body(), 1024 * 1024)
                .await
                .expect("get missing body"),
        )
        .expect("get missing json");
        assert_eq!(get_json["found"], serde_json::Value::Bool(false));
        assert_eq!(get_json["execution_id"], execution_id);
        assert_eq!(get_json["path"], artifact_path);

        let download_resp = harness
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/admin/api/executions/{}/artifacts/content/{}",
                        execution_id, artifact_path
                    ))
                    .body(Body::empty())
                    .expect("download missing request"),
            )
            .await
            .expect("download missing response");
        assert_eq!(download_resp.status(), StatusCode::NOT_FOUND);
    }
}
