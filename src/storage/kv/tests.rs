//! Backend behavior regression tests / 后端行为回归测试。
use super::*;

#[tokio::test]
async fn test_memory_kv_basic_operations() {
    let store = MemoryKvStore::new();

    // Test put and get / 测试存储和获取
    let key = "test_key".to_string();
    let value = b"test_value".to_vec();

    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value.clone()));

    // Test exists / 测试存在性检查
    assert!(store.exists(&key).await.unwrap());
    assert!(!store.exists(&"nonexistent".to_string()).await.unwrap());

    // Test delete / 测试删除
    assert!(store.delete(&key).await.unwrap());
    assert!(!store.delete(&key).await.unwrap()); // Already deleted
    assert_eq!(store.get(&key).await.unwrap(), None);
}

#[tokio::test]
async fn test_memory_kv_range_operations() {
    let store = MemoryKvStore::new();

    // Insert test data / 插入测试数据
    let test_data = vec![
        ("key1", "value1"),
        ("key2", "value2"),
        ("key3", "value3"),
        ("prefix_a", "value_a"),
        ("prefix_b", "value_b"),
    ];

    for (key, value) in &test_data {
        store
            .put(&key.to_string(), &value.as_bytes().to_vec())
            .await
            .unwrap();
    }

    // Test range query / 测试范围查询
    let options = RangeOptions::new().start_key("key1").end_key("key3");
    let results = store.range(&options).await.unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].key, "key1");
    assert_eq!(results[1].key, "key2");

    // Test prefix query / 测试前缀查询
    let prefix_keys = store.keys_with_prefix("prefix_").await.unwrap();
    assert_eq!(prefix_keys.len(), 2);
    assert!(prefix_keys.contains(&"prefix_a".to_string()));
    assert!(prefix_keys.contains(&"prefix_b".to_string()));

    // Test count / 测试计数
    assert_eq!(store.count().await.unwrap(), 5);
}

#[tokio::test]
async fn test_memory_kv_scan_prefix() {
    let store = MemoryKvStore::new();

    // Insert test data with different prefixes / 插入不同前缀的测试数据
    store
        .put(&"node:1".to_string(), &b"node1_data".to_vec())
        .await
        .unwrap();
    store
        .put(&"node:2".to_string(), &b"node2_data".to_vec())
        .await
        .unwrap();
    store
        .put(&"resource:1".to_string(), &b"resource1_data".to_vec())
        .await
        .unwrap();
    store
        .put(&"resource:2".to_string(), &b"resource2_data".to_vec())
        .await
        .unwrap();
    store
        .put(&"other:1".to_string(), &b"other1_data".to_vec())
        .await
        .unwrap();

    // Test scan_prefix for "node:" / 测试扫描"node:"前缀
    let node_pairs = store.scan_prefix("node:").await.unwrap();
    assert_eq!(node_pairs.len(), 2);

    let mut node_keys: Vec<String> = node_pairs.iter().map(|p| p.key.clone()).collect();
    node_keys.sort();
    assert_eq!(node_keys, vec!["node:1", "node:2"]);

    // Test scan_prefix for "resource:" / 测试扫描"resource:"前缀
    let resource_pairs = store.scan_prefix("resource:").await.unwrap();
    assert_eq!(resource_pairs.len(), 2);

    let mut resource_keys: Vec<String> = resource_pairs.iter().map(|p| p.key.clone()).collect();
    resource_keys.sort();
    assert_eq!(resource_keys, vec!["resource:1", "resource:2"]);

    // Test scan_prefix for non-existent prefix / 测试不存在的前缀
    let empty_pairs = store.scan_prefix("nonexistent:").await.unwrap();
    assert_eq!(empty_pairs.len(), 0);

    // Test scan_prefix for empty prefix (should return all) / 测试空前缀（应返回所有）
    let all_pairs = store.scan_prefix("").await.unwrap();
    assert_eq!(all_pairs.len(), 5);
}

