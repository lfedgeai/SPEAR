//! Configuration contracts / 配置契约。
use super::*;

// Configuration selection does not reserve the configured database cache.
// 配置选择不会按数据库缓存预算预分配内存。
#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn kv_config_selection_allocation_does_not_follow_cache_budget() {
    let mut measurements = Vec::new();
    for (variant, budget) in [("control", 32), ("stress", 64)] {
        let mut config = SmsConfig::default();
        config.database.max_cache_size_mb = budget;
        let sizing = config.database.max_cache_size_mb * 1024 * 1024;
        let demand = 2;
        select_kv_configs(&config).unwrap();
        let (selected, observed) =
            crate::storage::kv::allocation_tests::measure(async { select_kv_configs(&config) })
                .await;
        let (metadata, index) = selected.unwrap();
        assert_eq!(metadata.backend, "rocksdb");
        assert_eq!(index.backend, "rocksdb");
        assert_eq!(
            metadata.params["max_cache_size_mb"].parse::<u64>().unwrap()
                + index.params["max_cache_size_mb"].parse::<u64>().unwrap(),
            budget
        );
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-674", "variant": variant,
                "test": "kv_config_selection_allocation_does_not_follow_cache_budget",
                "demand": demand, "sizing": sizing, "metric": "bytes",
                "observed": observed, "status": "completed"
            })
        );
        measurements.push(observed);
    }
    assert!(measurements[0] > 0);
    assert_eq!(measurements[0], measurements[1]);
}

#[test]
fn select_index_kv_defaults_to_persistent_backend_when_available() {
    let config = SmsConfig::default();
    let selected = default_index_kv_config(&config, &[config.database.db_type.clone()])
        .expect("persistent backend should be selected");

    assert_eq!(selected.backend, config.database.db_type);
    assert_eq!(
        selected.params.get("path").map(String::as_str),
        Some("./data/sms/events_kv")
    );
}

#[test]
fn derive_index_kv_path_appends_events_subdirectory() {
    assert_eq!(
        derive_index_kv_path("./data/sms"),
        "./data/sms/events_kv".to_string()
    );
}

#[test]
fn select_index_kv_falls_back_to_memory_when_backend_is_unsupported() {
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".to_string();
    let selected = default_index_kv_config(&config, &["memory".to_string()])
        .expect("explicit memory database should still select memory");

    assert_eq!(selected.backend, "memory");
    assert!(selected.params.is_empty());
}

#[test]
fn select_index_kv_rejects_unsupported_explicit_backend() {
    let mut config = SmsConfig::default();
    config.index_kv = Some(KvStoreConfig {
        backend: "unsupported".to_string(),
        params: std::collections::HashMap::new(),
    });

    let error = select_index_kv_config(&config)
        .expect_err("unsupported explicit event backend should fail fast");
    assert!(error.contains("unsupported index_kv backend"));
}

#[test]
fn default_index_kv_rejects_unsupported_non_memory_database_backend() {
    let mut config = SmsConfig::default();
    config.database.db_type = "unsupported".to_string();

    let error = default_index_kv_config(&config, &["rocksdb".to_string()])
        .expect_err("unsupported non-memory database backend should fail fast");
    assert!(error.contains("unsupported database backend"));
}

#[test]
fn select_metadata_kv_rejects_unsupported_database_backend() {
    let mut config = SmsConfig::default();
    config.database.db_type = "unsupported".to_string();

    let error = select_metadata_kv_config(&config)
        .expect_err("unsupported metadata backend should fail fast");
    assert_eq!(
        error,
        format!(
            "unsupported database backend 'unsupported' for metadata_kv selection; supported backends: {:?}",
            DefaultKvStoreFactory::new().supported_backends()
        )
    );
}

// Renaming the handle must not migrate configured database paths.
// 句柄重命名不得迁移配置的数据库路径。
#[cfg(feature = "rocksdb")]
#[test]
fn select_metadata_kv_preserves_persistent_database_path() {
    for path in ["./data/sms", "./data/admin", "./custom database"] {
        let mut config = SmsConfig::default();
        config.database.db_type = "rocksdb".into();
        config.database.path = path.into();

        let selected = select_metadata_kv_config(&config).unwrap();
        assert_eq!(selected.backend, "rocksdb");
        assert_eq!(
            selected.params,
            std::collections::HashMap::from([("path".into(), path.into())])
        );
    }
}

