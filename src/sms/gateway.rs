//! HTTP gateway for SPEAR Metadata Server gRPC service
//! SPEAR元数据服务器gRPC服务的HTTP网关

pub(super) mod admission;
pub(super) mod session;
pub(super) mod trigger;

use axum::Router;
use tokio_util::sync::CancellationToken;
use tower_http::cors::CorsLayer;

use super::routes::create_routes;
use crate::proto::sms::{
    admin_credential_service_client::AdminCredentialServiceClient,
    ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient,
    backend_registry_service_client::BackendRegistryServiceClient,
    execution_index_service_client::ExecutionIndexServiceClient,
    execution_registry_service_client::ExecutionRegistryServiceClient,
    instance_registry_service_client::InstanceRegistryServiceClient,
    mcp_registry_service_client::McpRegistryServiceClient, node_service_client::NodeServiceClient,
    placement_service_client::PlacementServiceClient,
    task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient,
    task_service_client::TaskServiceClient,
};
use crate::sms::object_consumers::ObjectConsumerRepository;

use dashmap::DashMap;
use futures::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio::sync::OnceCell;

/// Tracks exclusive live bindings by execution ID across gateway listeners.
/// 在网关监听器之间按 execution ID 登记活跃的独占绑定。
#[derive(Clone, Debug, Default)]
pub struct ExecutionStreamRegistry {
    hubs: Arc<DashMap<String, Arc<ExecutionStreamHub>>>,
}

#[derive(Debug)]
struct ExecutionStreamHub {
    execution_id: String,
    router: crate::sms::stream_mux::ExecutionStreamRouter,
    clients: DashMap<String, tokio::sync::mpsc::UnboundedSender<axum::extract::ws::Message>>,
    started: OnceCell<tokio::sync::mpsc::UnboundedSender<tokio_tungstenite::tungstenite::Message>>,
    healthy: std::sync::atomic::AtomicBool,
    cancel: CancellationToken,
}

impl ExecutionStreamRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a stable identity for the shared hub map in tests.
    /// 在测试中返回共享 hub map 的稳定标识。
    #[cfg(test)]
    pub(crate) fn shared_identity(&self) -> usize {
        Arc::as_ptr(&self.hubs) as usize
    }
}

impl ExecutionStreamHub {
    async fn ensure_started(self: &Arc<Self>, state: &GatewayState) -> Result<(), String> {
        if !self.healthy.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("upstream not healthy".to_string());
        }
        let hub = Arc::clone(self);
        self.started
            .get_or_try_init(|| {
                let hub = Arc::clone(&hub);
                async move {
                    let target_ws = crate::sms::handlers::stream::resolve_spearlet_ws_url(state, &hub.execution_id).await?;
                let (upstream, _) = tokio_tungstenite::connect_async(&target_ws)
                    .await
                    .map_err(|e| {
                        let mut hint = String::new();
                        if let Ok(u) = url::Url::parse(&target_ws) {
                            if let Some(host) = u.host_str() {
                                if host == "0.0.0.0" || host == "::" {
                                    hint = " (hint: upstream host is 0.0.0.0/::; spearlet advertised an unspecified IP; set SPEARLET_ADVERTISE_IP or POD_IP)"
                                        .to_string();
                                }
                            }
                        }
                        match e {
                            tokio_tungstenite::tungstenite::Error::Http(resp) => {
                                let status = resp.status();
                                let server = resp
                                    .headers()
                                    .get("server")
                                    .and_then(|v| v.to_str().ok())
                                    .unwrap_or("");
                                if server.is_empty() {
                                    format!(
                                        "connect upstream failed (url={target_ws}): HTTP {status}{hint}"
                                    )
                                } else {
                                    format!(
                                        "connect upstream failed (url={target_ws}): HTTP {status} (server={server}){hint}"
                                    )
                                }
                            }
                            other => format!("connect upstream failed (url={target_ws}): {other}{hint}"),
                        }
                    })?;
                let (mut up_tx, mut up_rx) = upstream.split();
                let (write_tx, mut write_rx) =
                    tokio::sync::mpsc::unbounded_channel::<tokio_tungstenite::tungstenite::Message>();
                let cancel = hub.cancel.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            _ = cancel.cancelled() => break,
                            msg = write_rx.recv() => {
                                let Some(msg) = msg else { break; };
                                if up_tx.send(msg).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                });

                let hub2 = Arc::clone(&hub);
                tokio::spawn(async move {
                    let exit_reason = loop {
                        tokio::select! {
                            _ = hub2.cancel.cancelled() => {
                                break "hub_cancelled".to_string()
                            },
                            msg = up_rx.next() => {
                                let Some(msg) = msg else {
                                    break "upstream_ws_eof".to_string();
                                };
                                let Ok(msg) = msg else {
                                    break "upstream_ws_error".to_string();
                                };
                                match msg {
                                    tokio_tungstenite::tungstenite::Message::Binary(b) => {
                                        if let Ok(Some((client_id, frame))) = hub2.router.route_upstream_to_client(&b).await {
                                            if let Some(tx) = hub2.clients.get(&client_id).map(|e| e.value().clone()) {
                                                let _ = tx.send(axum::extract::ws::Message::Binary(prost::bytes::Bytes::from(frame)));
                                            }
                                        }
                                    }
                                    tokio_tungstenite::tungstenite::Message::Close(_) => {
                                        break "upstream_close_frame".to_string()
                                    },
                                    _ => {}
                                }
                            }
                        }
                    };
                    tracing::warn!(
                        execution_id = %hub2.execution_id,
                        exit_reason = %exit_reason,
                        client_count = hub2.clients.len(),
                        "execution_stream_hub upstream loop stopping"
                    );
                    hub2.healthy.store(false, std::sync::atomic::Ordering::Relaxed);
                    for entry in hub2.clients.iter() {
                        let _ = entry
                            .value()
                            .send(axum::extract::ws::Message::Close(None));
                    }
                    hub2.cancel.cancel();
                });

                Ok::<_, String>(write_tx)
            }
            })
            .await?;
        Ok(())
    }

    async fn forward_client_binary(&self, client_id: &str, frame: &[u8]) -> Result<(), String> {
        let Some(write_tx) = self.started.get() else {
            return Err("upstream not ready".to_string());
        };
        let rewritten = self
            .router
            .route_client_to_upstream(client_id, frame)
            .await?;
        write_tx
            .send(tokio_tungstenite::tungstenite::Message::Binary(rewritten))
            .map_err(|_| "upstream send failed".to_string())?;
        Ok(())
    }
}

