//! Fault injection around real MemoryKV atomic operations.
//! 在真实 MemoryKV 原子操作外围注入故障。
use super::*;
use crate::storage::kv::{KvKey, KvPair, KvValue, MemoryKvStore};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

#[derive(Debug, Default)]
pub(super) struct FaultKv {
    pub inner: MemoryKvStore,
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
    async fn put(&self, _: &KvKey, _: &KvValue) -> Result<(), crate::storage::kv::KvError> {
        Err(crate::storage::kv::KvError::backend(
            "test fault",
            std::io::Error::other("non-atomic writes unavailable"),
        ))
    }
    async fn delete(&self, _: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        Err(crate::storage::kv::KvError::backend(
            "test fault",
            std::io::Error::other("non-atomic writes unavailable"),
        ))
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
    async fn sync(&self) -> Result<(), crate::storage::kv::KvError> {
        if self.sync_failed.load(Ordering::Acquire) {
            return Err(crate::storage::kv::KvError::backend(
                "test fault",
                std::io::Error::other("injected sync failure"),
            ));
        }
        self.inner.sync().await
    }
    async fn apply_atomic(&self, batch: &[KvMutation]) -> Result<(), AtomicWriteError> {
        if self.reject.load(Ordering::Acquire) {
            return Err(AtomicWriteError::Rejected("injected rejection".into()));
        }
        if self.pause.swap(false, Ordering::AcqRel) {
            self.entered.notify_one();
            self.resume.notified().await;
        }
        self.inner.apply_atomic(batch).await?;
        if self.unknown.swap(false, Ordering::AcqRel) {
            self.sync_failed.store(true, Ordering::Release);
            return Err(AtomicWriteError::Unknown(
                "injected lost acknowledgement".into(),
            ));
        }
        Ok(())
    }
}