#[tokio::test]
async fn test_memory_kv_batch_operations() {
    let store = MemoryKvStore::new();

    // Test batch put / 测试批量存储
    let pairs = vec![
        KvPair {
            key: "batch1".to_string(),
            value: b"value1".to_vec(),
        },
        KvPair {
            key: "batch2".to_string(),
            value: b"value2".to_vec(),
        },
        KvPair {
            key: "batch3".to_string(),
            value: b"value3".to_vec(),
        },
    ];

    store.batch_put(&pairs).await.unwrap();
    assert_eq!(store.count().await.unwrap(), 3);

    // Test batch delete / 测试批量删除
    let keys = vec![
        "batch1".to_string(),
        "batch2".to_string(),
        "nonexistent".to_string(),
    ];
    let deleted = store.batch_delete(&keys).await.unwrap();
    assert_eq!(deleted, 2); // Only 2 keys existed
    assert_eq!(store.count().await.unwrap(), 1);
}

#[tokio::test]
async fn test_serialization_helpers() {
    // Import serialization functions directly to avoid namespace conflicts
    // 直接导入序列化函数以避免命名空间冲突
    use crate::storage::serialization::{
        deserialize, extract_uuid_from_node_key, node_key, resource_key, serialize,
    };

    // Create a simple test structure that implements serde traits
    // 创建一个实现 serde trait 的简单测试结构体
    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct TestNode {
        uuid: String,
        ip_address: String,
        port: u32,
    }

    let uuid = Uuid::new_v4();
    let uuid_str = uuid.to_string();
    let test_node = TestNode {
        uuid: uuid_str.clone(),
        ip_address: "192.168.1.100".to_string(),
        port: 8080,
    };

    // Test node serialization / 测试节点序列化
    let serialized = serialize(&test_node).unwrap();
    let deserialized: TestNode = deserialize(&serialized).unwrap();
    assert_eq!(deserialized.uuid, uuid_str);
    assert_eq!(deserialized.ip_address, test_node.ip_address);
    assert_eq!(deserialized.port, test_node.port);

    // Test key generation / 测试键生成
    let node_key = node_key(&uuid);
    assert_eq!(node_key, format!("node:{}", uuid));

    let resource_key = resource_key(&uuid);
    assert_eq!(resource_key, format!("resource:{}", uuid));

    // Test UUID extraction / 测试UUID提取
    let extracted_uuid = extract_uuid_from_node_key(&node_key).unwrap();
    assert_eq!(extracted_uuid, uuid);
}

#[tokio::test]
async fn test_range_options() {
    let options = RangeOptions::new()
        .start_key("start")
        .end_key("end")
        .limit(10)
        .reverse(true);

    assert_eq!(options.start_key, Some("start".to_string()));
    assert_eq!(options.end_key, Some("end".to_string()));
    assert_eq!(options.limit, Some(10));
    assert!(options.reverse);
}

#[tokio::test]
async fn test_kv_store_factory() {
    let store = create_kv_store_from_config(&KvStoreConfig::memory())
        .await
        .unwrap();

    // Test basic operation / 测试基本操作
    let key = "factory_test".to_string();
    let value = b"factory_value".to_vec();

    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value));
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn test_migrated_rocksdb_kv_basic_operations() {
    use tempfile::tempdir;

    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("test_db");

    let store = RocksDbKvStore::new(&db_path).unwrap();

    // Test put and get / 测试存储和获取
    let key = "test_key".to_string();
    let value = b"test_value".to_vec();

    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value.clone()));

    // Test exists / 测试存在性检查
    assert!(store.exists(&key).await.unwrap());
    assert!(!store.exists(&"nonexistent".to_string()).await.unwrap());

    // Test delete / 测试删除
    assert!(store.delete(&key).await.unwrap());
    assert!(!store.delete(&key).await.unwrap()); // Already deleted
    assert_eq!(store.get(&key).await.unwrap(), None);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn test_migrated_rocksdb_kv_range_operations() {
    use tempfile::tempdir;

    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().join("test_db_range");

    let store = RocksDbKvStore::new(&db_path).unwrap();

    // Insert test data / 插入测试数据
    let test_data = vec![
        ("key1", "value1"),
        ("key2", "value2"),
        ("key3", "value3"),
        ("prefix_a", "value_a"),
        ("prefix_b", "value_b"),
    ];

    for (key, value) in &test_data {
        store
            .put(&key.to_string(), &value.as_bytes().to_vec())
            .await
            .unwrap();
    }

    // Test range query / 测试范围查询
    let options = RangeOptions::new().start_key("key1").end_key("key3");
    let results = store.range(&options).await.unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].key, "key1");
    assert_eq!(results[1].key, "key2");

    // Test prefix query / 测试前缀查询
    let prefix_keys = store.keys_with_prefix("prefix_").await.unwrap();
    assert_eq!(prefix_keys.len(), 2);
    assert!(prefix_keys.contains(&"prefix_a".to_string()));
    assert!(prefix_keys.contains(&"prefix_b".to_string()));

    // Test count / 测试计数
    assert_eq!(store.count().await.unwrap(), 5);

    // Test clear / 测试清空
    store.clear().await.unwrap();
    assert_eq!(store.count().await.unwrap(), 0);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn test_migrated_rocksdb_kv_store_factory() {
    use tempfile::tempdir;

    let temp_dir = tempdir().unwrap();
    let db_path = temp_dir.path().to_string_lossy().to_string();

    let store = create_kv_store_from_config(&KvStoreConfig::rocksdb(db_path))
        .await
        .unwrap();

    // Test basic operation / 测试基本操作
    let key = "factory_test".to_string();
    let value = b"factory_value".to_vec();

    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value));
}

