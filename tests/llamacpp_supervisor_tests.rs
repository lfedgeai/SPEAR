use std::collections::{HashMap, HashSet};

use reqwest::Client;

use spear_next::spearlet::config::SpearletConfig;
use spear_next::spearlet::local_models::llamacpp::LlamaCppSupervisor;

#[tokio::test]
async fn test_llamacpp_supervisor_raw_mode_start_and_stop() {
    let tmp = tempfile::TempDir::new().unwrap();
    let mut cfg = SpearletConfig::default();
    cfg.storage.data_dir = tmp.path().to_string_lossy().to_string();
    let sup = LlamaCppSupervisor::new(&cfg);
    let http = Client::builder()
        .timeout(std::time::Duration::from_secs(1))
        .build()
        .unwrap();

    let mut params = HashMap::new();
    params.insert("server_mode".to_string(), "raw".to_string());
    params.insert("server_cmd".to_string(), "sleep".to_string());
    params.insert("server_cmd_args".to_string(), "60".to_string());
    params.insert("ready_probe".to_string(), "none".to_string());

    let endpoint = sup
        .ensure_server(&http, "d1", "k1", "m1", &params)
        .await
        .unwrap();
    // The supervisor owns process endpoints; assignment retains backend identity.
    // Supervisor 管理进程 endpoint，assignment 保留 backend 身份。
    assert!(endpoint.starts_with("http://127.0.0.1:"));
    assert!(endpoint.ends_with("/v1"));
    assert_eq!(sup.get_endpoint("d1").await, Some(endpoint.clone()));
    assert_eq!(
        sup.ensure_server(&http, "d1", "k1", "m1", &params)
            .await
            .unwrap(),
        endpoint
    );

    let live: HashSet<String> = HashSet::new();
    sup.stop_removed(&live).await;
    assert!(sup.get_endpoint("d1").await.is_none());
}

#[tokio::test]
async fn test_llamacpp_supervisor_restarts_on_spec_change() {
    let tmp = tempfile::TempDir::new().unwrap();
    let mut cfg = SpearletConfig::default();
    cfg.storage.data_dir = tmp.path().to_string_lossy().to_string();
    let sup = LlamaCppSupervisor::new(&cfg);
    let http = Client::builder()
        .timeout(std::time::Duration::from_secs(1))
        .build()
        .unwrap();

    let mut params = HashMap::new();
    params.insert("server_mode".to_string(), "raw".to_string());
    params.insert("server_cmd".to_string(), "sleep".to_string());
    params.insert("server_cmd_args".to_string(), "60".to_string());
    params.insert("ready_probe".to_string(), "none".to_string());

    let b1 = sup
        .ensure_server(&http, "d1", "k1", "m1", &params)
        .await
        .unwrap();
    let b2 = sup
        .ensure_server(&http, "d1", "k2", "m1", &params)
        .await
        .unwrap();
    assert_ne!(b1, b2);
    assert_eq!(sup.get_endpoint("d1").await, Some(b2));

    sup.stop_all().await;
    assert!(sup.get_endpoint("d1").await.is_none());
}
