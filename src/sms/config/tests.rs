//! Configuration contracts / 配置契约。
use super::{index_kv_from_env_override, SmsConfig};

#[test]
fn gateway_read_model_limits_default_to_bounded_values() {
    let config = SmsConfig::default();
    let limits = config.gateway_read_model.session_trigger_store;

    assert!(limits.max_sessions_per_task > 0);
    assert!(limits.max_triggers_per_task > 0);
    assert!(limits.max_sessions_total >= limits.max_sessions_per_task);
    assert!(limits.max_triggers_total >= limits.max_triggers_per_task);
}

#[test]
fn from_toml_normalizes_gateway_read_model_limits() {
    let config = SmsConfig::from_toml_str(
        r#"
            [gateway_read_model.session_trigger_store]
            max_sessions_per_task = 8
            max_triggers_per_task = 16
            max_sessions_total = 2
            max_triggers_total = 4
        "#,
    )
    .expect("config should parse");

    let limits = config.gateway_read_model.session_trigger_store;
    assert_eq!(limits.max_sessions_per_task, 8);
    assert_eq!(limits.max_triggers_per_task, 16);
    assert_eq!(limits.max_sessions_total, 8);
    assert_eq!(limits.max_triggers_total, 16);
}

#[test]
fn index_kv_env_path_only_inherits_non_memory_database_backend() {
    let override_cfg =
        index_kv_from_env_override("rocksdb", None, Some("./data/custom-events".to_string()))
            .expect("path-only override should inherit the database backend")
            .expect("override should be present");

    assert_eq!(override_cfg.backend, "rocksdb");
    assert_eq!(
        override_cfg.params.get("path").map(String::as_str),
        Some("./data/custom-events")
    );
}

#[test]
fn index_kv_env_path_only_rejects_memory_database_backend() {
    let error =
        index_kv_from_env_override("memory", None, Some("./data/custom-events".to_string()))
            .expect_err("path-only override should fail without a persistent backend");

    assert_eq!(
        error.to_string(),
        "SMS_INDEX_KV_PATH requires SMS_INDEX_KV_BACKEND or a non-memory database backend"
    );
}

#[test]
fn index_kv_toml_preserves_explicit_storage_parameters() {
    let config = SmsConfig::from_toml_str(
        "[index_kv]\nbackend = \"rocksdb\"\nparams = { path = \"./existing-events\", max_cache_size_mb = \"24\" }\n",
    ).unwrap();
    let selected = config.index_kv.unwrap();
    assert_eq!(selected.backend, "rocksdb");
    assert_eq!(
        selected.params,
        std::collections::HashMap::from([
            ("path".into(), "./existing-events".into()),
            ("max_cache_size_mb".into(), "24".into()),
        ])
    );
}

#[cfg(feature = "rocksdb")]
#[tokio::test(flavor = "current_thread")]
async fn loading_cache_budget_does_not_allocate_the_configured_cache() {
    use clap::Parser;
    let disk = tempfile::tempdir().unwrap();
    let path = disk.path().join("config.toml");
    let args = super::CliArgs::parse_from(["sms", "--config", path.to_str().unwrap()]);
    let mut observed_bytes = Vec::new();
    for (variant, size) in [("control", 128), ("stress", 512)] {
        let input = format!("[database]\nmax_cache_size_mb = {size}\n");
        std::fs::write(&path, &input).unwrap();
        // Count actual configuration entries; the MiB value is a limit, not a buffer.
        // 计算实际配置条目数；MiB 数值是上限，不是需要预分配的缓冲区。
        let parsed: toml::Value = toml::from_str(&input).unwrap();
        let demand = parsed["database"].as_table().unwrap().len();
        let sizing = parsed["database"]["max_cache_size_mb"]
            .as_integer()
            .unwrap() as usize;
        SmsConfig::load_with_cli(&args).unwrap();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(async {
            SmsConfig::load_with_cli(&args)
        })
        .await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-524", "variant": variant, "status": "completed",
                "test": "loading_cache_budget_does_not_allocate_the_configured_cache",
                "demand": demand, "sizing": sizing, "metric": "bytes", "observed": observed
            })
        );
        assert_eq!(result.unwrap().database.max_cache_size_mb, size);
        observed_bytes.push(observed);
    }
    // The cache budget module requires at least 1 MiB per persistent database.
    // Parsing one scalar must stay below even that minimum cache allocation.
    // 缓存预算模块要求每个持久库至少 1 MiB；解析单个数值不能分配出最小缓存。
    // Hash-table parsing may allocate different small buckets for different seeds.
    // 哈希表解析可能因不同种子产生小额桶分配差异。
    assert!(observed_bytes[0] > 0);
    assert!(observed_bytes.iter().all(|bytes| *bytes < 1024 * 1024));
    assert!(observed_bytes[1].abs_diff(observed_bytes[0]) < 1024 * 1024);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn sms_config_cache_budget_does_not_preallocate_cache() {
    const CHILD: &str = "SPEAR_CONFIG_ALLOCATION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sms::config::tests::sms_config_cache_budget_does_not_preallocate_cache",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        print!("{}", String::from_utf8(output.stdout).unwrap());
        return;
    }
    let mut measurements = Vec::new();
    // toml_edit tries time parsing first: both values must exceed hour 23
    // to exercise the same fallback allocations before integer parsing.
    // toml_edit 先尝试时间解析：两个值均大于小时上限 23，
    // 确保整数解析前经过相同的回退分配路径。
    for (variant, budget) in [("control", 32u64), ("stress", 64)] {
        let input = format!("[database]\nmax_cache_size_mb = {budget}\n");
        let requested: toml::Value = toml::from_str(&input).unwrap();
        let sizing = requested["database"]["max_cache_size_mb"]
            .as_integer()
            .unwrap() as u64
            * 1024
            * 1024;
        // Parsing invokes SmsConfig/DatabaseConfig defaults; preparation stays outside.
        // 解析会调用 SmsConfig/DatabaseConfig 默认构造；输入准备不计入。
        let (result, observed) = crate::storage::kv::allocation_tests::measure(async {
            SmsConfig::from_toml_str(&input).unwrap()
        })
        .await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-442","variant":variant,
                "test":"sms_config_cache_budget_does_not_preallocate_cache",
                "demand":1,"sizing":sizing,"metric":"bytes","observed":observed,"status":"completed"
            })
        );
        assert_eq!(result.database.max_cache_size_mb, budget);
        assert!(observed > 0 && observed < 1024 * 1024);
        measurements.push(observed);
    }
    // Equal-length scalar input must not reserve a cache-sized buffer.
    // 等长标量输入不应预留缓存大小的缓冲区。
    assert_eq!(measurements[0], measurements[1]);
}

// Removed SMS options belong to the SMS configuration boundary.
// 已移除的 SMS 配置选项由 SMS 配置边界验证。
#[test]
fn removed_database_pool_options_are_rejected() {
    use clap::Parser;
    assert!(SmsConfig::from_toml_str("[database]\npool_size = 10\n").is_err());
    assert!(super::CliArgs::try_parse_from(["sms", "--db-pool-size", "10"]).is_err());
}