/// HTTP gateway state / HTTP网关状态
#[derive(Clone)]
pub struct GatewayState {
    pub config: Arc<crate::sms::config::SmsConfig>,
    pub node_client: NodeServiceClient<tonic::transport::Channel>,
    pub task_client: TaskServiceClient<tonic::transport::Channel>,
    /// Trusted Project management client / 可信 Project 管理客户端
    pub project_client:
        crate::proto::sms::project_service_client::ProjectServiceClient<tonic::transport::Channel>,
    /// Independent filesystem transport / 独立文件系统传输。
    pub project_fs_client:
        crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient<
            tonic::transport::Channel,
        >,
    pub task_assignment_client: TaskPlacementAssignmentServiceClient<tonic::transport::Channel>,
    pub placement_client: PlacementServiceClient<tonic::transport::Channel>,
    pub instance_registry_client: InstanceRegistryServiceClient<tonic::transport::Channel>,
    pub execution_registry_client: ExecutionRegistryServiceClient<tonic::transport::Channel>,
    pub execution_index_client: ExecutionIndexServiceClient<tonic::transport::Channel>,
    pub execution_artifact_client:
        crate::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient<
            tonic::transport::Channel,
        >,
    pub global_settings_client:
        crate::proto::sms::global_settings_service_client::GlobalSettingsServiceClient<
            tonic::transport::Channel,
        >,
    pub mcp_registry_client: McpRegistryServiceClient<tonic::transport::Channel>,
    pub backend_registry_client: BackendRegistryServiceClient<tonic::transport::Channel>,
    pub ai_backend_control_plane_client:
        AiBackendControlPlaneServiceClient<tonic::transport::Channel>,
    pub admin_credential_client: AdminCredentialServiceClient<tonic::transport::Channel>,
    pub session_trigger_store: crate::sms::session_trigger_store::SessionTriggerStore,
    pub execution_stream_registry: ExecutionStreamRegistry,
    pub cancel_token: CancellationToken,
    pub max_upload_bytes: usize,
    /// Shared blob store used by object APIs / 对象 API 使用的共享 BlobStore
    pub blob_store: crate::sms::blob_store::SharedBlobStore,
    /// Shared object-consumer repository used by object APIs / 对象 API 使用的共享对象消费者仓储
    pub object_consumer_repository: Arc<ObjectConsumerRepository>,
}

impl std::fmt::Debug for GatewayState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayState")
            .field("config", &self.config)
            .field("max_upload_bytes", &self.max_upload_bytes)
            .finish_non_exhaustive()
    }
}

/// Create HTTP gateway router / 创建HTTP网关路由器
pub fn create_gateway_router(state: GatewayState) -> Router {
    // Use the centralized route creation function / 使用集中的路由创建函数
    create_routes(state).layer(CorsLayer::permissive()) // Add CORS support / 添加CORS支持
}