#[tokio::test]
async fn test_new_kv_store_factory() {
    let factory = DefaultKvStoreFactory::new();

    // Test memory store creation / 测试内存存储创建
    let config = KvStoreConfig::memory();
    let store = factory.create(&config).await.unwrap();

    // Basic operation test / 基本操作测试
    store
        .put(&"test_key".to_string(), &"test_value".as_bytes().to_vec())
        .await
        .unwrap();
    let value = store.get(&"test_key".to_string()).await.unwrap();
    assert_eq!(value, Some("test_value".as_bytes().to_vec()));
}

#[tokio::test]
async fn test_kv_store_config() {
    // Test memory config / 测试内存配置
    let memory_config = KvStoreConfig::memory();
    assert_eq!(memory_config.backend, "memory");
    assert!(memory_config.params.is_empty());

    // Test config with parameters / 测试带参数的配置
    let config_with_params = KvStoreConfig::memory()
        .with_param("cache_size", "1000")
        .with_param("timeout", "30");
    assert_eq!(
        config_with_params.get_param("cache_size"),
        Some(&"1000".to_string())
    );
    assert_eq!(
        config_with_params.get_param("timeout"),
        Some(&"30".to_string())
    );
    assert_eq!(config_with_params.get_param("nonexistent"), None);

    #[cfg(feature = "rocksdb")]
    {
        // Test rocksdb config / 测试rocksdb配置
        let rocksdb_config = KvStoreConfig::rocksdb("/tmp/test_db");
        assert_eq!(rocksdb_config.backend, "rocksdb");
        assert_eq!(
            rocksdb_config.get_param("path"),
            Some(&"/tmp/test_db".to_string())
        );
    }
}

#[tokio::test]
async fn test_factory_validation() {
    let factory = DefaultKvStoreFactory::new();

    // Test valid configs / 测试有效配置
    let memory_config = KvStoreConfig::memory();
    assert!(factory.validate_config(&memory_config).is_ok());

    #[cfg(feature = "rocksdb")]
    {
        let rocksdb_config = KvStoreConfig::rocksdb("/tmp/test_db");
        assert!(factory.validate_config(&rocksdb_config).is_ok());
    }

    // Test invalid config / 测试无效配置
    let invalid_config = KvStoreConfig {
        backend: "invalid_backend".to_string(),
        params: HashMap::new(),
    };
    assert!(factory.validate_config(&invalid_config).is_err());

    // Test supported backends / 测试支持的后端
    let backends = factory.supported_backends();
    assert!(backends.contains(&"memory".to_string()));
    #[cfg(feature = "rocksdb")]
    assert!(backends.contains(&"rocksdb".to_string()));
}

#[tokio::test]
async fn test_configured_factory() {
    // Test default factory / 测试默认工厂
    let factory = DefaultKvStoreFactory::new();
    let backends = factory.supported_backends();
    assert!(backends.contains(&"memory".to_string()));

    // Test creating store from config / 测试从配置创建存储
    let config = KvStoreConfig::memory();
    let store = create_kv_store_from_config(&config).await.unwrap();

    // Verify it works / 验证功能正常
    store
        .put(&"global_test".to_string(), &"value".as_bytes().to_vec())
        .await
        .unwrap();
    let value = store.get(&"global_test".to_string()).await.unwrap();
    assert_eq!(value, Some("value".as_bytes().to_vec()));
}

