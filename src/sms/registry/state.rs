use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::proto::sms::{McpRegistryEvent, McpServerRecord, NodeBackendSnapshot};
use crate::sms::registry::repository_kv::KvMcpRegistryRepository;
use crate::sms::registry_watch::RegistryWatchHub;

#[derive(Debug)]
pub struct McpRegistryState {
    pub records: RwLock<HashMap<String, McpServerRecord>>,
    pub watch: RegistryWatchHub<McpRegistryEvent>,
    pub repository: Option<Arc<KvMcpRegistryRepository>>,
}

#[derive(Debug)]
pub struct BackendRegistryState {
    pub snapshots: RwLock<HashMap<String, NodeBackendSnapshot>>,
}

impl McpRegistryState {
    pub fn new(
        repository: Option<Arc<KvMcpRegistryRepository>>,
        event_buffer_size: usize,
        broadcast_buffer_size: usize,
    ) -> Self {
        Self {
            records: RwLock::new(HashMap::new()),
            watch: RegistryWatchHub::new(event_buffer_size, broadcast_buffer_size),
            repository,
        }
    }

    pub fn current_revision(&self) -> u64 {
        self.watch.current_revision()
    }

    pub fn bump_revision(&self) -> u64 {
        self.watch.bump_revision()
    }

    pub async fn push_event(&self, event: McpRegistryEvent) {
        self.watch.push_event(event).await;
    }

    pub async fn replace_records(&self, records: Vec<McpServerRecord>) {
        let mut map = self.records.write().await;
        map.clear();
        for record in records {
            map.insert(record.server_id.clone(), record);
        }
    }
}

impl BackendRegistryState {
    pub fn new() -> Self {
        Self {
            snapshots: RwLock::new(HashMap::new()),
        }
    }
}
