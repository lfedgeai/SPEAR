//! Shared backend contracts, including resource bounds / 共享后端契约，包含资源边界。
use super::*;

async fn page_contract(store: &dyn KvStore) {
    for key in ["outside", "p:", "p:\0", "p:a", "p:b", "p:c", "q:"] {
        store
            .put(&key.into(), &key.as_bytes().to_vec())
            .await
            .unwrap();
    }
    for reverse in [false, true] {
        let mut keys = Vec::new();
        let mut cursor = None;
        loop {
            let page = store
                .scan_prefix_page("p:", cursor.as_deref(), 2, reverse)
                .await
                .unwrap();
            if page.is_empty() {
                break;
            }
            for item in &page {
                assert_eq!(item.value, item.key.as_bytes());
            }
            cursor = page.last().map(|item| item.key.clone());
            keys.extend(page.into_iter().map(|item| item.key));
        }
        let mut expected = vec!["p:", "p:\0", "p:a", "p:b", "p:c"];
        if reverse {
            expected.reverse();
        }
        assert_eq!(keys, expected);
        assert!(store
            .scan_prefix_page("p:", None, 0, reverse)
            .await
            .unwrap()
            .is_empty());
        let range = RangeOptions::new()
            .start_key("p:a")
            .end_key("p:c")
            .limit(1)
            .reverse(reverse);
        let page = store.range(&range).await.unwrap();
        assert_eq!(page[0].key, if reverse { "p:b" } else { "p:a" });
        assert!(store
            .range(&RangeOptions::new().start_key("z").end_key("a"))
            .await
            .unwrap()
            .is_empty());
    }
    assert!(store
        .scan_prefix_page("p:", Some("q:"), 2, false)
        .await
        .is_err());
    assert!(store.scan_prefix_page("", None, 1025, false).await.is_err());
}

async fn atomic_contract(store: &dyn KvStore) {
    store.put(&"old".into(), &b"old".to_vec()).await.unwrap();
    store
        .apply_atomic(&[
            KvMutation::Delete("old".into()),
            KvMutation::Put("new".into(), b"first".to_vec()),
            KvMutation::Delete("new".into()),
            KvMutation::Put("new".into(), b"last".to_vec()),
        ])
        .await
        .unwrap();
    assert_eq!(store.get(&"old".into()).await.unwrap(), None);
    assert_eq!(
        store.get(&"new".into()).await.unwrap(),
        Some(b"last".to_vec())
    );
    let excessive = vec![KvMutation::Delete("new".into()); 1025];
    assert!(matches!(
        store.apply_atomic(&excessive).await,
        Err(AtomicWriteError::Rejected(_))
    ));
    assert_eq!(
        store.get(&"new".into()).await.unwrap(),
        Some(b"last".to_vec())
    );
    store.apply_atomic(&[]).await.unwrap();
}

#[tokio::test]
async fn memory_page_and_atomic_contract() {
    let store = MemoryKvStore::new();
    page_contract(&store).await;
    atomic_contract(&store).await;
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn migrated_rocksdb_page_atomic_and_reopen_contract() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = RocksDbKvStore::new(dir.path()).unwrap();
        page_contract(&store).await;
        atomic_contract(&store).await;
    }
    let reopened = RocksDbKvStore::new(dir.path()).unwrap();
    assert_eq!(
        reopened.get(&"new".into()).await.unwrap(),
        Some(b"last".to_vec())
    );
    assert_eq!(reopened.get(&"old".into()).await.unwrap(), None);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn rocksdb_page_atomic_and_reopen_contract() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = RocksDbKvStore::new(dir.path()).unwrap();
        page_contract(&store).await;
        atomic_contract(&store).await;
    }
    let reopened = RocksDbKvStore::new(dir.path()).unwrap();
    assert_eq!(
        reopened.get(&"new".into()).await.unwrap(),
        Some(b"last".to_vec())
    );
    assert_eq!(reopened.get(&"old".into()).await.unwrap(), None);
}

