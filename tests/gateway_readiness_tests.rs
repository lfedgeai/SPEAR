//! Readiness across real gateway and gRPC listeners / 通过真实网关与 gRPC 监听器验证就绪状态。
use spear_next::{sms, spearlet};
use std::{future::Future, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::RwLock};
use tokio_util::sync::CancellationToken;
use tonic::transport::Channel;

async fn socket() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").await.unwrap()
}

async fn verify<F, E>(http: SocketAddr, serve_grpc: F, stop: CancellationToken)
where
    F: Future<Output = Result<(), E>> + Send + 'static,
    E: std::fmt::Debug + Send + 'static,
{
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap();
    let status = |path| client.get(format!("http://{http}/{path}")).send();
    assert_eq!(status("health").await.unwrap().status(), 200);
    // TCP is bound, but no gRPC handler is being polled yet.
    // TCP 已经绑定，此时尚未运行 gRPC 处理器。
    assert_eq!(status("readyz").await.unwrap().status(), 503);
    let server = tokio::spawn(serve_grpc);
    assert_eq!(status("readyz").await.unwrap().status(), 200);
    stop.cancel();
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn sms_readiness_requires_a_serving_local_rpc() {
    use sms::{
        config::SmsConfig,
        grpc_server::GrpcServer,
        http_gateway::HttpGateway,
        service::SmsServiceImpl,
        services::{NodeService, ResourceService},
    };
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = SmsConfig::default();
    cfg.database.db_type = "memory".into();
    cfg.object_storage.local_fs.root_dir = dir.path().join("objects").display().to_string();
    cfg.project_fs.storage = sms::project_fs::config::ContentStorage::Local {
        root: dir.path().join("project-fs").display().to_string(),
    };
    let cfg = Arc::new(cfg);
    let service = SmsServiceImpl::new(
        Arc::new(RwLock::new(NodeService::new())),
        Arc::new(ResourceService::new()),
        cfg.clone(),
    )
    .await
    .unwrap();
    let gateway = HttpGateway::new(
        cfg,
        Default::default(),
        Default::default(),
        service.object_consumer_repository(),
        service.blob_store(),
    );
    let grpc = socket().await;
    let addr = grpc.local_addr().unwrap();
    let server = GrpcServer::new(addr, service);
    let http = socket().await;
    let http_addr = http.local_addr().unwrap();
    let stop = CancellationToken::new();
    let gateway = tokio::spawn(gateway.serve(http, addr, stop.clone().cancelled_owned()));
    verify(
        http_addr,
        server.serve(grpc, stop.clone().cancelled_owned()),
        stop,
    )
    .await;
    gateway.await.unwrap().unwrap();
}

#[tokio::test]
async fn spearlet_readiness_requires_a_serving_local_rpc() {
    use spearlet::{
        config::SpearletConfig, grpc_server::GrpcServer, http_gateway::HttpGateway,
        shared_services::SpearletSharedServices,
    };
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = SpearletConfig::default();
    cfg.storage.backend = "memory".into();
    cfg.storage.data_dir = dir.path().display().to_string();
    let cfg = Arc::new(cfg);
    let services = SpearletSharedServices::new(cfg.clone(), None)
        .await
        .unwrap();
    let workers = spearlet::execution::manager::ExecutionWorkers::start(
        services.function_service().get_execution_manager(),
    )
    .unwrap();
    let grpc = socket().await;
    let channel = Channel::from_shared(format!("http://{}", grpc.local_addr().unwrap()))
        .unwrap()
        .connect_lazy();
    let gateway = HttpGateway::new(
        cfg,
        Arc::new(services.health_service()),
        services.function_service(),
        channel,
    );
    let server = GrpcServer::from_shared(services);
    let http = socket().await;
    let http_addr = http.local_addr().unwrap();
    let stop = CancellationToken::new();
    let gateway = tokio::spawn(gateway.serve(http, stop.clone().cancelled_owned()));
    verify(
        http_addr,
        server.serve(grpc, stop.clone().cancelled_owned()),
        stop,
    )
    .await;
    gateway.await.unwrap().unwrap();
    workers.shutdown().await.unwrap();
}
