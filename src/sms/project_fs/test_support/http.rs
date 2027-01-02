//! HTTP router backed by real gRPC and isolated storage / 真实 gRPC 与隔离存储支撑的 HTTP 路由。
//! Test-only adapter, not a production HTTP entrypoint / 仅供测试的适配器，不是生产 HTTP 入口。
use super::{test_support::Fixture, ProjectFsRpc};
use crate::{
    proto::sms::*,
    sms::{
        gateway::{ExecutionStreamRegistry, GatewayState},
        web_admin::create_admin_router,
    },
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use serde_json::Value;
use std::sync::Arc;
use tokio_stream::wrappers::TcpListenerStream;
use tokio_util::sync::CancellationToken;
use tonic::transport::{Channel, Server};
use tower::ServiceExt;

pub(super) struct HttpTestHarness {
    pub fixture: Fixture,
    pub router: Router,
    cancel: CancellationToken,
}

impl HttpTestHarness {
    pub async fn new(limit: usize) -> Self {
        let fixture = Fixture::with_kv(
            Arc::new(crate::storage::kv::MemoryKvStore::new()),
            limit,
            limit * 2,
        )
        .await;
        Self::with_fixture(fixture).await
    }

    /// Install backend fixtures before cloning the filesystem into RPC services.
    /// 在 RPC 服务克隆文件系统前安装后端夹具。
    pub async fn with_fixture(fixture: Fixture) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let cancel = CancellationToken::new();
        let shutdown = cancel.clone();
        let rpc = ProjectFsRpc(fixture.fs.sms.clone());
        tokio::spawn(async move {
            Server::builder()
                .add_service(
                    project_file_system_service_server::ProjectFileSystemServiceServer::new(rpc),
                )
                .serve_with_incoming_shutdown(
                    TcpListenerStream::new(listener),
                    shutdown.cancelled(),
                )
                .await
                .unwrap();
        });
        let channel = Channel::from_shared(format!("http://{address}"))
            .unwrap()
            .connect()
            .await
            .unwrap();
        let config = crate::sms::config::SmsConfig {
            project_fs: fixture.config.clone(),
            ..Default::default()
        };
        let state = GatewayState {
            config: Arc::new(config),
            project_client: project_service_client::ProjectServiceClient::new(channel.clone()),
            project_fs_client:
                project_file_system_service_client::ProjectFileSystemServiceClient::new(
                    channel.clone(),
                ),
            node_client: node_service_client::NodeServiceClient::new(channel.clone()),
            task_client: task_service_client::TaskServiceClient::new(channel.clone()),
            task_assignment_client:
                task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(
                    channel.clone(),
                ),
            placement_client: placement_service_client::PlacementServiceClient::new(
                channel.clone(),
            ),
            instance_registry_client:
                instance_registry_service_client::InstanceRegistryServiceClient::new(
                    channel.clone(),
                ),
            execution_registry_client:
                execution_registry_service_client::ExecutionRegistryServiceClient::new(
                    channel.clone(),
                ),
            execution_index_client:
                execution_index_service_client::ExecutionIndexServiceClient::new(channel.clone()),
            execution_artifact_client:
                execution_artifact_service_client::ExecutionArtifactServiceClient::new(
                    channel.clone(),
                ),
            global_settings_client:
                global_settings_service_client::GlobalSettingsServiceClient::new(channel.clone()),
            mcp_registry_client: mcp_registry_service_client::McpRegistryServiceClient::new(
                channel.clone(),
            ),
            backend_registry_client:
                backend_registry_service_client::BackendRegistryServiceClient::new(channel.clone()),
            ai_backend_control_plane_client:
                ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::new(
                    channel.clone(),
                ),
            admin_credential_client:
                admin_credential_service_client::AdminCredentialServiceClient::new(channel),
            session_trigger_store: Default::default(),
            execution_stream_registry: ExecutionStreamRegistry::new(),
            cancel_token: cancel.clone(),
            max_upload_bytes: 1024,
            blob_store: crate::sms::blob_store::local_fs_blob_store(
                fixture.disk.path().join("objects").display().to_string(),
                std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                    std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
                )),
            )
            .await
            .expect("initialize test Objects store"),
            object_consumer_repository: Arc::new(
                crate::sms::object_consumers::ObjectConsumerRepository::new(Arc::new(
                    crate::storage::kv::MemoryKvStore::new(),
                )),
            ),
        };
        Self {
            fixture,
            router: create_admin_router(state),
            cancel,
        }
    }

    pub fn base(&self) -> String {
        format!("/admin/api/projects/{}/fs", self.fixture.admin.project)
    }

    pub async fn raw(
        &self,
        method: &str,
        path: &str,
        bytes: Vec<u8>,
        status: StatusCode,
    ) -> Vec<u8> {
        let response = self
            .router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("content-type", "application/json")
                    .body(Body::from(bytes))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{method} {path}");
        to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec()
    }

    pub async fn json(&self, method: &str, suffix: &str, body: Value, status: StatusCode) -> Value {
        let bytes = self
            .raw(
                method,
                &format!("{}{suffix}", self.base()),
                serde_json::to_vec(&body).unwrap(),
                status,
            )
            .await;
        serde_json::from_slice(&bytes).unwrap()
    }

    pub async fn open(&self, path: &str, mode: &str) -> String {
        self.json(
            "POST",
            "/handles",
            serde_json::json!({"path": path, "mode": mode}),
            StatusCode::OK,
        )
        .await["handle_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Use public controls and direct HTTP PUT, never the removed SMS byte route.
    /// 使用公开控制与直接 HTTP PUT，不经过已删除的 SMS 字节路由。
    pub async fn begin(&self, path: &str, mode: &str, revision: Option<u64>) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        self.json(
            "POST",
            "/writes",
            serde_json::json!({
                "write_id": id, "path": path, "mode": mode,
                "expected_content_revision": revision,
            }),
            StatusCode::OK,
        )
        .await;
        id
    }

    pub async fn upload(&self, id: &str, bytes: &[u8]) {
        use sha2::{Digest, Sha256};
        let prepared = self
            .json(
                "POST",
                &format!("/writes/{id}/prepare"),
                serde_json::json!({
                    "size": bytes.len(), "sha256": Sha256::digest(bytes).to_vec(),
                    "content_type": "application/octet-stream",
                }),
                StatusCode::OK,
            )
            .await;
        let ticket = &prepared["ticket"];
        let mut request = reqwest::Client::new()
            .put(ticket["url"].as_str().unwrap())
            .body(bytes.to_vec());
        for (name, value) in ticket["headers"].as_object().unwrap() {
            request = request.header(name, value.as_str().unwrap());
        }
        let status = request.send().await.unwrap().status();
        assert!(status.is_success() || status == reqwest::StatusCode::PRECONDITION_FAILED);
    }

    pub async fn commit(&self, id: &str) -> Value {
        self.json(
            "POST",
            &format!("/writes/{id}/commit"),
            Value::Null,
            StatusCode::OK,
        )
        .await
    }
}

impl Drop for HttpTestHarness {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
