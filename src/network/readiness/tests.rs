//! Probe failure boundaries / 就绪探针失败边界。
use super::*;
use tokio_stream::wrappers::TcpListenerStream;

async fn endpoint() -> (TcpListener, Channel) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let channel = Channel::from_shared(format!("http://{}", listener.local_addr().unwrap()))
        .unwrap()
        .connect_lazy();
    (listener, channel)
}

#[tokio::test]
async fn readiness_observes_non_serving_and_recovery() {
    let (listener, channel) = endpoint().await;
    let (mut reporter, service) = tonic_health::server::health_reporter();
    let stop = CancellationToken::new();
    let server = tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(service)
            .serve_with_incoming_shutdown(
                TcpListenerStream::new(listener),
                stop.clone().cancelled_owned(),
            ),
    );
    for (state, expected) in [
        (
            tonic_health::ServingStatus::NotServing,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        (tonic_health::ServingStatus::Serving, StatusCode::OK),
    ] {
        reporter.set_service_status("", state).await;
        assert_eq!(check(channel.clone(), stop.clone()).await, expected);
    }
    stop.cancel();
    server.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn readiness_drain_interrupts_pending_rpc() {
    let (_listener, channel) = endpoint().await;
    let draining = CancellationToken::new();
    let mut probe = Box::pin(check(channel, draining.clone()));
    // No server accepts the connection; withdraw the probe before its deadline.
    // 无服务端接收连接；在期限到达前撤销探针。
    assert!(futures::poll!(&mut probe).is_pending());
    let before = tokio::time::Instant::now();
    draining.cancel();
    assert_eq!(probe.await, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(before.elapsed(), Duration::ZERO);
}
