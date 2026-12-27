use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio::time::interval;
use tokio_util::sync::CancellationToken;
use tonic::transport::Channel;
use tracing::{debug, warn};

use crate::proto::sms::mcp_registry_service_client::McpRegistryServiceClient;
use crate::proto::sms::{ListMcpServersRequest, McpServerRecord, WatchMcpServersRequest};
use crate::spearlet::config::SpearletConfig;
use crate::spearlet::controller::Controller;

#[derive(Debug, Clone, Default)]
pub struct McpRegistrySnapshot {
    pub revision: u64,
    pub servers: Vec<McpServerRecord>,
}

#[derive(Debug, Default)]
pub struct McpRegistryCache {
    inner: parking_lot::RwLock<Arc<McpRegistrySnapshot>>,
}

impl McpRegistryCache {
    pub fn snapshot(&self) -> Arc<McpRegistrySnapshot> {
        self.inner.read().clone()
    }

    fn replace(&self, snapshot: McpRegistrySnapshot) {
        *self.inner.write() = Arc::new(snapshot);
    }
}

#[derive(Debug)]
pub struct McpRegistrySyncService {
    config: Arc<SpearletConfig>,
    sms_channel: Channel,
    cache: Arc<McpRegistryCache>,
    cancel: CancellationToken,
}

impl McpRegistrySyncService {
    pub fn new(config: Arc<SpearletConfig>, sms_channel: Channel) -> Self {
        Self {
            config,
            sms_channel,
            cache: global_registry_cache(),
            cancel: CancellationToken::new(),
        }
    }
}

#[async_trait::async_trait]
impl Controller for McpRegistrySyncService {
    fn name(&self) -> &'static str {
        "mcp_registry_sync"
    }

    async fn serve(&self) -> std::io::Result<()> {
        tokio::select! { biased; _ = self.cancel.cancelled() => {}, _ = sync_loop(self.config.clone(), self.sms_channel.clone(), self.cache.clone(), self.cancel.clone()) => {} }
        Ok(())
    }

    fn shutdown(&self) {
        self.cancel.cancel();
    }
}

async fn refresh_once(
    config: &SpearletConfig,
    client: &mut McpRegistryServiceClient<Channel>,
    cache: &McpRegistryCache,
) -> Result<u64, tonic::Status> {
    let per_attempt = Duration::from_millis(config.sms_connect_timeout_ms)
        .min(Duration::from_secs(5))
        .max(Duration::from_millis(1));
    let resp = tokio::time::timeout(
        per_attempt,
        client.list_mcp_servers(ListMcpServersRequest { since_revision: 0 }),
    )
    .await
    .map_err(|_| tonic::Status::deadline_exceeded("list_mcp_servers timeout"))??
    .into_inner();
    let server_ids = resp
        .servers
        .iter()
        .map(|s| s.server_id.clone())
        .collect::<Vec<_>>();
    let snapshot = McpRegistrySnapshot {
        revision: resp.revision,
        servers: resp.servers,
    };
    cache.replace(snapshot);
    debug!(
        revision = resp.revision,
        server_count = server_ids.len(),
        server_ids = ?server_ids,
        "MCP registry snapshot replaced"
    );
    Ok(resp.revision)
}

/// Readers share snapshots, never the synchronization worker.
/// 读取者共享快照，不持有同步任务。
pub fn global_registry_cache() -> Arc<McpRegistryCache> {
    static CACHE: OnceLock<Arc<McpRegistryCache>> = OnceLock::new();
    CACHE.get_or_init(Default::default).clone()
}

async fn sync_loop(
    config: Arc<SpearletConfig>,
    channel: Channel,
    cache: Arc<McpRegistryCache>,
    cancel: CancellationToken,
) {
    let mut backoff_ms = config.sms_connect_retry_ms.max(200);
    let mut watch_cursor_revision: u64;
    let mut poll = interval(Duration::from_secs(60));

    loop {
        if cancel.is_cancelled() {
            return;
        }

        let mut client = McpRegistryServiceClient::new(channel.clone());

        match refresh_once(&config, &mut client, &cache).await {
            Ok(r) => {
                watch_cursor_revision = r;
                debug!(watch_cursor_revision, "MCP registry snapshot refreshed");
                backoff_ms = config.sms_connect_retry_ms.max(200);
            }
            Err(e) => {
                warn!(error = %e, "MCP registry list failed");
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                }
                backoff_ms = (backoff_ms * 2).min(10_000);
                continue;
            }
        }

        let per_attempt = Duration::from_millis(config.sms_connect_timeout_ms)
            .min(Duration::from_secs(5))
            .max(Duration::from_millis(1));
        let mut watch_stream = match tokio::time::timeout(
            per_attempt,
            client.watch_mcp_servers(WatchMcpServersRequest {
                since_revision: watch_cursor_revision,
            }),
        )
        .await
        {
            Ok(Ok(r)) => r.into_inner(),
            Ok(Err(e)) => {
                warn!(error = %e, "MCP registry watch start failed");
                continue;
            }
            Err(_) => {
                warn!("MCP registry watch start timeout");
                continue;
            }
        };

        loop {
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = poll.tick() => {
                    if let Ok(r) = refresh_once(&config, &mut client, &cache).await {
                        watch_cursor_revision = r;
                    }
                }
                msg = watch_stream.message() => {
                    match msg {
                        Ok(Some(resp)) => {
                            if let Some(event) = resp.event {
                                if event.revision > watch_cursor_revision {
                                    if let Ok(r) = refresh_once(&config, &mut client, &cache).await {
                                        watch_cursor_revision = r;
                                    }
                                }
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            warn!(error = %e, "MCP registry watch ended");
                            break;
                        }
                    }
                }
            }
        }
    }
}
