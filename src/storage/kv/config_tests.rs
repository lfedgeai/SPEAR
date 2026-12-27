//! Configuration rejection and existing-data preservation / 配置拒绝与已有数据保护。
use super::*;

#[tokio::test]
async fn removed_backends_and_ineffective_options_are_rejected() {
    for backend in ["sled", "evmap", "unknown"] {
        let config = KvStoreConfig {
            backend: backend.into(),
            params: HashMap::new(),
        };
        assert!(create_kv_store_from_config(&config).await.is_err());
    }
    for key in ["pool_size", "compression_enabled", "timeout", "path"] {
        assert!(
            create_kv_store_from_config(&KvStoreConfig::memory().with_param(key, "1"))
                .await
                .is_err()
        );
    }
    assert!(toml::from_str::<crate::config::base::StorageConfig>(
        "backend = \"memory\"\ndata_dir = \"unused\"\nmax_cache_size_mb = 64\ncompression_enabled = true\n"
    ).is_err());
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn rocksdb_refuses_legacy_directory_without_modifying_it() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("conf");
    std::fs::write(&file, b"legacy\0sled\n").unwrap();
    let config = KvStoreConfig::rocksdb(root.path().to_str().unwrap());
    assert!(create_kv_store_from_config(&config).await.is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"legacy\0sled\n");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    assert!(!root.path().join("CURRENT").exists());
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn rocksdb_factory_validates_before_creating_and_reopens_commits() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("db");
    let config =
        KvStoreConfig::rocksdb(path.to_str().unwrap()).with_param("max_cache_size_mb", "2");
    for (name, value) in [
        ("pool_size", "2"),
        ("compression_enabled", "true"),
        ("max_cache_size_mb", "0"),
    ] {
        assert!(
            create_kv_store_from_config(&config.clone().with_param(name, value))
                .await
                .is_err()
        );
        assert!(!path.exists());
    }
    let store = create_kv_store_from_config(&config).await.unwrap();
    store
        .apply_atomic(&[KvMutation::Put("key".into(), b"a\0b\n".to_vec())])
        .await
        .unwrap();
    drop(store);
    let reopened = create_kv_store_from_config(&config).await.unwrap();
    assert_eq!(
        reopened.get(&"key".into()).await.unwrap(),
        Some(b"a\0b\n".to_vec())
    );
}
