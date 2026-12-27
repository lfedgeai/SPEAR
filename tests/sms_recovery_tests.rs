//! Exercise mandatory recovery through the real SMS binary and an isolated persistent KV.
//! 通过真实 SMS 进程与隔离的持久化 KV 验证必需恢复。
#![cfg(feature = "rocksdb")]

use spear_next::sms::{
    registry::repository_kv::KvMcpRegistryRepository, task_repository::TaskRepository,
};
use spear_next::storage::{create_kv_store_from_config, KvStore, KvStoreConfig};
use std::{net::TcpListener, process::Stdio, sync::Arc, time::Duration};
use tokio::process::Command;

#[tokio::test]
async fn corrupt_task_aborts_before_binding_and_preserves_records() {
    verify_failed_recovery("task:snapshot:broken", "load persisted tasks").await;
}

#[tokio::test]
async fn corrupt_mcp_aborts_before_binding_and_preserves_records() {
    verify_failed_recovery("mcp:server:broken", "restore persisted MCP registry").await;
}

async fn verify_failed_recovery(key: &str, stage: &'static str) {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("metadata");
    let config = KvStoreConfig::rocksdb(database.to_str().unwrap());
    let broken = vec![0xff];
    let unrelated = "unrelated:keep".to_owned();
    let key = key.to_owned();
    let cause = {
        let kv: Arc<dyn KvStore> = create_kv_store_from_config(&config).await.unwrap().into();
        kv.put(&key, &broken).await.unwrap();
        kv.put(&unrelated, &b"keep\n".to_vec()).await.unwrap();
        kv.sync().await.unwrap();
        if key.starts_with("task:") {
            TaskRepository::new(kv).list_tasks().await.unwrap_err()
        } else {
            KvMcpRegistryRepository::new(kv)
                .list_servers()
                .await
                .unwrap_err()
        }
    };
    // A bind attempt would yield AddrInUse instead of the repository's decode error.
    // 如果先绑定端口，进程会返回端口冲突，而非仓储解码错误。
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_sms"));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("SMS_") {
            command.env_remove(name);
        }
    }
    let output = tokio::time::timeout(
        Duration::from_secs(15),
        command
            .current_dir(dir.path())
            .env("HOME", dir.path())
            .env("RUST_LIB_BACKTRACE", "0")
            .args(["--db-type", "rocksdb", "--db-path"])
            .arg(&database)
            .arg("--grpc-addr")
            .arg(occupied.local_addr().unwrap().to_string())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let expected = anyhow::Error::new(cause).context(stage);
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!("Error: {expected:?}\n")
    );
    let kv = create_kv_store_from_config(&config).await.unwrap();
    assert_eq!(kv.get(&key).await.unwrap(), Some(broken));
    assert_eq!(kv.get(&unrelated).await.unwrap(), Some(b"keep\n".to_vec()));
}
