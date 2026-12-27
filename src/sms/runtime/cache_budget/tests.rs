//! Cache budget contracts without allocating cache-sized test buffers.
//! 缓存预算契约测试，不分配缓存大小的测试缓冲区。
use super::*;
use crate::sms::config::{DatabaseConfig, SmsConfig};

fn config(backend: &str) -> KvStoreConfig {
    KvStoreConfig {
        backend: backend.into(),
        params: Default::default(),
    }
}

fn cache_mb(config: &KvStoreConfig) -> usize {
    config
        .get_param(CACHE_PARAM)
        .map_or(0, |value| value.parse().unwrap())
}

#[test]
fn persistent_databases_share_total_without_rounding_loss() {
    for total in [2, 63, 64, 65, 128] {
        let (mut metadata, mut index) = (config("rocksdb"), config("rocksdb"));
        allocate(total, &mut metadata, &mut index).unwrap();
        assert_eq!(cache_mb(&index), total as usize / 2);
        assert_eq!(cache_mb(&metadata) + cache_mb(&index), total as usize);
    }
}

#[test]
fn explicit_event_budget_is_deducted_and_other_parameters_preserved() {
    let mut metadata = config("rocksdb").with_param("path", "/admin");
    let mut index = config("rocksdb")
        .with_param("path", "/events")
        .with_param(CACHE_PARAM, "16");
    allocate(64, &mut metadata, &mut index).unwrap();
    assert_eq!(cache_mb(&metadata), 48);
    assert_eq!(cache_mb(&index), 16);
    assert_eq!(metadata.get_param("path").unwrap(), "/admin");
    assert_eq!(index.get_param("path").unwrap(), "/events");
}

#[test]
fn memory_does_not_take_a_persistent_cache_share() {
    for (a, e, expected) in [
        ("memory", "rocksdb", (0, 64)),
        ("rocksdb", "memory", (64, 0)),
        ("memory", "memory", (0, 0)),
    ] {
        let (mut metadata, mut index) = (config(a), config(e));
        allocate(64, &mut metadata, &mut index).unwrap();
        assert_eq!((cache_mb(&metadata), cache_mb(&index)), expected);
    }
    let (mut metadata, mut index) = (
        config("memory"),
        config("rocksdb").with_param(CACHE_PARAM, "8"),
    );
    allocate(64, &mut metadata, &mut index).unwrap();
    assert_eq!((cache_mb(&metadata), cache_mb(&index)), (0, 8));
}

#[test]
fn invalid_budgets_reject_without_partially_updating_configs() {
    for (total, backend, explicit) in [
        (0, "rocksdb", None),
        (1, "rocksdb", None),
        (u64::MAX, "rocksdb", None),
        (64, "rocksdb", Some("0")),
        (64, "rocksdb", Some("64")),
        (64, "rocksdb", Some("65")),
        (64, "rocksdb", Some("-1")),
        (64, "rocksdb", Some("bad")),
        (64, "rocksdb", Some("18446744073709551616")),
        (64, "memory", Some("1")),
        (64, "evmap", None),
    ] {
        let mut metadata = config("rocksdb").with_param("path", "/admin");
        let mut index = config(backend).with_param("path", "/events");
        if let Some(value) = explicit {
            index.params.insert(CACHE_PARAM.into(), value.into());
        }
        let before = (metadata.params.clone(), index.params.clone());
        assert!(allocate(total, &mut metadata, &mut index).is_err());
        assert_eq!((metadata.params, index.params), before);
    }
    assert!(allocate(64, &mut config("evmap"), &mut config("rocksdb")).is_err());
}

#[test]
fn budget_toml_defaults_and_runtime_selection_agree() {
    assert_eq!(DatabaseConfig::default().max_cache_size_mb, 64);
    assert_eq!(SmsConfig::default().database.max_cache_size_mb, 64);
    assert_eq!(
        SmsConfig::from_toml_str("")
            .unwrap()
            .database
            .max_cache_size_mb,
        64
    );
    // Select real enabled backends; never open user paths.
    // 选择实际启用的后端，但不打开用户路径。
    #[cfg(feature = "rocksdb")]
    {
        let parsed = SmsConfig::from_toml_str(
            "[database]\nmax_cache_size_mb = 80\n[index_kv]\nbackend = \"rocksdb\"\nparams = { path = \"events\", max_cache_size_mb = \"24\" }\n",
        ).unwrap();
        let (metadata, index) = super::super::select_kv_configs(&parsed).unwrap();
        assert_eq!((cache_mb(&metadata), cache_mb(&index)), (56, 24));
    }
}

#[test]
fn invalid_runtime_budget_does_not_open_database_paths() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = SmsConfig::default();
    input.database.db_type = "memory".into();
    input.database.path = dir
        .path()
        .join("must-not-exist")
        .to_string_lossy()
        .into_owned();
    input.database.max_cache_size_mb = 0;
    assert!(super::super::select_kv_configs(&input).is_err());
    assert!(!std::path::Path::new(&input.database.path).exists());
}

#[cfg(feature = "rocksdb")]
#[test]
fn invalid_event_options_reject_before_either_database_opens() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = SmsConfig::default();
    input.database.path = dir.path().join("admin").to_string_lossy().into_owned();
    input.index_kv = Some(
        KvStoreConfig::rocksdb(dir.path().join("events").to_str().unwrap())
            .with_param("pool_size", "10"),
    );
    // Invalid options must not initialize either database.
    // 无效参数不得初始化任一数据库。
    assert!(super::super::select_kv_configs(&input).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn storage_constructor_opens_each_database_once_and_preserves_budget() {
    let dir = tempfile::tempdir().unwrap();
    // Isolate default content paths and background maintenance from user data.
    // 隔离默认内容路径及后台维护，避免访问用户数据。
    if std::env::var_os("SPEAR_CACHE_CONSTRUCTOR_CHILD").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sms::runtime::cache_budget::tests::storage_constructor_opens_each_database_once_and_preserves_budget",
                "--nocapture",
            ])
            .env("SPEAR_CACHE_CONSTRUCTOR_CHILD", "1")
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    let storage = crate::config::base::StorageConfig {
        backend: "rocksdb".into(),
        data_dir: dir.path().join("db").to_string_lossy().into_owned(),
        max_cache_size_mb: 12,
        ..Default::default()
    };
    let service = crate::sms::service::SmsServiceImpl::with_storage_config(&storage)
        .await
        .unwrap();
    assert_eq!(service.config.database.max_cache_size_mb, 12);
    assert!(dir.path().join("db/events_kv").exists());
}
