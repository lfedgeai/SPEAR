//! Volatile ordered storage / 易失有序存储。
use super::*;
use std::sync::Arc;
use tokio::sync::RwLock;
/// In-memory KV store implementation / 内存KV存储实现
#[derive(Debug)]
pub struct MemoryKvStore {
    data: Arc<RwLock<BTreeMap<KvKey, KvValue>>>,
}

impl MemoryKvStore {
    /// Create a new memory KV store / 创建新的内存KV存储
    pub fn new() -> Self {
        Self {
            data: Arc::new(RwLock::new(BTreeMap::new())),
        }
    }
}

impl Default for MemoryKvStore {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl KvStore for MemoryKvStore {
    /// Explicitly volatile: synchronization has no disk guarantee / 显式易失存储：同步不提供磁盘保证。
    async fn sync(&self) -> Result<(), KvError> {
        Ok(())
    }

    async fn apply_atomic(&self, mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
        atomic::validate(mutations)?;
        let mut data = self.data.write().await;
        for mutation in mutations {
            match mutation {
                KvMutation::Put(key, value) => {
                    data.insert(key.clone(), value.clone());
                }
                KvMutation::Delete(key) => {
                    data.remove(key);
                }
            }
        }
        Ok(())
    }

    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, KvError> {
        let data = self.data.read().await;
        Ok(data.get(key).cloned())
    }

    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), KvError> {
        let mut data = self.data.write().await;
        data.insert(key.clone(), value.clone());
        Ok(())
    }

    async fn delete(&self, key: &KvKey) -> Result<bool, KvError> {
        let mut data = self.data.write().await;
        Ok(data.remove(key).is_some())
    }

    async fn exists(&self, key: &KvKey) -> Result<bool, KvError> {
        let data = self.data.read().await;
        Ok(data.contains_key(key))
    }

    async fn keys_with_prefix(&self, prefix: &str) -> Result<Vec<KvKey>, KvError> {
        let data = self.data.read().await;
        let keys: Vec<KvKey> = data
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect();
        Ok(keys)
    }

    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<KvPair>, KvError> {
        let data = self.data.read().await;
        let pairs: Vec<KvPair> = data
            .iter()
            .filter(|(key, _)| key.starts_with(prefix))
            .map(|(key, value)| KvPair {
                key: key.clone(),
                value: value.clone(),
            })
            .collect();
        Ok(pairs)
    }

    async fn range(&self, options: &RangeOptions) -> Result<Vec<KvPair>, KvError> {
        use std::ops::Bound::{Excluded, Included, Unbounded};
        if options.is_empty() {
            return Ok(Vec::new());
        }
        let data = self.data.read().await;
        let bounds = (
            options.start_key.as_deref().map_or(Unbounded, Included),
            options.end_key.as_deref().map_or(Unbounded, Excluded),
        );
        let range = data.range::<str, _>(bounds);
        let iter: Box<dyn Iterator<Item = (&String, &Vec<u8>)> + Send> = if options.reverse {
            Box::new(range.rev())
        } else {
            Box::new(range)
        };
        // Limit before cloning values, independent of database size.
        // 在克隆值之前限制数量，临时分配不随数据库大小增长。
        Ok(iter
            .take(options.limit.unwrap_or(usize::MAX))
            .map(|(key, value)| KvPair {
                key: key.clone(),
                value: value.clone(),
            })
            .collect())
    }

    async fn count(&self) -> Result<usize, KvError> {
        let data = self.data.read().await;
        Ok(data.len())
    }

    async fn clear(&self) -> Result<(), KvError> {
        let mut data = self.data.write().await;
        data.clear();
        Ok(())
    }
}
