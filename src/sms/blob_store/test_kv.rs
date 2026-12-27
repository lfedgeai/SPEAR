//! Faults decorate the real MemoryKV, never the domain implementation.
//! 故障注入装饰真实 MemoryKV，不替换领域实现。
use crate::storage::kv::*;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

#[derive(Debug, Default)]
pub(super) struct FaultKv {
    inner: MemoryKvStore,
    pub reject: AtomicBool,
    pub unknown: AtomicBool,
    pub sync_failed: AtomicBool,
    pub pause: AtomicBool,
    pub entered: Notify,
    pub resume: Notify,
}

#[async_trait::async_trait]
impl KvStore for FaultKv {
    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, crate::storage::kv::KvError> {
        self.inner.get(key).await
    }
    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), crate::storage::kv::KvError> {
        self.inner.put(key, value).await
    }
    async fn delete(&self, key: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        self.inner.delete(key).await
    }
    async fn exists(&self, key: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        self.inner.exists(key).await
    }
    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        self.inner.scan_prefix(prefix).await
    }
    async fn keys_with_prefix(
        &self,
        prefix: &str,
    ) -> Result<Vec<KvKey>, crate::storage::kv::KvError> {
        self.inner.keys_with_prefix(prefix).await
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
    async fn scan_prefix_page(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
        reverse: bool,
    ) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        assert!(limit <= 128);
        self.inner
            .scan_prefix_page(prefix, after, limit, reverse)
            .await
    }
    async fn sync(&self) -> Result<(), crate::storage::kv::KvError> {
        if self.sync_failed.load(Ordering::Acquire) {
            return Err(crate::storage::kv::KvError::backend(
                "test fault",
                std::io::Error::other("Injected sync failure"),
            ));
        }
        self.inner.sync().await
    }
    async fn apply_atomic(&self, mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
        if self.reject.load(Ordering::Acquire) {
            return Err(AtomicWriteError::Rejected("Injected rejection".into()));
        }
        if self.pause.swap(false, Ordering::AcqRel) {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        self.inner.apply_atomic(mutations).await?;
        if self.unknown.swap(false, Ordering::AcqRel) {
            self.sync_failed.store(true, Ordering::Release);
            return Err(AtomicWriteError::Unknown(
                "Injected lost confirmation".into(),
            ));
        }
        Ok(())
    }
}
