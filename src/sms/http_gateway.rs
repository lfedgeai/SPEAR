//! HTTP gateway implementation for SMS (SPEAR Metadata Server)
//! SMS（SPEAR元数据服务器）的HTTP网关实现

use anyhow::Result;
use std::net::SocketAddr;
use std::sync::Arc;

use tracing::info;

use super::gateway::{create_gateway_router, GatewayState};
use crate::proto::sms::{
    admin_credential_service_client::AdminCredentialServiceClient,
    backend_registry_service_client::BackendRegistryServiceClient,
    execution_index_service_client::ExecutionIndexServiceClient,
    execution_registry_service_client::ExecutionRegistryServiceClient,
    instance_registry_service_client::InstanceRegistryServiceClient,
    mcp_registry_service_client::McpRegistryServiceClient, node_service_client::NodeServiceClient,
    placement_service_client::PlacementServiceClient, task_service_client::TaskServiceClient,
};
use crate::sms::blob_store::SharedBlobStore;
use crate::sms::gateway::ExecutionStreamRegistry;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::sms::session_trigger_store::SessionTriggerStore;
use tokio_util::sync::CancellationToken;

/// SMS HTTP gateway / SMS HTTP网关
pub struct HttpGateway {
    config: Arc<crate::sms::config::SmsConfig>,
    session_trigger_store: SessionTriggerStore,
    execution_stream_registry: ExecutionStreamRegistry,
    /// Reuse the runtime-owned object store across transports.
    /// 各传输入口复用运行时持有的对象存储。
    blob_store: SharedBlobStore,
    /// Shared authoritative object-consumer repository injected from the SMS runtime /
    /// 从 SMS runtime 注入的共享权威对象消费者仓储
    object_consumer_repository: Arc<ObjectConsumerRepository>,
}

impl HttpGateway {
    /// Create a new HTTP gateway / 创建新的HTTP网关
    pub fn new(
        config: Arc<crate::sms::config::SmsConfig>,
        session_trigger_store: SessionTriggerStore,
        execution_stream_registry: ExecutionStreamRegistry,
        object_consumer_repository: Arc<ObjectConsumerRepository>,
        blob_store: SharedBlobStore,
    ) -> Self {
        Self {
            config,
            session_trigger_store,
            execution_stream_registry,
            object_consumer_repository,
            blob_store,
        }
    }

    /// Get the HTTP address / 获取HTTP地址
    pub fn addr(&self) -> SocketAddr {
        self.config.http.addr
    }

    /// Get the gRPC address / 获取gRPC地址
    pub fn grpc_addr(&self) -> SocketAddr {
        self.config.grpc.addr
    }

    /// Check if Swagger is enabled / 检查是否启用Swagger
    pub fn enable_swagger(&self) -> bool {
        self.config.enable_swagger
    }

    /// Start the HTTP gateway / 启动HTTP网关
    pub async fn start(self) -> Result<()> {
        let listener = tokio::net::TcpListener::bind(self.config.http.addr).await?;
        let grpc = self.config.grpc.addr;
        self.serve(listener, grpc, std::future::pending()).await
    }

    /// Start HTTP gateway with shutdown signal / 使用关闭信号启动HTTP网关
    pub async fn serve<F>(
        self,
        listener: tokio::net::TcpListener,
        grpc: SocketAddr,
        shutdown: F,
    ) -> Result<()>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let channel =
            tonic::transport::Channel::from_shared(format!("http://{grpc}"))?.connect_lazy();
        let app = self.router(channel.clone());
        crate::network::readiness::serve_gateway(listener, app, channel, shutdown).await?;
        Ok(())
    }

    fn router(self, channel: tonic::transport::Channel) -> axum::Router {
        let state = self.build_gateway_state(channel);
        let app = create_gateway_router(state);

        info!("SMS HTTP gateway listening on {}", self.config.http.addr);
        info!("SPEAR Console enabled: {}", self.config.enable_console);
        info!("Swagger UI enabled: {}", self.config.enable_swagger);

        app
    }

    fn build_gateway_state(&self, channel: tonic::transport::Channel) -> GatewayState {
        let node_client = NodeServiceClient::new(channel.clone());
        let task_client = TaskServiceClient::new(channel.clone());
        let task_assignment_client = crate::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(channel.clone());
        let placement_client = PlacementServiceClient::new(channel.clone());
        let instance_registry_client = InstanceRegistryServiceClient::new(channel.clone());
        let execution_registry_client = ExecutionRegistryServiceClient::new(channel.clone());
        let execution_index_client = ExecutionIndexServiceClient::new(channel.clone());
        let execution_artifact_client =
            crate::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(
                channel.clone(),
            );
        let global_settings_client =
            crate::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(
                channel.clone(),
            );
        let mcp_registry_client = McpRegistryServiceClient::new(channel.clone());
        let backend_registry_client = BackendRegistryServiceClient::new(channel.clone());
        let ai_backend_control_plane_client =
            crate::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::new(channel.clone());
        let admin_credential_client = AdminCredentialServiceClient::new(channel.clone());
        GatewayState {
            config: self.config.clone(),
            node_client,
            project_client: crate::proto::sms::project_service_client::ProjectServiceClient::new(
                channel.clone(),
            ),
            project_fs_client: crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(
                channel.clone(),
            ),
            task_client,
            task_assignment_client,
            placement_client,
            instance_registry_client,
            execution_registry_client,
            execution_index_client,
            execution_artifact_client,
            global_settings_client,
            mcp_registry_client,
            backend_registry_client,
            ai_backend_control_plane_client,
            admin_credential_client,
            session_trigger_store: self.session_trigger_store.clone(),
            execution_stream_registry: self.execution_stream_registry.clone(),
            cancel_token: CancellationToken::new(),
            max_upload_bytes: self.config.max_upload_bytes as usize,
            blob_store: self.blob_store.clone(),
            object_consumer_repository: self.object_consumer_repository.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
