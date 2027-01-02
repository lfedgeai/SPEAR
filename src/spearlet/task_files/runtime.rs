//! Shared local admission; registry locks never span network I/O.
//! 共享本地准入，注册表锁绝不跨越网络 I/O。
use super::buffer::{Budget, Buffer, Frozen};
use crate::proto::sms::{FsEntry, FsIdentity, FsWriteHandle};
use parking_lot::Mutex;
use std::{
    collections::{BTreeSet, HashMap},
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
use tonic::Status;

#[path = "maintenance.rs"]
mod maintenance;

#[cfg(test)]
#[path = "owner_tests.rs"]
mod owner_tests;

const IDLE_LIMIT: Duration = Duration::from_secs(300);
pub(super) const MAX_LIFETIME: Duration = Duration::from_secs(3600);
const OWNER_HANDLES: usize = 32;
const MAX_OWNERS: usize = 4096;

#[derive(Debug)]
pub struct ProjectFilesRuntime {
    entries: Mutex<HashMap<String, Arc<LocalWriteSession>>>,
    owners: Mutex<HashMap<(String, String, String), Arc<ExecutionFileOwner>>>,
    pub(super) budget: Arc<Budget>,
    slots: Arc<tokio::sync::Semaphore>,
    owner_handles: usize,
    maintenance_started: AtomicBool,
    shutdown: CancellationToken,
}

/// Shared by short-lived clients and writes belonging to one execution.
/// 同一执行的短生命周期客户端与写会话共享此状态。
#[derive(Debug)]
pub(super) struct ExecutionFileOwner {
    pub cancel: CancellationToken,
    pub projects: Mutex<BTreeSet<String>>,
    slots: Arc<tokio::sync::Semaphore>,
    // Keep cancellation and retry identities across short-lived clients for one lifetime.
    // 跨短生命周期客户端保留取消及重试身份，保留期为一个最大生命周期。
    retained_at: Mutex<Instant>,
}

impl ExecutionFileOwner {
    pub(super) fn touch(&self) {
        *self.retained_at.lock() = Instant::now();
    }

    fn retained(owner: &Arc<Self>, now: Instant) -> bool {
        Arc::strong_count(owner) > 1
            || ((owner.cancel.is_cancelled() || !owner.projects.lock().is_empty())
                && now.saturating_duration_since(*owner.retained_at.lock()) < MAX_LIFETIME)
    }
}

/// Both permits follow the write through opening, upload and abort cleanup.
/// 两级准入名额覆盖打开、上传和取消清理的完整生命周期。
#[derive(Debug)]
pub(super) struct WriteAdmission {
    _global: tokio::sync::OwnedSemaphorePermit,
    _owner: tokio::sync::OwnedSemaphorePermit,
    pub(super) created: Instant,
}

impl Default for ProjectFilesRuntime {
    fn default() -> Self {
        Self::new(128 * 1024 * 1024, 256)
    }
}

/// Local buffers and acknowledgements, not the durable SMS state machine.
/// 本地缓冲与确认结果，不是 SMS 持久状态机。
#[derive(Debug)]
pub(super) enum LocalWriteState {
    Open(Buffer),
    Frozen(Arc<Frozen>),
    Committed(FsEntry),
    // Local I/O stopped; this does not confirm the durable SMS outcome.
    // 本地 I/O 已停止；这不代表 SMS 持久状态已确认。
    Aborted,
}

/// One trusted identity owns cancellation, close serialization and admission.
/// 同一可信身份持有取消控制、关闭串行化与准入名额。
#[derive(Debug)]
pub(super) struct LocalWriteSession {
    pub handle: FsWriteHandle,
    pub endpoint: String,
    pub state: Mutex<LocalWriteState>,
    pub close: tokio::sync::Mutex<()>,
    pub cancel: CancellationToken,
    pub touched: Mutex<Instant>,
    pub renewed: tokio::sync::Mutex<Instant>,
    pub owner: Arc<ExecutionFileOwner>,
    // A cancelled PUT retains admission until its final local reference drops.
    // PUT 取消后，最后一个本地引用释放前仍占用准入名额。
    admission: WriteAdmission,
}

impl LocalWriteSession {
    pub fn new(
        handle: FsWriteHandle,
        endpoint: String,
        buffer: Buffer,
        admission: WriteAdmission,
        owner: Arc<ExecutionFileOwner>,
    ) -> Self {
        Self {
            handle,
            endpoint,
            state: Mutex::new(LocalWriteState::Open(buffer)),
            close: tokio::sync::Mutex::new(()),
            cancel: CancellationToken::new(),
            touched: Mutex::new(Instant::now()),
            renewed: tokio::sync::Mutex::new(Instant::now()),
            owner,
            admission,
        }
    }

    pub fn stop(&self) {
        self.cancel.cancel();
        let mut state = self.state.lock();
        if !matches!(*state, LocalWriteState::Committed(_)) {
            *state = LocalWriteState::Aborted;
        }
    }

    fn expired(&self, now: Instant) -> bool {
        // Cancellation stops I/O, but its identity must survive failed remote aborts.
        // 取消仅停止 I/O，远端取消失败后仍须保留身份以便重试。
        now.saturating_duration_since(*self.touched.lock()) >= IDLE_LIMIT
            || now.saturating_duration_since(self.admission.created) >= MAX_LIFETIME
    }

    pub fn freeze(&self) -> Result<Arc<Frozen>, Status> {
        let mut state = self.state.lock();
        match &*state {
            LocalWriteState::Frozen(data) => return Ok(data.clone()),
            LocalWriteState::Open(_) => {}
            _ => return Err(Status::failed_precondition("Write is terminal")),
        }
        let LocalWriteState::Open(buffer) =
            std::mem::replace(&mut *state, LocalWriteState::Aborted)
        else {
            unreachable!()
        };
        let frozen = buffer.freeze();
        *state = LocalWriteState::Frozen(frozen.clone());
        Ok(frozen)
    }
}

impl ProjectFilesRuntime {
    /// Test observations use the production buffer and reservation.
    /// 测试观测使用生产缓冲及配额。
    #[cfg(test)]
    pub(crate) fn used_bytes(&self) -> usize {
        self.budget.used()
    }

    #[cfg(all(test, feature = "sms-rustfs"))]
    pub(crate) fn available_handles_for_test(&self) -> usize {
        self.slots.available_permits()
    }

    #[cfg(test)]
    pub(crate) fn freeze_observation(&self, id: &str) -> (usize, bool, bytes::Bytes) {
        let write = self.entries.lock().get(id).unwrap().clone();
        let (capacity, pointer) = {
            let state = write.state.lock();
            let LocalWriteState::Open(buffer) = &*state else {
                panic!("Expected open buffer")
            };
            (buffer.capacity(), buffer.as_ref().as_ptr())
        };
        let frozen = write.freeze().unwrap();
        (
            capacity,
            pointer == frozen.bytes.as_ptr(),
            frozen.bytes.clone(),
        )
    }

    #[cfg(test)]
    pub(crate) fn expire_for_test(&self, id: &str) {
        *self.entries.lock().get(id).unwrap().touched.lock() =
            Instant::now() - Duration::from_secs(300);
    }

    pub fn new(total_bytes: usize, max_handles: usize) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            owners: Mutex::new(HashMap::new()),
            budget: Budget::new(total_bytes),
            slots: Arc::new(tokio::sync::Semaphore::new(max_handles)),
            owner_handles: max_handles.min(OWNER_HANDLES),
            maintenance_started: AtomicBool::new(false),
            shutdown: CancellationToken::new(),
        }
    }

    pub(super) fn execution(
        &self,
        endpoint: &str,
        task: &str,
        owner: &str,
    ) -> Result<Arc<ExecutionFileOwner>, Status> {
        let mut owners = self.owners.lock();
        owners.retain(|_, owner| ExecutionFileOwner::retained(owner, Instant::now()));
        let key = (endpoint.to_owned(), task.to_owned(), owner.to_owned());
        if let Some(owner) = owners.get(&key) {
            owner.touch();
            return Ok(owner.clone());
        }
        // Never evict a live or retained cancellation fence to admit another identity.
        // 不得为准入新身份而驱逐存活或仍在保留期内的取消屏障。
        if owners.len() >= MAX_OWNERS {
            return Err(Status::resource_exhausted(
                "Local execution owner limit exceeded",
            ));
        }
        let owner = Arc::new(ExecutionFileOwner {
            cancel: CancellationToken::new(),
            projects: Mutex::new(BTreeSet::new()),
            slots: Arc::new(tokio::sync::Semaphore::new(self.owner_handles)),
            retained_at: Mutex::new(Instant::now()),
        });
        owners.insert(key, owner.clone());
        Ok(owner)
    }

    pub(super) fn admit(&self, owner: &ExecutionFileOwner) -> Result<WriteAdmission, Status> {
        self.sweep(Instant::now());
        if owner.cancel.is_cancelled() {
            return Err(Status::cancelled("Execution files cancelled"));
        }
        let local = owner
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Status::resource_exhausted("Execution write handle limit exceeded"))?;
        let global = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Status::resource_exhausted("Local write handle limit exceeded"))?;
        Ok(WriteAdmission {
            _global: global,
            _owner: local,
            created: Instant::now(),
        })
    }

    pub(super) fn insert(&self, write: Arc<LocalWriteSession>) -> Result<(), Status> {
        let mut entries = self.entries.lock();
        if write.owner.cancel.is_cancelled() {
            return Err(Status::cancelled("Execution files cancelled"));
        }
        if write.cancel.is_cancelled() || write.expired(Instant::now()) {
            write.stop();
            return Err(Status::failed_precondition("Local write expired"));
        }
        entries.insert(write.handle.write_id.clone(), write);
        Ok(())
    }

    pub(super) fn get(
        &self,
        identity: &FsIdentity,
        endpoint: &str,
        id: &str,
    ) -> Result<Arc<LocalWriteSession>, Status> {
        let write = self.lookup(identity, endpoint, id)?;
        if write.cancel.is_cancelled() {
            return Err(Status::cancelled("Write cancelled"));
        }
        Ok(write)
    }

    /// Stop local I/O while retaining admission and trusted identity until abort is confirmed.
    /// 停止本地 I/O，取消确认前保留准入名额与可信身份。
    pub(super) fn cancel(
        &self,
        identity: &FsIdentity,
        endpoint: &str,
        id: &str,
    ) -> Result<Arc<LocalWriteSession>, Status> {
        let write = self.lookup(identity, endpoint, id)?;
        write.stop();
        Ok(write)
    }

    /// Both active I/O and abort retries obey the same identity and age bounds.
    /// 活跃 I/O 与取消重试遵守相同的身份和期限约束。
    fn lookup(
        &self,
        identity: &FsIdentity,
        endpoint: &str,
        id: &str,
    ) -> Result<Arc<LocalWriteSession>, Status> {
        let write = self
            .entries
            .lock()
            .get(id)
            .cloned()
            .filter(|write| {
                write.handle.identity.as_ref() == Some(identity) && write.endpoint == endpoint
            })
            .ok_or_else(|| Status::not_found("Filesystem write handle not found"))?;
        if write.expired(Instant::now()) {
            write.stop();
            self.entries.lock().remove(id);
            return Err(Status::failed_precondition("Local write expired"));
        }
        *write.touched.lock() = Instant::now();
        Ok(write)
    }

    pub(super) fn remove(&self, id: &str) {
        if let Some(write) = self.entries.lock().remove(id) {
            write.stop();
        }
    }

    pub(super) fn owner(
        &self,
        identity: &FsIdentity,
        endpoint: &str,
    ) -> Vec<Arc<LocalWriteSession>> {
        self.entries
            .lock()
            .values()
            .filter(|write| {
                write.handle.identity.as_ref() == Some(identity) && write.endpoint == endpoint
            })
            .cloned()
            .collect()
    }
}
