//! Ordered, reclaimable domain locks; no Project-wide mutation mutex.
//! 有序且可回收的领域锁，不使用 Project 级变更互斥锁。
use dashmap::DashMap;
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

/// Variant order is the acquisition order; duplicate requests merge to write.
/// 枚举顺序即加锁顺序；重复资源请求合并为写锁。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Resource {
    Policy,
    WriteQuota,
    Session(String),
    Directory(String),
    Name(String, String),
    NodeQuota,
    Node(String),
    Content(String),
}

pub(super) type Requests = BTreeMap<Resource, bool>;
type Key = (String, Resource);
type Locks = DashMap<Key, Arc<RwLock<()>>>;

#[derive(Default)]
pub(super) struct DomainLocks {
    locks: Arc<Locks>,
}

impl DomainLocks {
    pub(super) async fn acquire(&self, project: &str, requests: &Requests) -> MutationGuards {
        let mut guards = Vec::new();
        for (resource, exclusive) in requests {
            let key = (project.to_owned(), resource.clone());
            let lock = self
                .locks
                .entry(key.clone())
                .or_insert_with(|| Arc::new(RwLock::new(())))
                .clone();
            let entry = LockEntry {
                locks: self.locks.clone(),
                key,
                lock: Some(lock.clone()),
            };
            let guard = if *exclusive {
                Guard::Write {
                    _guard: lock.write_owned().await,
                }
            } else {
                Guard::Read {
                    _guard: lock.read_owned().await,
                }
            };
            guards.push(Lease {
                _guard: guard,
                _entry: entry,
            });
        }
        MutationGuards { _leases: guards }
    }
}

pub(super) struct MutationGuards {
    _leases: Vec<Lease>,
}

enum Guard {
    Read { _guard: OwnedRwLockReadGuard<()> },
    Write { _guard: OwnedRwLockWriteGuard<()> },
}

// Release the guard before reclaiming its keyed entry, including cancellation.
// 包括取消路径在内，先释放守卫再回收对应键条目。
struct Lease {
    _guard: Guard,
    _entry: LockEntry,
}

struct LockEntry {
    locks: Arc<Locks>,
    key: Key,
    lock: Option<Arc<RwLock<()>>>,
}

impl Drop for LockEntry {
    fn drop(&mut self) {
        drop(self.lock.take());
        self.locks
            .remove_if(&self.key, |_, lock| Arc::strong_count(lock) == 1);
    }
}

#[cfg(test)]
#[path = "domain_locks_tests.rs"]
mod tests;
