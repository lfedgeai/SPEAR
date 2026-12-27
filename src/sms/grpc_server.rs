//! gRPC server implementation for SMS (SPEAR Metadata Server)
//! SMS（SPEAR元数据服务器）的gRPC服务器实现

use anyhow::Result;
use std::net::SocketAddr;
use tonic::transport::Server;
use tracing::{error, info};

use crate::proto::sms::{
    admin_credential_service_server::AdminCredentialServiceServer,
    ai_backend_control_plane_service_server::AiBackendControlPlaneServiceServer,
    backend_registry_service_server::BackendRegistryServiceServer,
    execution_artifact_service_server::ExecutionArtifactServiceServer,
    execution_index_service_server::ExecutionIndexServiceServer,
    execution_log_ingest_service_server::ExecutionLogIngestServiceServer,
    execution_registry_service_server::ExecutionRegistryServiceServer,
    global_settings_service_server::GlobalSettingsServiceServer,
    instance_registry_service_server::InstanceRegistryServiceServer,
    mailbox_service_server::MailboxServiceServer,
    mcp_registry_service_server::McpRegistryServiceServer, node_service_server::NodeServiceServer,
    placement_service_server::PlacementServiceServer,
    project_file_system_service_server::ProjectFileSystemServiceServer,
    task_placement_assignment_service_server::TaskPlacementAssignmentServiceServer,
    task_service_server::TaskServiceServer,
};
use crate::proto::spearlet::router_filter_service_server::RouterFilterServiceServer;

use crate::sms::service::SmsServiceImpl;
/// SMS gRPC server / SMS gRPC服务器
pub struct GrpcServer {
    addr: SocketAddr,
    sms_service: SmsServiceImpl,
}

impl GrpcServer {
    /// Create a new gRPC server / 创建新的gRPC服务器
    pub fn new(addr: SocketAddr, sms_service: SmsServiceImpl) -> Self {
        Self { addr, sms_service }
    }

    /// Start the gRPC server / 启动gRPC服务器
    pub async fn start(self) -> Result<()> {
        self.start_with_shutdown(std::future::pending()).await
    }

    /// Start the gRPC server with shutdown signal / 使用关闭信号启动gRPC服务器
    pub async fn start_with_shutdown<F>(self, shutdown: F) -> Result<()>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let listener = tokio::net::TcpListener::bind(self.addr).await?;
        self.serve(listener, shutdown).await
    }

    /// Serve the process-owned socket / 从进程提供的套接字接收请求。
    pub async fn serve<F>(self, listener: tokio::net::TcpListener, shutdown: F) -> Result<()>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let addr = listener.local_addr()?;
        let incoming = crate::network::bound_listeners::grpc_incoming(listener)?;
        let sms_service = self.sms_service;
        info!("Starting SMS gRPC server on {}", addr);
        // The overall health RPC becomes reachable only after SMS recovery.
        // 只有 SMS 恢复完成后，进程级健康 RPC 才可访问。
        let (_, health) = tonic_health::server::health_reporter();
        let server = Server::builder()
            .add_service(health)
            .add_service(NodeServiceServer::new(sms_service.clone()))
            .add_service(TaskServiceServer::new(sms_service.clone()))
            .add_service(ProjectFileSystemServiceServer::new(
                crate::sms::project_fs::ProjectFsRpc(sms_service.project_fs.clone()),
            ))
            .add_service(
                crate::proto::sms::project_service_server::ProjectServiceServer::new(
                    sms_service.clone(),
                ),
            )
            .add_service(InstanceRegistryServiceServer::new(sms_service.clone()))
            .add_service(ExecutionRegistryServiceServer::new(sms_service.clone()))
            .add_service(ExecutionIndexServiceServer::new(sms_service.clone()))
            .add_service(ExecutionArtifactServiceServer::new(sms_service.clone()))
            .add_service(ExecutionLogIngestServiceServer::new(sms_service.clone()))
            .add_service(GlobalSettingsServiceServer::new(sms_service.clone()))
            .add_service(MailboxServiceServer::new(sms_service.clone()))
            .add_service(TaskPlacementAssignmentServiceServer::new(
                sms_service.clone(),
            ))
            .add_service(McpRegistryServiceServer::new(sms_service.clone()))
            .add_service(BackendRegistryServiceServer::new(sms_service.clone()))
            .add_service(AiBackendControlPlaneServiceServer::new(sms_service.clone()))
            .add_service(AdminCredentialServiceServer::new(sms_service.clone()))
            .add_service(RouterFilterServiceServer::new(sms_service.clone()))
            .add_service(PlacementServiceServer::new(sms_service))
            .serve_with_incoming_shutdown(incoming, shutdown);

        info!("SMS gRPC server listening on {}", addr);

        if let Err(e) = server.await {
            error!("SMS gRPC server error: {}", e);
            return Err(e.into());
        }

        Ok(())
    }
}
