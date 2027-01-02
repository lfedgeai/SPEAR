//! Isolated RocksDB authority and live RustFS for process acceptance.
//! 进程验收使用隔离 RocksDB 权威和真实 RustFS。
//! Test-only: requires test, sms-rustfs and rocksdb.
//! 仅供测试：要求 test、sms-rustfs 和 rocksdb。
use super::{
    config::{ContentStorage, ProjectFsConfig},
    service::ProjectFileSystem,
    ProjectFsRpc,
};
use crate::{
    proto::sms::project_file_system_service_server::ProjectFileSystemServiceServer,
    sms::{projects::ProjectRepository, task_repository::TaskRepository},
    storage::kv::RocksDbKvStore,
};
use std::{path::Path, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

pub(super) const ENDPOINT: &str = "SPEAR_FS_MULTIPROCESS_S3";
const ACCESS: &str = "projectfs-process";
const SECRET: &str = "projectfs-process-secret";
const BUCKET: &str = "project-fs-process";

pub(super) async fn isolated(test: &str) {
    let docker = testcontainers::clients::Cli::default();
    let image = testcontainers::GenericImage::new("rustfs/rustfs", "latest")
        .with_exposed_port(9000)
        .with_env_var("RUSTFS_ACCESS_KEY", ACCESS)
        .with_env_var("RUSTFS_SECRET_KEY", SECRET);
    let container = docker.run(testcontainers::RunnableImage::from((
        image,
        vec!["/data".to_string()],
    )));
    let endpoint = format!("http://127.0.0.1:{}", container.get_host_port_ipv4(9000));
    super::s3_tests::wait_for_s3(&endpoint).await;
    // Credentials stay in the coordinator subprocess, not in concurrent test globals.
    // 凭证仅存在于协调子进程，不修改并发测试的全局环境。
    let status = tokio::time::timeout(
        Duration::from_secs(120),
        tokio::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--ignored", "--nocapture"])
            .env(ENDPOINT, endpoint)
            .env("AWS_ACCESS_KEY_ID", ACCESS)
            .env("AWS_SECRET_ACCESS_KEY", SECRET)
            .env_remove("AWS_SESSION_TOKEN")
            .env_remove("AWS_PROFILE")
            .kill_on_drop(true)
            .status(),
    )
    .await
    .expect("Process acceptance timed out")
    .unwrap();
    assert!(status.success(), "Process coordinator failed: {status}");
}

pub(super) async fn bucket(endpoint: &str) {
    let config = aws_sdk_s3::config::Builder::new()
        .behavior_version_latest()
        .region(aws_sdk_s3::config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_s3::config::Credentials::new(
            ACCESS,
            SECRET,
            None,
            None,
            "isolated-process-test",
        ))
        .endpoint_url(endpoint)
        .force_path_style(true)
        .build();
    aws_sdk_s3::Client::from_conf(config)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap();
}

pub(super) async fn authority(
    path: &Path,
    endpoint: &str,
) -> (Arc<ProjectFileSystem>, Arc<TaskRepository>) {
    let kv = Arc::new(RocksDbKvStore::new(path).unwrap());
    let tasks = Arc::new(TaskRepository::new(kv.clone()));
    let fs = ProjectFileSystem::new(
        ProjectFsConfig {
            storage: ContentStorage::S3 {
                bucket: BUCKET.into(),
                prefix: "project-fs".into(),
                region: "us-east-1".into(),
                endpoint: Some(endpoint.into()),
                allow_http: true,
            },
            max_write_buffer_bytes: 32,
            ..Default::default()
        },
        kv.clone(),
        Arc::new(ProjectRepository::new(kv)),
        tasks.clone(),
    )
    .await
    .unwrap();
    (fs, tasks)
}

pub(super) struct TestRpcServer {
    pub address: String,
    cancel: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl TestRpcServer {
    pub async fn start(fs: Arc<ProjectFileSystem>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let cancel = CancellationToken::new();
        let stopping = cancel.clone();
        let task = tokio::spawn(async move {
            tonic::transport::Server::builder()
                .add_service(ProjectFileSystemServiceServer::new(ProjectFsRpc(fs)))
                .serve_with_incoming_shutdown(
                    tokio_stream::wrappers::TcpListenerStream::new(listener),
                    stopping.cancelled(),
                )
                .await
                .unwrap();
        });
        Self {
            address,
            cancel,
            task,
        }
    }

    pub async fn shutdown(self) {
        self.cancel.cancel();
        tokio::time::timeout(Duration::from_secs(5), self.task)
            .await
            .unwrap()
            .unwrap();
    }
}
