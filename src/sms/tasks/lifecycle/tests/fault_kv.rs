//! Faults at actual persistence boundaries; domain collaborators remain real.
//! 在实际持久化边界注入故障，领域协作者保持真实。
use super::*;
use crate::storage::kv::{AtomicWriteError, KvKey, KvMutation, KvPair, KvValue, RangeOptions};
use std::sync::atomic::AtomicBool;
use tokio::sync::Notify;

#[derive(Debug, Default)]
pub(super) struct FaultKv {
    inner: MemoryKvStore,
    pub fail_delete: AtomicBool,
    pub fail_sync: AtomicBool,
    pub fail_release: AtomicBool,
    pub reject_index: AtomicBool,
    pub pause_delete: AtomicBool,
    pub entered: Notify,
    pub resume: Notify,
}

#[async_trait::async_trait]
impl KvStore for FaultKv {
    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, crate::storage::kv::KvError> {
        if key.starts_with("idx:") && self.reject_index.load(Ordering::Acquire) {
            return Err(crate::storage::kv::KvError::backend(
                "test fault",
                std::io::Error::other("unexpected index access"),
            ));
        }
        self.inner.get(key).await
    }
    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), crate::storage::kv::KvError> {
        self.inner.put(key, value).await
    }
    async fn delete(&self, key: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        if key.starts_with("task:snapshot:") {
            if self.pause_delete.swap(false, Ordering::AcqRel) {
                self.entered.notify_one();
                self.resume.notified().await;
            }
            if self.fail_delete.swap(false, Ordering::AcqRel) {
                return Err(crate::storage::kv::KvError::backend(
                    "test fault",
                    std::io::Error::other("injected delete failure"),
                ));
            }
        }
        self.inner.delete(key).await
    }
    async fn sync(&self) -> Result<(), crate::storage::kv::KvError> {
        if self.fail_sync.swap(false, Ordering::AcqRel) {
            return Err(crate::storage::kv::KvError::backend(
                "test fault",
                std::io::Error::other("injected sync failure"),
            ));
        }
        self.inner.sync().await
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
    async fn apply_atomic(&self, mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
        if mutations
            .iter()
            .any(|m| matches!(m, KvMutation::Put(key, _) if key.starts_with("object_consumer:")))
            && self.fail_release.swap(false, Ordering::AcqRel)
        {
            return Err(AtomicWriteError::Rejected(
                "injected consumer failure".into(),
            ));
        }
        self.inner.apply_atomic(mutations).await
    }
}
