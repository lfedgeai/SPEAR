//! Packaged SMS and two Spearlet daemons write through Wasm into isolated RustFS.
//! 实际 SMS 与两个 Spearlet daemon 通过 Wasm 写入隔离 RustFS。
#![cfg(all(unix, feature = "sms-rustfs", feature = "wasmi", feature = "rocksdb"))]
#[path = "common/project_fs_client.rs"]
mod client;
#[path = "common/project_fs_daemon.rs"]
mod daemon;
#[path = "common/project_fs_guest.rs"]
mod guest;
#[path = "common/project_fs_scenario.rs"]
mod scenario;

use daemon::Daemon;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "Requires Docker RustFS and real SMS/Spearlet binaries / 需要 Docker RustFS 和真实 SMS/Spearlet 二进制"]
async fn daemons_publish_one_append_after_rename_and_recover_after_sms_restart() {
    let docker = testcontainers::clients::Cli::default();
    let image = testcontainers::GenericImage::new("rustfs/rustfs", "latest")
        .with_exposed_port(9000)
        .with_env_var("RUSTFS_ACCESS_KEY", client::ACCESS)
        .with_env_var("RUSTFS_SECRET_KEY", client::SECRET);
    let container = docker.run(testcontainers::RunnableImage::from((
        image,
        vec!["/data".into()],
    )));
    let endpoint = format!("http://127.0.0.1:{}", container.get_host_port_ipv4(9000));
    client::bucket(&endpoint).await;
    let mut sms = Daemon::sms(&endpoint).await;
    let a = Daemon::spearlet(&sms, "filesystem-a").await;
    let b = Daemon::spearlet(&sms, "filesystem-b").await;
    let published = scenario::publish(
        &sms.endpoint,
        &[a.endpoint.clone(), b.endpoint.clone()],
        libc::ESTALE,
    )
    .await;
    sms.restart().await;
    published.verify(&sms.endpoint).await;
    a.stop().await;
    b.stop().await;
    sms.stop().await;
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-141", "status":"not_applicable",
            "source":"src/spearlet/execution/host_api/files.rs:DefaultHostApi::file_client; std::sync::Arc::clone",
            "reason":"The added argument clones the existing Arc<ProjectFilesRuntime>; it increments a reference count without allocating or reserving a collection. Owner registry growth is measured separately by owner_registry_capacity_tracks_identities_not_handle_limit."
        })
    );
}
