//! Tests for shared spearlet service graph
//! 共享 spearlet 服务图测试

use std::sync::Arc;

use crate::config::base::ServerConfig;
use crate::proto::spearlet::{object_service_server::ObjectService, PutObjectRequest};
use crate::spearlet::config::{SpearletConfig, StorageConfig};
use crate::spearlet::shared_services::SpearletSharedServices;
use tonic::Request;

/// Create test configuration / 创建测试配置
fn create_test_config() -> Arc<SpearletConfig> {
    Arc::new(SpearletConfig {
        grpc: ServerConfig {
            addr: "127.0.0.1:50072".parse().expect("parse test gRPC addr"),
            ..Default::default()
        },
        storage: StorageConfig {
            backend: "memory".to_string(),
            data_dir: "/tmp/test-shared-services".to_string(),
            max_cache_size_mb: 100,
            max_object_size: 1024 * 1024,
        },
        ..Default::default()
    })
}

#[test]
fn shared_services_derive_object_kv_config_from_storage_settings() {
    let mut config = (*create_test_config()).clone();
    config.storage.backend = "rocksdb".to_string();
    config.storage.data_dir = "/tmp/shared-services-rocksdb".to_string();
    config.storage.max_cache_size_mb = 256;

    let kv_config = SpearletSharedServices::test_object_kv_config(&config);

    assert_eq!(kv_config.backend, "rocksdb");
    assert_eq!(
        kv_config.get_param("path").map(String::as_str),
        Some("/tmp/shared-services-rocksdb")
    );
    assert_eq!(
        kv_config.get_param("max_cache_size_mb").map(String::as_str),
        Some("256")
    );
    assert_eq!(kv_config.params.len(), 2);
}

#[tokio::test]
async fn shared_services_reuse_execution_manager_across_function_snapshots() {
    let shared = SpearletSharedServices::new(create_test_config(), None)
        .await
        .expect("create shared services");

    let function_service_a = shared.function_service();
    let function_service_b = shared.function_service();

    assert!(Arc::ptr_eq(
        &function_service_a.get_execution_manager(),
        &function_service_b.get_execution_manager()
    ));
}

#[tokio::test]
async fn health_service_observes_shared_object_state() {
    let shared = SpearletSharedServices::new(create_test_config(), None)
        .await
        .expect("create shared services");
    let object_service = shared.object_service();
    let health_service = shared.health_service();

    object_service
        .put_object(Request::new(PutObjectRequest {
            key: "shared-key".to_string(),
            value: b"shared-value".to_vec(),
            metadata: std::collections::HashMap::new(),
            overwrite: false,
        }))
        .await
        .expect("put test object");

    let health = health_service.get_health_status().await;
    assert_eq!(health.object_count, 1);
    assert!(health.total_object_size > 0);
}
