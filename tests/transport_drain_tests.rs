//! Verify listener shutdown across the HTTP-to-gRPC boundary.
//! 跨越真实 HTTP 到 gRPC 的边界验证监听器停机。
use axum::{routing::get, Router};
use spear_next::network::{bound_listeners::BoundListeners, listeners::ProcessListeners};
use spear_next::proto::sms::{node_service_client::NodeServiceClient, GetNodeRequest, Node};
use spear_next::sms::{
    config::SmsConfig,
    service::SmsServiceImpl,
    services::{NodeService, ResourceService},
};
use std::{io, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::{Notify, RwLock},
    time::Instant,
};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn admitted_http_can_open_new_rpc_during_gateway_drain() {
    let ephemeral = "127.0.0.1:0".parse().unwrap();
    let BoundListeners { grpc, http, admin } = BoundListeners::bind(ephemeral, ephemeral, None)
        .await
        .unwrap();
    assert!(admin.is_none());
    let grpc_url = format!("http://{}", grpc.local_addr().unwrap());
    let nodes = Arc::new(RwLock::new(NodeService::new()));
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".into();
    let service = SmsServiceImpl::new(
        nodes.clone(),
        Arc::new(ResourceService::new_with_memory()),
        Arc::new(config),
    )
    .await
    .unwrap();
    nodes
        .write()
        .await
        .register_node(Node {
            uuid: "drain-node".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    let server = spear_next::sms::grpc_server::GrpcServer::new(grpc.local_addr().unwrap(), service);
    let mut listeners = ProcessListeners::with_grpc(|stop| server.serve(grpc, stop));
    let http_url = format!("http://{}", http.local_addr().unwrap());
    let admitted = Arc::new(Notify::new());
    let entered = admitted.clone();
    let draining = CancellationToken::new();
    let release = draining.clone();
    let app = Router::new().route(
        "/",
        get(move || async move {
            entered.notify_one();
            // Do not even create the internal connection until HTTP receives its stop signal.
            // HTTP 收到停机信号后才建立内部连接。
            release.cancelled().await;
            NodeServiceClient::connect(grpc_url)
                .await
                .unwrap()
                .get_node(GetNodeRequest {
                    uuid: "drain-node".into(),
                })
                .await
                .unwrap()
                .into_inner()
                .node
                .unwrap()
                .uuid
        }),
    );
    listeners.add_http("gateway", move |stop| async move {
        axum::serve(http, app)
            .with_graceful_shutdown(async move {
                stop.await;
                draining.cancel();
            })
            .await
    });
    let response = tokio::spawn(reqwest::get(http_url));
    tokio::time::timeout(Duration::from_secs(5), admitted.notified())
        .await
        .unwrap();
    listeners
        .shutdown(Instant::now() + Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(
        response
            .await
            .unwrap()
            .unwrap()
            .error_for_status()
            .unwrap()
            .text()
            .await
            .unwrap(),
        "drain-node"
    );
}

#[tokio::test(start_paused = true)]
async fn gateway_and_admin_share_one_deadline_with_grpc() {
    let begin = Instant::now();
    let mut listeners = ProcessListeners::with_grpc(|stop| async move {
        stop.await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        Ok::<_, io::Error>(())
    });
    for (name, seconds) in [("HTTP", 1), ("Admin", 4)] {
        listeners.add_http(name, move |stop| async move {
            stop.await;
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            Ok::<_, io::Error>(())
        });
    }
    let error = listeners
        .shutdown(begin + Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(begin.elapsed(), Duration::from_secs(5));
}

#[tokio::test]
async fn listener_failure_triggers_drain_of_remaining_peer() {
    let stopped = CancellationToken::new();
    let done = stopped.clone();
    let mut listeners = ProcessListeners::with_grpc(|stop| async move {
        stop.await;
        done.cancel();
        Ok::<_, io::Error>(())
    });
    let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = occupied.local_addr().unwrap();
    let bind_error = TcpListener::bind(addr).await.unwrap_err();
    listeners.add_http("HTTP", move |_| async move {
        TcpListener::bind(addr).await.map(drop)
    });
    let failure = listeners.unexpected_exit().await;
    assert!(!stopped.is_cancelled());
    assert_eq!(failure.to_string(), format!("HTTP: {bind_error}"));
    listeners
        .shutdown(Instant::now() + Duration::from_secs(5))
        .await
        .unwrap();
    assert!(stopped.is_cancelled());
}

#[tokio::test]
async fn http_bind_failure_releases_grpc() {
    let reserved = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = reserved.local_addr().unwrap();
    drop(reserved);
    // Request the same port twice so the second bind must fail.
    // 两个入口使用同一端口，第二次绑定必须失败。
    let result = BoundListeners::bind(addr, addr, None).await;
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::AddrInUse);
    let rebound = TcpListener::bind(addr).await.unwrap();
    assert_eq!(rebound.local_addr().unwrap(), addr);
}

#[tokio::test]
async fn admin_bind_failure_releases_both_required_ports() {
    let ephemeral = "127.0.0.1:0".parse().unwrap();
    let initial = BoundListeners::bind(ephemeral, ephemeral, Some(ephemeral))
        .await
        .unwrap();
    let grpc = initial.grpc.local_addr().unwrap();
    let http = initial.http.local_addr().unwrap();
    let admin = initial.admin.unwrap();
    let occupied = admin.local_addr().unwrap();
    drop((initial.grpc, initial.http));
    let error = BoundListeners::bind(grpc, http, Some(occupied))
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    // An immediate retry with Admin disabled reuses both ports while Admin is still occupied.
    // 保持管理端口被占用，禁用 Admin 后立即重试应能重新取得其余两个端口。
    let retry = BoundListeners::bind(grpc, http, None).await.unwrap();
    assert_eq!(retry.grpc.local_addr().unwrap(), grpc);
    assert_eq!(retry.http.local_addr().unwrap(), http);
    assert!(retry.admin.is_none());
}
