//! KV configuration / KV 配置。
use super::*;
/// KV storage configuration / KV存储配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KvStoreConfig {
    /// Storage backend type / 存储后端类型
    pub backend: String,
    /// Configuration parameters / 配置参数
    pub params: HashMap<String, String>,
}

impl KvStoreConfig {
    /// Create a new memory store config / 创建新的内存存储配置
    pub fn memory() -> Self {
        Self {
            backend: "memory".to_string(),
            params: HashMap::new(),
        }
    }

    /// Create a new RocksDB store config / 创建新的RocksDB存储配置
    #[cfg(feature = "rocksdb")]
    pub fn rocksdb<P: AsRef<str>>(path: P) -> Self {
        let mut params = HashMap::new();
        params.insert("path".to_string(), path.as_ref().to_string());
        Self {
            backend: "rocksdb".to_string(),
            params,
        }
    }

    /// Add a configuration parameter / 添加配置参数
    pub fn with_param<K: Into<String>, V: Into<String>>(mut self, key: K, value: V) -> Self {
        self.params.insert(key.into(), value.into());
        self
    }

    /// Get a configuration parameter / 获取配置参数
    pub fn get_param(&self, key: &str) -> Option<&String> {
        self.params.get(key)
    }

    /// Per-database read cache, not a process RSS limit / 每个数据库的读缓存，并非进程 RSS 上限。
    pub(super) fn cache_bytes(&self) -> Result<usize, KvError> {
        let mb = self
            .get_param("max_cache_size_mb")
            .map_or(Ok(64usize), |value| value.parse::<usize>())
            .map_err(|_| KvError::InvalidArgument("Invalid KV max_cache_size_mb".into()))?;
        mb.checked_mul(1024 * 1024)
            .filter(|bytes| *bytes > 0)
            .ok_or_else(|| {
                KvError::InvalidArgument("KV cache size must be positive and fit usize".into())
            })
    }

    /// Convert from StorageConfig to KvStoreConfig / 从StorageConfig转换为KvStoreConfig
    pub fn from_storage_config(storage_config: &StorageConfig) -> Self {
        if storage_config.backend == "memory" {
            return Self::memory();
        }
        let mut params = HashMap::new();

        // Add data directory parameter / 添加数据目录参数
        params.insert("path".to_string(), storage_config.data_dir.clone());

        // Add max cache size parameter / 添加最大缓存大小参数
        params.insert(
            "max_cache_size_mb".to_string(),
            storage_config.max_cache_size_mb.to_string(),
        );

        Self {
            backend: storage_config.backend.clone(),
            params,
        }
    }
}

impl Default for KvStoreConfig {
    fn default() -> Self {
        Self::memory()
    }
}
