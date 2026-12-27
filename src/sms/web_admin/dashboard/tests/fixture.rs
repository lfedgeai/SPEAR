//! Isolated real SMS transport; no writes to a deployed service.
//! 隔离的真实 SMS 传输，不写入部署中的服务。
use crate::proto::sms::*;
use crate::sms::{gateway::GatewayState, service::SmsServiceImpl};
use tonic::transport::{Channel, Server};

pub(super) async fn start(service: SmsServiceImpl) -> (GatewayState, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let channel = Channel::from_shared(format!("http://{}", listener.local_addr().unwrap()))
        .unwrap()
        .connect_lazy();
    let state = GatewayState {
        config: service.config.clone(),
        node_client: node_service_client::NodeServiceClient::new(channel.clone()),
        task_client: task_service_client::TaskServiceClient::new(channel.clone()),
        project_client: project_service_client::ProjectServiceClient::new(channel.clone()),
        project_fs_client: project_file_system_service_client::ProjectFileSystemServiceClient::new(
            channel.clone(),
        ),
        task_assignment_client:
            task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(
                channel.clone(),
            ),
        placement_client: placement_service_client::PlacementServiceClient::new(channel.clone()),
        instance_registry_client:
            instance_registry_service_client::InstanceRegistryServiceClient::new(channel.clone()),
        execution_registry_client:
            execution_registry_service_client::ExecutionRegistryServiceClient::new(channel.clone()),
        execution_index_client: execution_index_service_client::ExecutionIndexServiceClient::new(
            channel.clone(),
        ),
        execution_artifact_client:
            execution_artifact_service_client::ExecutionArtifactServiceClient::new(channel.clone()),
        global_settings_client: global_settings_service_client::GlobalSettingsServiceClient::new(
            channel.clone(),
        ),
        mcp_registry_client: mcp_registry_service_client::McpRegistryServiceClient::new(
            channel.clone(),
        ),
        backend_registry_client: backend_registry_service_client::BackendRegistryServiceClient::new(
            channel.clone(),
        ),
        ai_backend_control_plane_client:
            ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::new(
                channel.clone(),
            ),
        admin_credential_client: admin_credential_service_client::AdminCredentialServiceClient::new(
            channel,
        ),
        session_trigger_store: Default::default(),
        execution_stream_registry: crate::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: tokio_util::sync::CancellationToken::new(),
        max_upload_bytes: 1024,
        blob_store: service.blob_store.clone(),
        object_consumer_repository: service.object_consumer_repository(),
    };
    let handle = tokio::spawn(async move {
        Server::builder()
            .add_service(node_service_server::NodeServiceServer::new(service.clone()))
            .add_service(task_service_server::TaskServiceServer::new(service.clone()))
            .add_service(project_service_server::ProjectServiceServer::new(
                service.clone(),
            ))
            .add_service(execution_index_service_server::ExecutionIndexServiceServer::new(service))
            // MCP is deliberately absent to exercise partial failure.
            // 故意不注册 MCP，以验证部分失败。
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    (state, handle)
}