#[tokio::test]
async fn test_config_from_explicit_storage_settings() {
    // Service configuration is the sole source; Memory has no cache parameters.
    // 服务配置是唯一来源；Memory 不接受数据库缓存参数。
    let input = StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    };
    let config = KvStoreConfig::from_storage_config(&input);
    assert_eq!(config.backend, "memory");
    assert!(config.params.is_empty());

    // Create through the configured entry point / 通过配置化入口创建。
    let store = create_kv_store_from_config(&config).await.unwrap();
    store
        .put(&"env_test".to_string(), &"env_value".as_bytes().to_vec())
        .await
        .unwrap();
    let value = store.get(&"env_test".to_string()).await.unwrap();
    assert_eq!(value, Some("env_value".as_bytes().to_vec()));
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn test_rocksdb_kv_basic_operations() {
    use tempfile::TempDir;

    // Create temporary directory for RocksDB / 为RocksDB创建临时目录
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test_rocksdb");

    let store = RocksDbKvStore::new(&db_path).unwrap();

    // Test basic operations / 测试基本操作
    let key = "test_key".to_string();
    let value = b"test_value".to_vec();

    // Test put and get / 测试存储和获取
    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value.clone()));

    // Test exists / 测试存在性检查
    assert!(store.exists(&key).await.unwrap());
    assert!(!store.exists(&"non_existent".to_string()).await.unwrap());

    // Test delete / 测试删除
    assert!(store.delete(&key).await.unwrap());
    assert!(!store.exists(&key).await.unwrap());
    assert!(!store.delete(&key).await.unwrap()); // Second delete should return false

    // Test count / 测试计数
    assert_eq!(store.count().await.unwrap(), 0);

    store
        .put(&"key1".to_string(), &b"value1".to_vec())
        .await
        .unwrap();
    store
        .put(&"key2".to_string(), &b"value2".to_vec())
        .await
        .unwrap();
    assert_eq!(store.count().await.unwrap(), 2);

    // Test clear / 测试清空
    store.clear().await.unwrap();
    assert_eq!(store.count().await.unwrap(), 0);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn test_rocksdb_kv_range_operations() {
    use tempfile::TempDir;

    // Create temporary directory for RocksDB / 为RocksDB创建临时目录
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test_rocksdb_range");

    let store = RocksDbKvStore::new(&db_path).unwrap();

    // Insert test data / 插入测试数据
    let test_data = vec![
        ("prefix_a", "value_a"),
        ("prefix_b", "value_b"),
        ("prefix_c", "value_c"),
        ("other_x", "value_x"),
        ("other_y", "value_y"),
    ];

    for (key, value) in &test_data {
        store
            .put(&key.to_string(), &value.as_bytes().to_vec())
            .await
            .unwrap();
    }

    // Test keys_with_prefix / 测试前缀键查询
    let prefix_keys = store.keys_with_prefix("prefix_").await.unwrap();
    assert_eq!(prefix_keys.len(), 3);
    assert!(prefix_keys.contains(&"prefix_a".to_string()));
    assert!(prefix_keys.contains(&"prefix_b".to_string()));
    assert!(prefix_keys.contains(&"prefix_c".to_string()));

    // Test scan_prefix / 测试前缀扫描
    let prefix_pairs = store.scan_prefix("other_").await.unwrap();
    assert_eq!(prefix_pairs.len(), 2);

    // Test range operations / 测试范围操作
    let range_options = RangeOptions::new()
        .start_key("prefix_a")
        .end_key("prefix_z")
        .limit(2);
    let range_pairs = store.range(&range_options).await.unwrap();
    assert_eq!(range_pairs.len(), 2);

    // Test reverse range / 测试反向范围
    let reverse_options = RangeOptions::new()
        .start_key("prefix_a")
        .end_key("prefix_z")
        .reverse(true)
        .limit(1);
    let reverse_pairs = store.range(&reverse_options).await.unwrap();
    assert_eq!(reverse_pairs.len(), 1);
    assert_eq!(reverse_pairs[0].key, "prefix_c");
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn test_rocksdb_kv_store_factory() {
    use tempfile::TempDir;

    // Create temporary directory for RocksDB / 为RocksDB创建临时目录
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test_factory_rocksdb");

    let factory = DefaultKvStoreFactory::new();
    let config = KvStoreConfig::rocksdb(db_path.to_str().unwrap());

    // Test factory creation / 测试工厂创建
    let store = factory.create(&config).await.unwrap();

    // Test basic operation through factory-created store / 通过工厂创建的存储测试基本操作
    let key = "factory_test_key".to_string();
    let value = b"factory_test_value".to_vec();

    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value));

    // Test that rocksdb is in supported backends / 测试rocksdb在支持的后端中
    let backends = factory.supported_backends();
    assert!(backends.contains(&"rocksdb".to_string()));

    // Test config validation / 测试配置验证
    assert!(factory.validate_config(&config).is_ok());

    // Test invalid config (missing path) / 测试无效配置（缺少路径）
    let invalid_config = KvStoreConfig {
        backend: "rocksdb".to_string(),
        params: HashMap::new(),
    };
    assert!(factory.validate_config(&invalid_config).is_err());
}

