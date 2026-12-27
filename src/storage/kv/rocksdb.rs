//! Persistent RocksDB storage / RocksDB 持久化存储。
use super::*;
use ::rocksdb as native;
use std::sync::Arc;
/// RocksDB-based KV store implementation / 基于RocksDB的KV存储实现
#[cfg(feature = "rocksdb")]
#[derive(Debug)]
pub struct RocksDbKvStore {
    pub(super) db: Arc<native::DB>,
}

#[cfg(feature = "rocksdb")]
impl RocksDbKvStore {
    /// Create a new RocksDB store / 创建新的RocksDB存储
    pub fn new(path: impl AsRef<std::path::Path>) -> Result<Self, KvError> {
        Self::with_cache(path, 64 * 1024 * 1024)
    }

    /// Bound block cache and memtables separately / 分别限制块缓存与内存写表。
    pub(super) fn with_cache(
        path: impl AsRef<std::path::Path>,
        bytes: usize,
    ) -> Result<Self, KvError> {
        validate_directory(path.as_ref())?;
        let mut table = native::BlockBasedOptions::default();
        table.set_block_cache(&native::Cache::new_lru_cache(bytes));
        table.set_cache_index_and_filter_blocks(true);
        let mut options = native::Options::default();
        options.create_if_missing(true);
        options.set_block_based_table_factory(&table);
        options.set_write_buffer_size(16 * 1024 * 1024);
        options.set_max_write_buffer_number(2);
        let db = native::DB::open(&options, path)
            .map_err(|e| KvError::backend("RocksDB open error", e))?;

        Ok(Self { db: Arc::new(db) })
    }
}

