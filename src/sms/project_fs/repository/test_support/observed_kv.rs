//! Real memory KV with observable calls and deterministic publication faults.
//! 真实内存 KV，加调用观测及确定性提交故障。
//! Test-only fault injection, excluded from normal builds.
//! 仅供测试注入故障，不进入正常构建。
use crate::storage::kv::{
    AtomicWriteError, KvKey, KvMutation, KvPair, KvStore, KvValue, MemoryKvStore, RangeOptions,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::sync::Notify;

#[derive(Debug, Default)]
pub(super) struct ObservedKv {
    pub inner: MemoryKvStore,
    pub node_reads: AtomicUsize,
    pub max_page: AtomicUsize,
    pub whole_scans: AtomicUsize,
    pub reject: AtomicBool,
    pub pause: AtomicBool,
    pub lose_ack: AtomicBool,
    pub fail_sync: AtomicBool,
    pub sync_calls: AtomicUsize,
    pub last_batch: std::sync::Mutex<Vec<KvMutation>>,
    pub entered: Notify,
    pub resume: Notify,
}

#[async_trait::async_trait]
impl KvStore for ObservedKv {
    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, crate::storage::kv::KvError> {
        if key.starts_with("project:fs:node:") {
            self.node_reads.fetch_add(1, Ordering::Relaxed);
        }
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
    async fn sync(&self) -> Result<(), crate::storage::kv::KvError> {
        self.sync_calls.fetch_add(1, Ordering::AcqRel);
        if self.fail_sync.load(Ordering::Acquire) {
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
        *self.last_batch.lock().unwrap() = mutations.to_vec();
        if self.lose_ack.swap(false, Ordering::AcqRel) {
            return Err(AtomicWriteError::Unknown(
                "Injected lost acknowledgement".into(),
            ));
        }
        Ok(())
    }
    async fn scan_prefix_page(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
        reverse: bool,
    ) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        if prefix.starts_with("project:fs:") {
            self.max_page.fetch_max(limit, Ordering::Relaxed);
        }
        self.inner
            .scan_prefix_page(prefix, after, limit, reverse)
            .await
    }
    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        if prefix.starts_with("project:fs:") {
            self.whole_scans.fetch_add(1, Ordering::Relaxed);
        }
        self.inner.scan_prefix(prefix).await
    }
    async fn keys_with_prefix(
        &self,
        prefix: &str,
    ) -> Result<Vec<KvKey>, crate::storage::kv::KvError> {
        if prefix.starts_with("project:fs:") {
            self.whole_scans.fetch_add(1, Ordering::Relaxed);
        }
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
}
