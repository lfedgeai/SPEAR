//! Owned handles and bounded buffers; cleanup never commits / 有归属的句柄及有界 buffer，清理绝不提交。
use super::{
    config::ProjectFsConfig,
    model::{fs_error, Node},
    service::{FsAccessContext, FileInfo},
};
use bytes::Bytes;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tonic::Status;

pub(super) struct Budget {
    pub(super) used: AtomicUsize,
    maximum: usize,
}

pub(super) struct Buffer {
    pub bytes: Vec<u8>,
    pub frozen: Option<Bytes>,
    budget: Arc<Budget>,
    reserved: usize,
}

impl Buffer {
    pub fn new(budget: Arc<Budget>) -> Self {
        Self {
            bytes: Vec::new(),
            frozen: None,
            budget,
            reserved: 0,
        }
    }

    pub fn reserve(&mut self, amount: usize, limit: usize) -> Result<(), Status> {
        let next = self
            .reserved
            .checked_add(amount)
            .filter(|n| *n <= limit)
            .ok_or_else(|| fs_error("EFBIG"))?;
        let mut used = self.budget.used.load(Ordering::Acquire);
        loop {
            let total = used
                .checked_add(amount)
                .filter(|total| *total <= self.budget.maximum)
                .ok_or_else(|| {
                    Status::resource_exhausted("Filesystem total write buffer quota exceeded")
                })?;
            match self.budget.used.compare_exchange_weak(
                used,
                total,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(current) => used = current,
            }
        }
        self.reserved = next;
        Ok(())
    }

    /// Duplicate transport retries compare full bytes, never append twice / 传输重试比较完整字节，不重复追加。
    pub fn write(&mut self, offset: usize, data: &[u8], limit: usize) -> Result<usize, Status> {
        if self.frozen.is_some() {
            return Err(fs_error("EBUSY"));
        }
        let end = offset
            .checked_add(data.len())
            .ok_or_else(|| fs_error("EFBIG"))?;
        if offset < self.bytes.len() && end <= self.bytes.len() && self.bytes[offset..end] == *data
        {
            return Ok(end);
        }
        if offset != self.bytes.len() {
            return Err(Status::aborted("Write offset conflict"));
        }
        self.reserve(data.len(), limit)?;
        if self.bytes.try_reserve_exact(data.len()).is_err() {
            self.reserved -= data.len();
            self.budget.used.fetch_sub(data.len(), Ordering::AcqRel);
            return Err(Status::resource_exhausted(
                "Cannot allocate filesystem write buffer",
            ));
        }
        self.bytes.extend_from_slice(data);
        Ok(self.bytes.len())
    }

    pub fn freeze(&mut self) -> Bytes {
        self.frozen
            .get_or_insert_with(|| Bytes::from(std::mem::take(&mut self.bytes)))
            .clone()
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.budget.used.fetch_sub(self.reserved, Ordering::AcqRel);
    }
}

pub(super) enum HandleBody {
    Read,
    Write {
        buffer: Buffer,
        uploaded: bool,
        base_revision: Option<u64>,
    },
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
    pub writable: bool,
    pub cancel: CancellationToken,
    pub active: AtomicBool,
    pub state: tokio::sync::Mutex<HandleState>,
}

pub(super) struct HandleRegistry {
    entries: Mutex<HashMap<String, Arc<Handle>>>,
    pub budget: Arc<Budget>,
    config: ProjectFsConfig,
}

impl HandleRegistry {
    pub fn new(config: ProjectFsConfig) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            budget: Arc::new(Budget {
                used: AtomicUsize::new(0),
                maximum: config.max_total_buffer_bytes,
            }),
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
                && (s.original_content == content || s.id == content)
        })
    }
}