/// Never initialize over an unknown layout; existing RocksDB validates its own manifest.
/// 不在未知布局上初始化；已有 RocksDB 由其自身验证 manifest。
fn validate_directory(path: &std::path::Path) -> Result<(), KvError> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(KvError::backend("Cannot inspect database directory", error)),
    };
    if path.join("CURRENT").is_file() {
        return Ok(());
    }
    if let Some(entry) = entries.into_iter().next() {
        entry.map_err(|error| KvError::backend("Cannot inspect database directory", error))?;
        return Err(KvError::InvalidArgument(format!(
            "Refusing to initialize RocksDB in non-empty directory {}; use a new empty path and retain the old data for explicit migration",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(feature = "rocksdb")]
#[async_trait]
impl KvStore for RocksDbKvStore {
    async fn sync(&self) -> Result<(), KvError> {
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || {
            db.flush_wal(true)
                .map_err(|e| KvError::backend("RocksDB sync error", e))
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn apply_atomic(&self, mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
        atomic::validate(mutations)?;
        let mut batch = native::WriteBatch::default();
        for mutation in mutations {
            match mutation {
                KvMutation::Put(key, value) => batch.put(key.as_bytes(), value),
                KvMutation::Delete(key) => batch.delete(key.as_bytes()),
            }
        }
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || {
            let mut options = native::WriteOptions::default();
            options.set_sync(true);
            db.write_opt(batch, &options)
                .map_err(|error| AtomicWriteError::Unknown(error.to_string()))
        })
        .await
        .map_err(|error| AtomicWriteError::Unknown(error.to_string()))?
    }

    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, KvError> {
        let db = self.db.clone();
        let key = key.clone();

        tokio::task::spawn_blocking(move || {
            db.get(key.as_bytes())
                .map_err(|e| KvError::backend("RocksDB get error", e))
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), KvError> {
        let db = self.db.clone();
        let key = key.clone();
        let value = value.clone();

        tokio::task::spawn_blocking(move || {
            db.put(key.as_bytes(), &value)
                .map_err(|e| KvError::backend("RocksDB put error", e))
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn delete(&self, key: &KvKey) -> Result<bool, KvError> {
        let db = self.db.clone();
        let key = key.clone();

        tokio::task::spawn_blocking(move || {
            let existed = db
                .get(key.as_bytes())
                .map_err(|e| KvError::backend("RocksDB get error", e))?
                .is_some();

            db.delete(key.as_bytes())
                .map_err(|e| KvError::backend("RocksDB delete error", e))?;

            Ok(existed)
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn exists(&self, key: &KvKey) -> Result<bool, KvError> {
        let db = self.db.clone();
        let key = key.clone();

        tokio::task::spawn_blocking(move || {
            db.get(key.as_bytes())
                .map(|opt| opt.is_some())
                .map_err(|e| KvError::backend("RocksDB get error", e))
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn keys_with_prefix(&self, prefix: &str) -> Result<Vec<KvKey>, KvError> {
        let db = self.db.clone();
        let prefix = prefix.to_string();

        tokio::task::spawn_blocking(move || {
            let mut keys = Vec::new();
            let iter = db.prefix_iterator(prefix.as_bytes());

            for item in iter {
                match item {
                    Ok((key, _)) => {
                        if let Ok(key_str) = String::from_utf8(key.to_vec()) {
                            if key_str.starts_with(&prefix) {
                                keys.push(key_str);
                            } else {
                                break; // Ordered prefix iterator / 有序前缀迭代器
                            }
                        }
                    }
                    Err(e) => return Err(KvError::backend("RocksDB iterator error", e)),
                }
            }

            Ok(keys)
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<KvPair>, KvError> {
        let db = self.db.clone();
        let prefix = prefix.to_string();

        tokio::task::spawn_blocking(move || {
            let mut pairs = Vec::new();
            let iter = db.prefix_iterator(prefix.as_bytes());

            for item in iter {
                match item {
                    Ok((key, value)) => {
                        if let Ok(key_str) = String::from_utf8(key.to_vec()) {
                            if key_str.starts_with(&prefix) {
                                pairs.push(KvPair {
                                    key: key_str,
                                    value: value.to_vec(),
                                });
                            } else {
                                break; // RocksDB prefix iterator is ordered
                            }
                        }
                    }
                    Err(e) => return Err(KvError::backend("RocksDB iterator error", e)),
                }
            }

            Ok(pairs)
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn range(&self, options: &RangeOptions) -> Result<Vec<KvPair>, KvError> {
        if options.is_empty() {
            return Ok(Vec::new());
        }
        let db = self.db.clone();
        let options = options.clone();

        tokio::task::spawn_blocking(move || {
            let mut pairs = Vec::new();

            let iter = if options.reverse {
                // Reverse from the upper bound, excluding it below / 从上界逆序，随后排除上界本身。
                if let Some(end_key) = &options.end_key {
                    db.iterator(native::IteratorMode::From(
                        end_key.as_bytes(),
                        native::Direction::Reverse,
                    ))
                } else {
                    db.iterator(native::IteratorMode::End)
                }
            } else {
                // Forward from the inclusive lower bound / 从包含式下界正序遍历。
                if let Some(start_key) = &options.start_key {
                    db.iterator(native::IteratorMode::From(
                        start_key.as_bytes(),
                        native::Direction::Forward,
                    ))
                } else {
                    db.iterator(native::IteratorMode::Start)
                }
            };

            for item in iter {
                match item {
                    Ok((key, value)) => {
                        let key_str = String::from_utf8(key.to_vec())
                            .map_err(|e| KvError::codec("Invalid UTF-8 key", e))?;

                        // Preserve [start, end) in both directions / 两个方向都保持 [start, end)。
                        if options.reverse {
                            if options.end_key.as_ref().is_some_and(|end| key_str >= *end) {
                                continue;
                            }
                            if let Some(start_key) = &options.start_key {
                                if key_str < *start_key {
                                    break;
                                }
                            }
                        } else {
                            if let Some(end_key) = &options.end_key {
                                if key_str >= *end_key {
                                    break;
                                }
                            }
                        }

                        pairs.push(KvPair {
                            key: key_str,
                            value: value.to_vec(),
                        });

                        // Stop before fetching another item / 在读取下一项前停止。
                        if let Some(limit) = options.limit {
                            if pairs.len() >= limit {
                                break;
                            }
                        }
                    }
                    Err(e) => return Err(KvError::backend("RocksDB iterator error", e)),
                }
            }

            Ok(pairs)
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn count(&self) -> Result<usize, KvError> {
        let db = self.db.clone();

        tokio::task::spawn_blocking(move || {
            let mut count = 0;
            let iter = db.iterator(native::IteratorMode::Start);

            for item in iter {
                match item {
                    Ok(_) => count += 1,
                    Err(e) => return Err(KvError::backend("RocksDB iterator error", e)),
                }
            }

            Ok(count)
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }

    async fn clear(&self) -> Result<(), KvError> {
        let db = self.db.clone();

        tokio::task::spawn_blocking(move || {
            // RocksDB has no direct clear operation; delete each key.
            // RocksDB 无直接清空操作，逐键删除。
            let mut keys_to_delete = Vec::new();
            let iter = db.iterator(native::IteratorMode::Start);

            for item in iter {
                match item {
                    Ok((key, _)) => keys_to_delete.push(key.to_vec()),
                    Err(e) => return Err(KvError::backend("RocksDB iterator error", e)),
                }
            }

            for key in keys_to_delete {
                db.delete(&key)
                    .map_err(|e| KvError::backend("RocksDB delete error", e))?;
            }

            Ok(())
        })
        .await
        .map_err(|e| KvError::backend("Task join error", e))?
    }
}
