//! Bounded read snapshots; SMS never owns write bytes / 有界读快照；SMS 不持有写入字节。
use super::{
    config::ProjectFsConfig,
    model::Node,
    types::{FileInfo, FsAccessContext},
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tonic::Status;

pub(super) enum HandleBody {
    Read,
    Closed(FileInfo),
    Aborted,
}

pub(super) struct HandleState {
    pub node: Node,
    pub opened_info: FileInfo,
    pub body: HandleBody,
    pub expires: Instant,
}

pub(super) struct Handle {
    pub id: String,
    pub access: FsAccessContext,
    pub original_content: String,
    pub cancel: CancellationToken,
    pub active: AtomicBool,
    pub state: tokio::sync::Mutex<HandleState>,
}

pub(super) struct HandleRegistry {
    entries: Mutex<HashMap<String, Arc<Handle>>>,
    config: ProjectFsConfig,
}

impl HandleRegistry {
    pub fn new(config: ProjectFsConfig) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            config,
        }
    }

    pub fn insert(&self, handle: Handle) -> Result<Arc<Handle>, Status> {
        let mut entries = self.entries.lock().unwrap();
        if entries.len() >= self.config.max_handles {
            return Err(Status::resource_exhausted(
                "Filesystem handle limit exceeded",
            ));
        }
        let handle = Arc::new(handle);
        entries.insert(handle.id.clone(), handle.clone());
        Ok(handle)
    }

    pub fn get(&self, access: &FsAccessContext, id: &str) -> Result<Arc<Handle>, Status> {
        self.entries
            .lock()
            .unwrap()
            .get(id)
            .filter(|s| s.access == *access)
            .cloned()
            .ok_or_else(|| Status::not_found("Filesystem handle not found"))
    }

    pub fn all(&self) -> Vec<Arc<Handle>> {
        self.entries.lock().unwrap().values().cloned().collect()
    }

    pub fn remove(&self, id: &str) {
        self.entries.lock().unwrap().remove(id);
    }

    pub fn has_project(&self, project: &str) -> bool {
        self.entries
            .lock()
            .unwrap()
            .values()
            .any(|s| s.access.project == project && s.active.load(Ordering::Acquire))
    }

    /// Check bounded live handles without allocating a protection set.
    /// 检查有界活动句柄，不分配保护集合。
    pub fn protects(&self, project: &str, content: &str) -> bool {
        self.entries.lock().unwrap().values().any(|s| {
            s.access.project == project
                && s.active.load(Ordering::Acquire)
                && s.original_content == content
        })
    }
}
