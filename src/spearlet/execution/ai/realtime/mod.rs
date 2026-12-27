//! Realtime network driver: no host API, FD table, or detached reader/writer tasks.
//! 实时网络驱动：不依赖 host API、FD 表或独立的读写子任务。

mod connection;
pub mod protocol;
mod transport;
pub use connection::SessionSetupError;

use super::streaming::StreamingWebsocketPlan;
use async_trait::async_trait;
use futures::{SinkExt, StreamExt};
use std::{collections::HashMap, time::Duration};
use tokio_tungstenite::tungstenite::Message;

/// The caller supplies queues and readiness; the driver owns only protocol/network state.
/// 调用方提供队列与就绪通知，驱动仅持有协议和网络状态。
#[async_trait]
pub trait RealtimeIo: Send + Sync {
    async fn next_message(&self) -> Result<Option<OutboundMessage>, String>;
    fn on_control_sent(&self);
    fn on_event(&self, event: Vec<u8>);
    fn on_ready(&self);
}

pub enum OutboundMessage {
    Audio(Vec<u8>),
    Control(String),
}

pub struct RealtimeSession {
    pub plan: StreamingWebsocketPlan,
    pub ws_url_override: Option<String>,
    pub client_secret_override: Option<String>,
    pub environment: HashMap<String, String>,
}

impl RealtimeSession {
    pub async fn run(self, io: &impl RealtimeIo) -> Result<(), String> {
        let mut socket = self
            .connect(Duration::from_secs(20), None, |event| io.on_event(event))
            .await
            .map_err(|error| error.to_string())?;
        io.on_ready();

        let (mut writer, mut reader) = (&mut socket).split();
        let write = async {
            while let Some(message) = io.next_message().await? {
                let control = matches!(&message, OutboundMessage::Control(_));
                let text = match message {
                    OutboundMessage::Audio(audio) => protocol::audio_append(&audio),
                    OutboundMessage::Control(text) => text,
                };
                writer
                    .send(Message::Text(text))
                    .await
                    .map_err(|error| format!("websocket send failed: {error}"))?;
                if control {
                    io.on_control_sent();
                }
            }
            Ok::<_, String>(())
        };
        let read = async {
            while let Some(message) = reader.next().await {
                match message.map_err(|error| format!("websocket read failed: {error}"))? {
                    Message::Text(text) => io.on_event(text.into_bytes()),
                    Message::Binary(bytes) => io.on_event(bytes),
                    Message::Close(_) => return Ok(()),
                    _ => {}
                }
            }
            Ok::<_, String>(())
        };
        // Both futures are children of this call; completion/cancellation drops the other half.
        // 两个 future 都属于本次调用，完成或取消时会丢弃另一半。
        tokio::select! {
            result = write => result,
            result = read => result,
        }
    }
}
