//! Inject failures or pauses at actual KV writes, not domain operations.
//! 在真实 KV 写入处注入失败或暂停，不替换领域操作。
use super::*;
use crate::storage::kv::{AtomicWriteError, KvKey, KvMutation, KvPair, KvValue, RangeOptions};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tokio::sync::Notify;

#[derive(Debug, Default)]
pub(super) struct FaultKv {
    inner: MemoryKvStore,
    pub fail_prefix: Mutex<Option<&'static str>>,
    pub fail_index_read: AtomicBool,
    pub pause_state: AtomicBool,
    pub pause_snapshot: AtomicBool,
    pub entered: Notify,
    pub resume: Notify,
}

#[async_trait::async_trait]
impl KvStore for FaultKv {
    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, crate::storage::kv::KvError> {
        if key.starts_with("idx:task_active_instances:")
            && self.fail_index_read.load(Ordering::Acquire)
        {
            return Err(crate::storage::kv::KvError::backend(
                "test fault",
                std::io::Error::other("injected index read failure"),
            ));
        }
        self.inner.get(key).await
    }
    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), crate::storage::kv::KvError> {
        if self
            .fail_prefix
            .lock()
            .unwrap()
            .is_some_and(|p| key.starts_with(p))
        {
            return Err(crate::storage::kv::KvError::backend(
                "test fault",
                std::io::Error::other("injected write failure"),
            ));
        }
        if key.starts_with("task:snapshot:") && self.pause_snapshot.swap(false, Ordering::AcqRel) {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        if key.starts_with("task:operational_state:")
            && self.pause_state.swap(false, Ordering::AcqRel)
        {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        self.inner.put(key, value).await
    }
    async fn delete(&self, key: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        self.inner.delete(key).await
    }
    async fn exists(&self, key: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        self.inner.exists(key).await
    }
    async fn keys_with_prefix(
        &self,
        prefix: &str,
    ) -> Result<Vec<KvKey>, crate::storage::kv::KvError> {
        self.inner.keys_with_prefix(prefix).await
    }
    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        self.inner.scan_prefix(prefix).await
    }
    async fn range(
        &self,
        options: &RangeOptions,
    ) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        self.inner.range(options).await
    }
    async fn count(&self) -> Result<usize, crate::storage::kv::KvError> {
        self.inner.count().await
    }
    async fn clear(&self) -> Result<(), crate::storage::kv::KvError> {
        self.inner.clear().await
    }
    async fn sync(&self) -> Result<(), crate::storage::kv::KvError> {
        self.inner.sync().await
    }
    async fn apply_atomic(&self, mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
        // Consumer keys commit together; a rejected batch writes neither key.
        // consumer 键一起提交，被拒绝的批次不会写入任何键。
        if self.fail_prefix.lock().unwrap().is_some_and(|prefix| {
            mutations.iter().any(|mutation| match mutation {
                KvMutation::Put(key, _) | KvMutation::Delete(key) => key.starts_with(prefix),
            })
        }) {
            return Err(AtomicWriteError::Rejected(
                "injected batch rejection".into(),
            ));
        }
        self.inner.apply_atomic(mutations).await
    }
}
