//! Release-image acceptance shares the native daemon scenario and public clients.
//! 发布镜像验收复用原生 daemon 场景及公开客户端。
#![cfg(all(unix, feature = "sms-rustfs", feature = "wasmi", feature = "rocksdb"))]
#[path = "common/project_fs_client.rs"]
mod client;
#[path = "common/project_fs_guest.rs"]
mod guest;
#[path = "common/project_fs_image.rs"]
mod image;
#[path = "common/image_resources.rs"]
mod resources;
#[path = "common/project_fs_scenario.rs"]
mod scenario;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "Requires Docker and E2E_IMAGE / 需要 Docker 和 E2E_IMAGE"]
async fn release_image_publishes_one_append_and_recovers_after_sms_restart() {
    let image =
        std::env::var("E2E_IMAGE").expect("Set E2E_IMAGE to a locally built Linux runtime image");
    let mut cluster = image::Cluster::start(&image).await;
    // The guest runs on Linux, including when the test runner is macOS.
    // 即使测试运行器位于 macOS，guest 也在 Linux 中运行。
    let published = scenario::publish(&cluster.endpoint, &cluster.worker_endpoints, 116).await;
    cluster.restart_sms().await;
    published.verify(&cluster.endpoint).await;
    cluster.finish().await;
}

#[tokio::test]
#[ignore = "Requires Docker and E2E_IMAGE / 需要 Docker 和 E2E_IMAGE"]
async fn image_resources_preserve_logs_and_clean_up_after_a_scenario_panic() {
    let image = std::env::var("E2E_IMAGE").expect("Set E2E_IMAGE to a local Linux runtime image");
    let mut owned = resources::Resources::new().await;
    let id = owned.start("probe", &image, &[], &["sms"]).await;
    let network = resources::docker(&[
        "inspect",
        "--format",
        "{{range .NetworkSettings.Networks}}{{.NetworkID}}{{end}}",
        &id,
    ])
    .await;
    assert!(!network.is_empty());
    let artifacts = owned.artifacts.clone();
    // An intentional assertion failure must not leak this run's Docker resources.
    // 有意触发断言失败，验证本次运行的 Docker 资源不会泄漏。
    let failure = std::panic::catch_unwind(move || {
        let _owned = owned;
        panic!("intentional acceptance failure / 有意触发验收失败");
    });
    assert!(failure.is_err());
    assert_eq!(
        resources::docker(&["ps", "-aq", "--filter", &format!("id={id}")]).await,
        ""
    );
    assert_eq!(
        resources::docker(&["network", "ls", "-q", "--filter", &format!("id={network}")]).await,
        ""
    );
    assert!(artifacts.join("probe.log").is_file());
    assert!(artifacts.join("probe.state.json").is_file());
    assert!(!artifacts.join("result.json").exists());
}
