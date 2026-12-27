use std::sync::Arc;

use spear_next::proto::sms::{
    node_service_client::NodeServiceClient, node_service_server::NodeServiceServer,
    placement_service_server::PlacementServiceServer, task_service_server::TaskServiceServer,
    GetNodeWithResourceRequest,
};
use spear_next::sms::service::SmsServiceImpl;
use spear_next::spearlet::config::SpearletConfig;
use spear_next::spearlet::registration::RegistrationService;
use spear_next::spearlet::sms_connector::sms_channel_lazy;
use tokio::net::TcpListener;
use tonic::transport::Server;

async fn start_sms_grpc() -> (tokio::task::JoinHandle<()>, std::net::SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut config = spear_next::sms::config::SmsConfig::default();
    // Integration tests only provision the in-process memory KV backend, so the SMS fixture must
    // opt into it explicitly instead of inheriting the production default persistent backend.
    // 集成测试只提供进程内 memory KV backend，因此这里必须显式选择它，不能继承生产默认的
    // 持久化 backend。
    config.database.db_type = "memory".to_string();
    let service = SmsServiceImpl::new(
        Arc::new(tokio::sync::RwLock::new(
            spear_next::sms::services::NodeService::new(),
        )),
        Arc::new(spear_next::sms::services::ResourceService::new()),
        Arc::new(config),
    )
    .await
    .unwrap();
    let handle = tokio::spawn(async move {
        Server::builder()
            .add_service(NodeServiceServer::new(service.clone()))
            .add_service(TaskServiceServer::new(service.clone()))
            .add_service(PlacementServiceServer::new(service))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    (handle, addr)
}

#[tokio::test(start_paused = true)]
async fn test_spearlet_reports_node_resource_on_heartbeat() {
    let (sms_handle, addr) = start_sms_grpc().await;
    let node_name = uuid::Uuid::new_v4().to_string();

    let cfg = Arc::new(SpearletConfig {
        sms_grpc_addr: addr.to_string(),
        auto_register: true,
        heartbeat_interval: 1,
        reconnect_total_timeout_ms: 300_000,
        node_name: node_name.clone(),
        ..Default::default()
    });
    let reg = Arc::new(RegistrationService::new(
        cfg.clone(),
        sms_channel_lazy(&cfg).ok(),
    ));
    reg.connect_to_sms().await.unwrap();
    let mut group = spear_next::spearlet::controller::ControllerGroup::new();
    group.register(reg.clone());
    let owner = group.start();

    let mut client = NodeServiceClient::connect(format!("http://{}", addr))
        .await
        .unwrap();
    let mut last = None;
    for _ in 0..30 {
        tokio::time::advance(std::time::Duration::from_secs(1)).await;
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        let resp = client
            .get_node_with_resource(GetNodeWithResourceRequest {
                uuid: node_name.clone(),
            })
            .await
            .unwrap()
            .into_inner();
        if resp.node.is_some() && resp.resource.is_some() {
            last = Some(resp);
            break;
        }
        last = Some(resp);
    }
    let last = last.unwrap();
    assert!(last.node.is_some());
    assert!(last.resource.is_some());

    owner.shutdown().await.unwrap();
    reg.disconnect().await;
    // No retained heartbeat may re-register the node after owner shutdown.
    // 所有者停机后不应有残留心跳再次注册节点。
    tokio::time::advance(std::time::Duration::from_secs(10)).await;
    assert!(matches!(
        reg.get_state().await,
        spear_next::spearlet::registration::RegistrationState::NotRegistered
    ));
    sms_handle.abort();
}
