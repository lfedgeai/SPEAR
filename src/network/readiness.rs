//! HTTP gateway readiness checks the local gRPC server, not optional remote backends.
//! HTTP 网关就绪检查只探测本机 gRPC 服务，不依赖可选远端后端。
use axum::{http::StatusCode, routing::get, Router};
use std::{future::Future, io, time::Duration};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tonic::transport::Channel;
use tonic_health::pb::{
    health_check_response::ServingStatus, health_client::HealthClient, HealthCheckRequest,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

async fn check(channel: Channel, draining: CancellationToken) -> StatusCode {
    let mut client = HealthClient::new(channel);
    // Bound connection setup and the reply together; an open port alone is not ready.
    // 建连与响应共用期限；仅端口可连接不表示就绪。
    let rpc = client.check(HealthCheckRequest::default());
    tokio::select! {
        biased;
        _ = draining.cancelled() => StatusCode::SERVICE_UNAVAILABLE,
        result = tokio::time::timeout(PROBE_TIMEOUT, rpc) => match result {
            Ok(Ok(response)) if response.get_ref().status == ServingStatus::Serving as i32 => StatusCode::OK,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

pub(crate) async fn serve_gateway(
    listener: TcpListener,
    app: Router,
    channel: Channel,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    let draining = CancellationToken::new();
    let probe = draining.clone();
    let app = app.route(
        "/readyz",
        get(move || check(channel.clone(), probe.clone())),
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.await;
            draining.cancel();
        })
        .await
}

#[cfg(test)]
mod tests;
