//! Shared prepare/connect/configure/acknowledge path for runtime and preflight.
//! 运行时与预检共用的准备、连接、配置和确认流程。

use super::{protocol, transport, RealtimeSession};
use futures::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    tungstenite::{protocol::WebSocketConfig, Message},
    MaybeTlsStream, WebSocketStream,
};

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct SessionSetupError {
    pub code: &'static str,
    pub message: String,
}

impl SessionSetupError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl RealtimeSession {
    /// Return only after session acceptance; dropping this future closes in-flight I/O.
    /// 仅在会话被接受后返回；丢弃此 future 会关闭进行中的 I/O。
    pub async fn connect(
        self,
        timeout: Duration,
        config: Option<WebSocketConfig>,
        mut on_event: impl FnMut(Vec<u8>),
    ) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, SessionSetupError> {
        tokio::time::timeout(timeout, async {
            let request = transport::prepare_request(
                &self.plan,
                self.ws_url_override,
                self.client_secret_override,
                &self.environment,
            )
            .await
            .map_err(|message| SessionSetupError::new("session_prepare_failed", message))?;
            let (mut socket, _) =
                tokio_tungstenite::connect_async_with_config(request, config, false)
                    .await
                    .map_err(|error| {
                        SessionSetupError::new("websocket_handshake_failed", error.to_string())
                    })?;
            for event in &self.plan.websocket.client_events {
                socket
                    .send(Message::Text(event.to_string()))
                    .await
                    .map_err(|error| SessionSetupError::new("session_failed", error.to_string()))?;
            }
            loop {
                let message = socket
                    .next()
                    .await
                    .ok_or_else(|| {
                        SessionSetupError::new(
                            "session_closed",
                            "connection closed before session acknowledgement",
                        )
                    })?
                    .map_err(|error| SessionSetupError::new("session_failed", error.to_string()))?;
                match message {
                    Message::Text(text) => {
                        let event = serde_json::from_str(&text).map_err(|error| {
                            SessionSetupError::new("invalid_protocol", format!("{error}"))
                        })?;
                        let ready = protocol::session_acknowledged(&event).map_err(|message| {
                            SessionSetupError::new("session_rejected", message)
                        })?;
                        on_event(text.into_bytes());
                        if ready {
                            return Ok(socket);
                        }
                    }
                    Message::Close(_) => {
                        return Err(SessionSetupError::new(
                            "session_closed",
                            "connection closed before session acknowledgement",
                        ))
                    }
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| SessionSetupError::new("timeout", "realtime session setup timed out"))?
    }
}