#[tokio::test]
async fn unicode_prefix_and_deleted_cursor() {
    let store = MemoryKvStore::new();
    for key in [
        "\u{d7ff}",
        "\u{d7ff}a",
        "\u{e000}",
        "\u{10ffff}",
        "\u{10ffff}a",
    ] {
        store.put(&key.into(), &Vec::new()).await.unwrap();
    }
    let page = store
        .scan_prefix_page("\u{d7ff}", None, 10, false)
        .await
        .unwrap();
    assert_eq!(
        page.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(),
        ["\u{d7ff}", "\u{d7ff}a"]
    );
    let page = store
        .scan_prefix_page("\u{10ffff}", None, 10, true)
        .await
        .unwrap();
    assert_eq!(
        page.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(),
        ["\u{10ffff}a", "\u{10ffff}"]
    );
    store.delete(&"\u{d7ff}".into()).await.unwrap();
    assert_eq!(
        store
            .scan_prefix_page("\u{d7ff}", Some("\u{d7ff}"), 1, false)
            .await
            .unwrap()[0]
            .key,
        "\u{d7ff}a"
    );
}

#[tokio::test]
async fn page_capacity_does_not_scale_with_dataset() {
    // Vec::capacity observes retained allocation, unlike len after truncate.
    // Vec::capacity 能观测保留的分配，区别于 truncate 后的 len。
    let mut capacities = Vec::new();
    for (variant, count) in [("control", 64), ("stress", 4096)] {
        let store = MemoryKvStore::new();
        for index in 0..count {
            store
                .put(&format!("p:{index:05}"), &vec![7; 128])
                .await
                .unwrap();
        }
        let options = RangeOptions::new().start_key("p:").limit(4);
        let page = store.range(&options).await.unwrap();
        let capacity = page.capacity();
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-1038", "variant": variant,
                "test": "page_capacity_does_not_scale_with_dataset",
                "demand": options.limit.unwrap(), "sizing": count, "metric": "capacity",
                "observed": capacity, "status": "completed"
            })
        );
        assert_eq!(page.len(), 4);
        // Allow one geometric growth step, independent of source size.
        // 允许一次几何扩容，但不得随源数据量增长。
        assert!(capacity <= 8);
        capacities.push(capacity);
    }
    assert_eq!(capacities[0], capacities[1]);
}

#[test]
fn batch_and_cache_validation_contract() {
    // This scalar conversion is distinct from the native cache allocation site.
    // 此标量转换与原生缓存实际分配位置不同。
    println!(
        "\nUT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-1033", "status":"not_applicable",
            "source":"src/storage/kv.rs:KvStoreConfig::cache_bytes",
            "reason":"Parses usize and checks multiplication; no collection or native cache is allocated by this helper. Error messages have fixed size. This exclusion does not cover RocksDB construction or native cache allocation."
        })
    );
    assert!(atomic::validate(&[KvMutation::Put("x".into(), vec![0; 16 * 1024 * 1024])]).is_err());
    assert!(atomic::validate(&[KvMutation::Put(String::new(), vec![0; 16 * 1024 * 1024])]).is_ok());
    assert_eq!(
        KvStoreConfig::memory().cache_bytes().unwrap(),
        64 * 1024 * 1024
    );
    for invalid in ["0", "-1", "invalid", "18446744073709551615"] {
        assert!(KvStoreConfig::memory()
            .with_param("max_cache_size_mb", invalid)
            .cache_bytes()
            .is_err());
    }
    assert_eq!(
        KvStoreConfig::memory()
            .with_param("max_cache_size_mb", "2")
            .cache_bytes()
            .unwrap(),
        2 * 1024 * 1024
    );
}

#[tokio::test]
async fn volatile_memory_page_and_atomic_contract() {
    let store = MemoryKvStore::new();
    page_contract(&store).await;
    atomic_contract(&store).await;
}

#[tokio::test]
async fn memory_reverse_page_capacity_is_independent_of_dataset() {
    let mut capacities = Vec::new();
    for (variant, count) in [("control", 16usize), ("stress", 512)] {
        let store = MemoryKvStore::new();
        for index in 0..count {
            store
                .put(&format!("p:{index:04}"), &vec![1; 64])
                .await
                .unwrap();
        }
        let limit = 4;
        let page = store
            .scan_prefix_page("p:", None, limit, true)
            .await
            .unwrap();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":"memory-bounded-page", "variant":variant,
                "test":"memory_reverse_page_capacity_is_independent_of_dataset",
                "demand":limit, "sizing":count, "metric":"capacity",
                "observed":page.capacity(), "status":"completed"
            })
        );
        assert_eq!(page.len(), limit);
        assert!(page.capacity() <= 2 * limit);
        assert_eq!(page[0].key, format!("p:{:04}", count - 1));
        assert_eq!(page[3].key, format!("p:{:04}", count - 4));
        capacities.push(page.capacity());
    }
    assert_eq!(capacities[0], capacities[1]);
}
