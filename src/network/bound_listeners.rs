//! Reserve all process endpoints before serving requests or starting workers.
//! 在处理请求或启动后台任务前取得进程所需的全部监听端口。
use std::{io, net::SocketAddr};
use tokio::net::TcpListener;

pub struct BoundListeners {
    pub grpc: TcpListener,
    pub http: TcpListener,
    pub admin: Option<TcpListener>,
}

impl BoundListeners {
    pub async fn bind(
        grpc: SocketAddr,
        http: SocketAddr,
        admin: Option<SocketAddr>,
    ) -> io::Result<Self> {
        // Dropping the local sockets on any subsequent bind failure releases their ports.
        // 后续绑定失败时，局部套接字随返回自动释放端口。
        let grpc = bind("gRPC", grpc).await?;
        let http = bind("HTTP", http).await?;
        let admin = match admin {
            Some(addr) => Some(bind("Web Admin", addr).await?),
            None => None,
        };
        Ok(Self { grpc, http, admin })
    }
}

async fn bind(name: &str, addr: SocketAddr) -> io::Result<TcpListener> {
    TcpListener::bind(addr)
        .await
        .map_err(|error| io::Error::new(error.kind(), format!("bind {name} {addr}: {error}")))
}

/// Match tonic's default TCP_NODELAY and keepalive settings on a prebound socket.
/// 对预绑定套接字沿用 tonic 默认的 TCP_NODELAY 与 keepalive 设置。
pub fn grpc_incoming(listener: TcpListener) -> io::Result<tonic::transport::server::TcpIncoming> {
    tonic::transport::server::TcpIncoming::from_listener(listener, true, None)
        .map_err(io::Error::other)
}
