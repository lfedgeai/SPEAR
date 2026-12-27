//! The sole configured backend factory / 唯一的配置化后端工厂。
use super::*;
/// Default KV store factory implementation / 默认KV存储工厂实现
#[derive(Debug, Default)]
pub struct DefaultKvStoreFactory;

impl DefaultKvStoreFactory {
    /// Create a new factory instance / 创建新的工厂实例
    pub fn new() -> Self {
        Self
    }
    /// Open an explicitly configured backend / 打开显式配置的后端。
    pub async fn create(&self, config: &KvStoreConfig) -> Result<Box<dyn KvStore>, KvError> {
        self.validate_config(config)?;

        match config.backend.as_str() {
            "memory" => Ok(Box::new(MemoryKvStore::new())),
            #[cfg(feature = "rocksdb")]
            "rocksdb" => {
                let path = config.get_param("path").ok_or_else(|| {
                    KvError::Configuration("RocksDB backend requires 'path' parameter".to_string())
                })?;
                let store = RocksDbKvStore::with_cache(path, config.cache_bytes()?)?;
                Ok(Box::new(store))
            }
            _ => Err(KvError::Configuration(format!(
                "Unsupported backend: {}",
                config.backend
            ))),
        }
    }

    /// List compiled backends without global state / 无全局状态地列出已编译后端。
    pub fn supported_backends(&self) -> Vec<String> {
        #[cfg(feature = "rocksdb")]
        return vec!["memory".into(), "rocksdb".into()];
        #[cfg(not(feature = "rocksdb"))]
        vec!["memory".into()]
    }

    /// Reject unsupported backends and ineffective options / 拒绝不支持的后端与无效选项。
    pub fn validate_config(&self, config: &KvStoreConfig) -> Result<(), KvError> {
        config.cache_bytes()?;
        if !self.supported_backends().contains(&config.backend) {
            return Err(KvError::Configuration(format!(
                "Unsupported backend: {}. Supported backends: {:?}",
                config.backend,
                self.supported_backends()
            )));
        }

        for key in config.params.keys() {
            if config.backend == "memory" || !matches!(key.as_str(), "path" | "max_cache_size_mb") {
                return Err(KvError::InvalidArgument(format!(
                    "Unsupported {} parameter: {key}",
                    config.backend
                )));
            }
        }
        if config.backend == "rocksdb"
            && config
                .get_param("path")
                .is_none_or(|path| path.trim().is_empty())
        {
            return Err(KvError::InvalidArgument(
                "RocksDB backend requires a non-empty 'path' parameter".into(),
            ));
        }

        Ok(())
    }
}

/// Create a store without process-global configuration / 创建存储，不使用进程全局配置。
pub async fn create_kv_store_from_config(
    config: &KvStoreConfig,
) -> Result<Box<dyn KvStore>, KvError> {
    DefaultKvStoreFactory.create(config).await
}