#[tokio::test]
async fn test_volatile_memory_kv_basic_operations() {
    let store = MemoryKvStore::new();

    // Test put and get / 测试存储和获取
    let key = "test_key".to_string();
    let value = b"test_value".to_vec();

    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value.clone()));

    // Test exists / 测试存在性检查
    assert!(store.exists(&key).await.unwrap());
    assert!(!store.exists(&"non_existent".to_string()).await.unwrap());

    // Test delete / 测试删除
    assert!(store.delete(&key).await.unwrap());
    assert!(!store.exists(&key).await.unwrap());
    assert!(!store.delete(&key).await.unwrap()); // Second delete should return false
}

#[tokio::test]
async fn test_volatile_memory_kv_range_operations() {
    let store = MemoryKvStore::new();

    // Insert test data / 插入测试数据
    let pairs = vec![
        ("key1".to_string(), b"value1".to_vec()),
        ("key2".to_string(), b"value2".to_vec()),
        ("key3".to_string(), b"value3".to_vec()),
        ("key5".to_string(), b"value5".to_vec()),
    ];

    for (key, value) in &pairs {
        store.put(key, value).await.unwrap();
    }

    // Test range with start and end key / 测试带起始和结束键的范围查询
    let options = RangeOptions::new().start_key("key2").end_key("key4");
    let result = store.range(&options).await.unwrap();
    assert_eq!(result.len(), 2); // key2, key3
    assert_eq!(result[0].key, "key2");
    assert_eq!(result[1].key, "key3");

    // Test range with limit / 测试带限制的范围查询
    let options = RangeOptions::new().limit(2);
    let result = store.range(&options).await.unwrap();
    assert_eq!(result.len(), 2);

    // Test reverse range / 测试逆序范围查询
    let options = RangeOptions::new().reverse(true);
    let result = store.range(&options).await.unwrap();
    assert_eq!(result.len(), 4);
    assert_eq!(result[0].key, "key5"); // Should be in reverse order

    // Test prefix operations / 测试前缀操作
    let prefix_keys = store.keys_with_prefix("key").await.unwrap();
    assert_eq!(prefix_keys.len(), 4);

    let prefix_pairs = store.scan_prefix("key").await.unwrap();
    assert_eq!(prefix_pairs.len(), 4);

    // Test count / 测试计数
    let count = store.count().await.unwrap();
    assert_eq!(count, 4);

    // Test clear / 测试清空
    store.clear().await.unwrap();
    let count_after_clear = store.count().await.unwrap();
    assert_eq!(count_after_clear, 0);
}

#[tokio::test]
async fn test_volatile_memory_kv_store_factory() {
    let factory = DefaultKvStoreFactory::new();
    let config = KvStoreConfig::memory();

    // Test factory creation / 测试工厂创建
    let store = factory.create(&config).await.unwrap();

    // Test basic operation through factory-created store / 通过工厂创建的存储测试基本操作
    let key = "factory_test_key".to_string();
    let value = b"factory_test_value".to_vec();

    store.put(&key, &value).await.unwrap();
    let retrieved = store.get(&key).await.unwrap();
    assert_eq!(retrieved, Some(value));

    // Test that memory is in supported backends / 测试memory在支持的后端中
    let backends = factory.supported_backends();
    assert!(backends.contains(&"memory".to_string()));

    // Test config validation / 测试配置验证
    assert!(factory.validate_config(&config).is_ok());
}
