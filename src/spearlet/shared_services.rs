//! Shared spearlet service graph
//! spearlet 共享服务图

use std::sync::Arc;

use tonic::transport::Channel;

use crate::spearlet::config::SpearletConfig;
use crate::spearlet::function_service::FunctionServiceImpl;
use crate::spearlet::grpc_server::HealthService;
use crate::spearlet::instance_service::InstanceServiceImpl;
use crate::spearlet::object_service::ObjectServiceImpl;
use crate::storage::{create_kv_store_from_config, KvStore, KvStoreConfig};

/// Shared spearlet runtime-facing services created once per process /
/// 每个进程只创建一次并对外复用的 spearlet 运行时服务集合
#[derive(Clone)]
pub struct SpearletSharedServices {
    config: Arc<SpearletConfig>,
    object_service: ObjectServiceImpl,
    function_service: FunctionServiceImpl,
    instance_service: InstanceServiceImpl,
}

impl SpearletSharedServices {
    /// Build the object-store KV config from spearlet storage settings /
    /// 基于 spearlet 存储配置构建对象存储的 KV 配置
    fn object_kv_config(config: &SpearletConfig) -> KvStoreConfig {
        if config.storage.backend == "memory" {
            return KvStoreConfig::memory();
        }
        let mut params = std::collections::HashMap::new();
        if config.storage.backend != "memory" {
            params.insert("path".to_string(), config.storage.data_dir.clone());
        }
        params.insert(
            "max_cache_size_mb".to_string(),
            config.storage.max_cache_size_mb.to_string(),
        );
        KvStoreConfig {
            backend: config.storage.backend.clone(),
            params,
        }
    }

    /// Create the shared object KV store from explicit storage configuration /
    /// 根据显式存储配置创建共享对象 KV 存储
    async fn create_object_kv_store(
        config: &SpearletConfig,
    ) -> Result<Arc<dyn KvStore>, Box<dyn std::error::Error + Send + Sync>> {
        let kv_config = Self::object_kv_config(config);
        let kv_store = create_kv_store_from_config(&kv_config).await?;
        Ok(Arc::from(kv_store))
    }

    /// Create one shared spearlet service graph /
    /// 创建一份共享的 spearlet 服务图
    pub async fn new(
        config: Arc<SpearletConfig>,
        sms_channel: Option<Channel>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let object_kv_store = Self::create_object_kv_store(&config).await?;
        let object_service =
            ObjectServiceImpl::new(object_kv_store, config.storage.max_object_size);
        let function_service = FunctionServiceImpl::new(config.clone(), sms_channel).await?;
        let instance_service = InstanceServiceImpl::new(function_service.clone());

        Ok(Self {
            config,
            object_service,
            function_service,
            instance_service,
        })
    }

    /// Get shared configuration snapshot /
    /// 获取共享配置快照
    pub fn config(&self) -> Arc<SpearletConfig> {
        self.config.clone()
    }

    /// Get shared object service snapshot /
    /// 获取共享对象服务快照
    pub fn object_service(&self) -> ObjectServiceImpl {
        self.object_service.clone()
    }

    /// Get shared function service snapshot /
    /// 获取共享函数服务快照
    pub fn function_service(&self) -> FunctionServiceImpl {
        self.function_service.clone()
    }

    /// Get shared instance service snapshot /
    /// 获取共享实例服务快照
    pub fn instance_service(&self) -> InstanceServiceImpl {
        self.instance_service.clone()
    }

    /// Build a health service over the same shared service graph /
    /// 基于同一份共享服务图构建健康检查服务
    pub fn health_service(&self) -> HealthService {
        HealthService::new(self.object_service(), self.function_service())
    }
}

#[cfg(test)]
impl SpearletSharedServices {
    /// Expose the derived object KV config to focused unit tests /
    /// 向定向单测暴露派生出的对象 KV 配置
    pub(crate) fn test_object_kv_config(config: &SpearletConfig) -> KvStoreConfig {
        Self::object_kv_config(config)
    }
}
