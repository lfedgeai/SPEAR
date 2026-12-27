//! Explicit KV configuration and shared authority / 显式 KV 配置与共享权威存储。
use spear_next::storage::{create_kv_store_from_config, KvStore, KvStoreConfig};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let memory: Arc<dyn KvStore> =
        Arc::from(create_kv_store_from_config(&KvStoreConfig::memory()).await?);
    // Inject clones of this Arc into repositories, not independently opened stores.
    // 向仓储注入此 Arc 的克隆，而不是分别打开存储。
    round_trip(memory.clone()).await?;
    assert_eq!(memory.count().await?, 1);

    // Unknown options fail instead of silently pretending to configure memory.
    // 未知参数直接失败，不假装已配置内存后端。
    let invalid = KvStoreConfig::memory().with_param("max_cache_size_mb", "64");
    assert!(create_kv_store_from_config(&invalid).await.is_err());

    #[cfg(feature = "rocksdb")]
    {
        // Temporary storage keeps the runnable example away from user databases.
        // 临时目录确保可运行示例不接触用户数据库。
        let dir = tempfile::tempdir()?;
        let config = KvStoreConfig::rocksdb(dir.path().to_string_lossy())
            .with_param("max_cache_size_mb", "2");
        let store: Arc<dyn KvStore> = Arc::from(create_kv_store_from_config(&config).await?);
        round_trip(store.clone()).await?;
        store.sync().await?;
        drop(store);
        let reopened = create_kv_store_from_config(&config).await?;
        assert_eq!(
            reopened.get(&"example:key".into()).await?,
            Some(b"a\0b\n".to_vec())
        );
    }
    println!("KV configuration verified / KV 配置验证通过");
    Ok(())
}

async fn round_trip(store: Arc<dyn KvStore>) -> Result<(), Box<dyn std::error::Error>> {
    let key = "example:key".to_string();
    let value = b"a\0b\n".to_vec();
    store.put(&key, &value).await?;
    assert_eq!(store.get(&key).await?, Some(value));
    Ok(())
}
