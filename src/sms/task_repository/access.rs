//! Per-Task access leases fence snapshot mutation without a global Task lock.
//! 按 Task 的访问租约隔离快照修改，不使用全局 Task 锁。
use dashmap::DashMap;
use std::sync::Arc;
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

type Locks = DashMap<String, Arc<RwLock<()>>>;

#[derive(Debug, Clone, Default)]
pub(super) struct TaskAccess {
    locks: Arc<Locks>,
}

impl TaskAccess {
    fn entry(&self, task: &str) -> AccessEntry {
        let lock = self
            .locks
            .entry(task.to_owned())
            .or_insert_with(|| Arc::new(RwLock::new(())))
            .clone();
        AccessEntry {
            locks: self.locks.clone(),
            task: task.to_owned(),
            lock: Some(lock),
        }
    }

    pub(super) async fn read(&self, task: &str) -> TaskAccessLease {
        let entry = self.entry(task);
        let guard = entry.lock.as_ref().unwrap().clone().read_owned().await;
        TaskLease {
            _guard: guard,
            _entry: entry,
        }
    }

    pub(super) async fn write(&self, task: &str) -> TaskLease<OwnedRwLockWriteGuard<()>> {
        let entry = self.entry(task);
        let guard = entry.lock.as_ref().unwrap().clone().write_owned().await;
        TaskLease {
            _guard: guard,
            _entry: entry,
        }
    }
}

/// Drop the acquired guard before removing an unused keyed entry.
/// 先释放已获取的守卫，再删除无人使用的键控条目。
pub(crate) struct TaskLease<G> {
    _guard: G,
    _entry: AccessEntry,
}

pub(crate) type TaskAccessLease = TaskLease<OwnedRwLockReadGuard<()>>;

struct AccessEntry {
    locks: Arc<Locks>,
    task: String,
    lock: Option<Arc<RwLock<()>>>,
}

impl Drop for AccessEntry {
    fn drop(&mut self) {
        // Waiters also own an Arc; remove_if checks ownership under the map lock.
        // 等待者也持有 Arc；remove_if 在 map 锁内检查所有权。
        drop(self.lock.take());
        self.locks
            .remove_if(&self.task, |_, lock| Arc::strong_count(lock) == 1);
    }
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