// Memory remains explicitly volatile regardless of the configured path.
// 无论配置何种路径，Memory 始终是显式选择的易失后端。
#[test]
fn select_metadata_kv_memory_omits_database_path() {
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".into();
    config.database.path = "./data/admin".into();

    let selected = select_metadata_kv_config(&config).unwrap();
    assert_eq!(selected.backend, "memory");
    assert!(selected.params.is_empty());
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn locked_index_releases_metadata_after_failed_open() {
    let disk = tempfile::tempdir().unwrap();
    let mut config = SmsConfig::default();
    config.database.db_type = "rocksdb".into();
    config.database.path = disk.path().join("metadata").display().to_string();
    let (metadata, index) = select_kv_configs(&config).unwrap();
    let key = String::from("fixture:preserve");
    {
        let store = open_kv(&metadata).await.unwrap();
        store.put(&key, &b"unchanged\n".to_vec()).await.unwrap();
        store.sync().await.unwrap();
    }
    // Hold only the second database; failure must release the first without resetting it.
    // 仅占用第二个数据库；启动失败必须释放第一个数据库，且不得重置其内容。
    let _held = open_kv(&index).await.unwrap();
    let failure = build_runtime_stores(Arc::new(config)).await.err().unwrap();
    assert_eq!(failure.to_string(), "open SMS index KV");
    let reopened = open_kv(&metadata).await.unwrap();
    assert_eq!(
        reopened.get(&key).await.unwrap(),
        Some(b"unchanged\n".to_vec())
    );
}

/// Renaming the configuration must reopen indexes, without touching unrelated keys.
/// 配置改名必须重新打开原索引，且不触碰无关键。
#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn index_config_reopens_records_and_preserves_unrelated_data() {
    use crate::proto::sms::{Execution, ExecutionStatus, Instance, InstanceStatus};
    let disk = tempfile::tempdir().unwrap();
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".into();
    config.index_kv = Some(KvStoreConfig::rocksdb(
        disk.path().join("events-rocksdb").to_str().unwrap(),
    ));
    let (_, selected) = select_kv_configs(&config).unwrap();
    let record = Execution {
        execution_id: "persisted".into(),
        task_id: "task".into(),
        node_uuid: "node".into(),
        instance_id: "instance".into(),
        status: ExecutionStatus::Running as i32,
        updated_at_ms: 100,
        started_at_ms: 100,
        ..Default::default()
    };
    let key = "unrelated:retained".to_owned();
    {
        let kv = open_kv(&selected).await.expect("fixture open");
        kv.put(&key, &b"keep\n".to_vec()).await.unwrap();
        let index = InstanceExecutionIndex::new(kv, 10, 1000);
        index.upsert_execution_record(record.clone()).await.unwrap();
        // Only a node observation establishes membership, not an execution's instance ID.
        // 只有节点观测能建立成员关系，执行引用的实例 ID 不会自动成为成员。
        let observed = Instance {
            instance_id: "observed".into(),
            task_id: record.task_id.clone(),
            node_uuid: record.node_uuid.clone(),
            status: InstanceStatus::Idle as i32,
            ..Default::default()
        };
        assert!(index.observe(1, 100, true, observed).await.unwrap().0);
    }
    let kv = open_kv(&selected).await.expect("fixture reopen");
    assert_eq!(kv.get(&key).await.unwrap(), Some(b"keep\n".to_vec()));
    let index = InstanceExecutionIndex::new(kv, 10, 1000);
    assert_eq!(
        index.get_execution("persisted").await.unwrap(),
        Some(record.clone())
    );
    assert_eq!(
        index
            .list_executions(Some("task"), None, 10, "")
            .await
            .unwrap()
            .0,
        vec![record]
    );
    let (members, _) = index
        .list_task_instances("task", 100, 10, "")
        .await
        .unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].instance_id, "observed");
}
