//! Key-value storage contract and backend exports.
//! 键值存储契约与后端导出。
use crate::config::base::StorageConfig;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;
use uuid::Uuid;

mod atomic;
mod config;
mod error;
mod factory;
pub use error::KvError;
mod memory;
mod paging;
#[cfg(feature = "rocksdb")]
mod rocksdb;
pub mod serialization;
pub use atomic::{AtomicWriteError, KvMutation};
pub use config::KvStoreConfig;
pub use factory::{create_kv_store_from_config, DefaultKvStoreFactory};
pub use memory::MemoryKvStore;
pub use paging::MAX_PAGE_SIZE;
#[cfg(feature = "rocksdb")]
pub use rocksdb::RocksDbKvStore;
#[cfg(all(test, feature = "rocksdb"))]
pub(crate) mod allocation_tests;
#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod contract_tests;
#[cfg(all(
    test,
    feature = "rocksdb",
    any(target_os = "macos", target_os = "linux")
))]
mod resource_tests;
#[cfg(test)]
mod tests;

/// Key type for KV operations / KV操作的键类型
pub type KvKey = String;

/// Value type for KV operations / KV操作的值类型
pub type KvValue = Vec<u8>;

/// Range query result / 范围查询结果
#[derive(Debug, Clone, PartialEq)]
pub struct KvPair {
    pub key: KvKey,
    pub value: KvValue,
}

/// Range query options / 范围查询选项
#[derive(Debug, Clone, Default)]
pub struct RangeOptions {
    /// Start key (inclusive) / 起始键（包含）
    pub start_key: Option<KvKey>,
    /// End key (exclusive) / 结束键（不包含）
    pub end_key: Option<KvKey>,
    /// Maximum number of results / 最大结果数量
    pub limit: Option<usize>,
    /// Reverse order / 逆序
    pub reverse: bool,
}

impl RangeOptions {
    /// Create a new range options / 创建新的范围选项
    pub fn new() -> Self {
        Self::default()
    }

    /// Set start key / 设置起始键
    pub fn start_key(mut self, key: impl Into<KvKey>) -> Self {
        self.start_key = Some(key.into());
        self
    }

    /// Set end key / 设置结束键
    pub fn end_key(mut self, key: impl Into<KvKey>) -> Self {
        self.end_key = Some(key.into());
        self
    }

    /// Set limit / 设置限制
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Set reverse order / 设置逆序
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }
}

/// KV storage trait for different backends / 不同后端的KV存储trait
#[async_trait]
pub trait KvStore: Send + Sync + Debug {
    /// Get a value by key / 根据键获取值
    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, KvError>;

    /// Put a key-value pair / 存储键值对
    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), KvError>;

    /// Synchronize prior writes; unsupported backends must not claim durability.
    /// 同步此前写入；不支持的后端不得声称已持久化。
    async fn sync(&self) -> Result<(), KvError> {
        Err(KvError::Unsupported("sync"))
    }

    /// Atomic mixed writes, durable before success except on volatile backends.
    /// 混合写入原子提交，除易失后端外成功前完成持久化。
    /// Cancellation does not stop native writes; callers must retain their domain lock.
    /// 取消等待不会停止底层写入；调用方必须继续持有领域锁。
    async fn apply_atomic(&self, _mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
        Err(AtomicWriteError::Rejected(
            "backend does not support atomic writes".into(),
        ))
    }

    /// Ordered page with an exclusive cursor; no snapshot across pages.
    /// 有序分页使用排他游标；不同页之间不提供快照保证。
    async fn scan_prefix_page(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
        reverse: bool,
    ) -> Result<Vec<KvPair>, KvError> {
        self.range(&paging::options(prefix, after, limit, reverse)?)
            .await
    }

    /// Delete a key / 删除键
    async fn delete(&self, key: &KvKey) -> Result<bool, KvError>;

    /// Check if a key exists / 检查键是否存在
    async fn exists(&self, key: &KvKey) -> Result<bool, KvError>;

    /// Get all keys with a prefix / 获取具有指定前缀的所有键
    async fn keys_with_prefix(&self, prefix: &str) -> Result<Vec<KvKey>, KvError>;

    /// Scan all key-value pairs with a prefix / 扫描具有指定前缀的所有键值对
    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<KvPair>, KvError>;

    /// Range query / 范围查询
    async fn range(&self, options: &RangeOptions) -> Result<Vec<KvPair>, KvError>;

    /// Get all key-value pairs / 获取所有键值对
    async fn all(&self) -> Result<Vec<KvPair>, KvError> {
        self.range(&RangeOptions::new()).await
    }

    /// Count total number of keys / 统计键的总数
    async fn count(&self) -> Result<usize, KvError>;

    /// Clear all data / 清空所有数据
    async fn clear(&self) -> Result<(), KvError>;

    /// Batch operations / 批量操作
    async fn batch_put(&self, pairs: &[KvPair]) -> Result<(), KvError> {
        for pair in pairs {
            self.put(&pair.key, &pair.value).await?;
        }
        Ok(())
    }

    /// Batch delete / 批量删除
    async fn batch_delete(&self, keys: &[KvKey]) -> Result<usize, KvError> {
        let mut deleted = 0;
        for key in keys {
            if self.delete(key).await? {
                deleted += 1;
            }
        }
        Ok(deleted)
    }
}
