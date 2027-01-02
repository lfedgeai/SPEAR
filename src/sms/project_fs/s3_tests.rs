//! Live S3-compatible acceptance with isolated credentials / 使用隔离凭证的真实 S3 兼容验收。
use super::{backend_tests, config::ContentStorage};
use crate::storage::kv::MemoryKvStore;
use bytes::Bytes;
use object_store::{path::Path, ObjectStore};
use std::{sync::Arc, time::Duration};

const TEST_NAME: &str = concat!(
    module_path!(),
    "::project_fs_backend_s3_versions_and_namespace_isolation"
);
const ENDPOINT: &str = "SPEAR_PROJECT_FS_TEST_S3_ENDPOINT";
const ACCESS_KEY: &str = "projectfs-test";
const SECRET_KEY: &str = "projectfs-test-secret";
const BUCKET: &str = "project-fs-acceptance";

#[tokio::test]
#[ignore = "Requires Docker and rustfs/rustfs image / 需要 Docker 与 rustfs/rustfs 镜像"]
async fn project_fs_backend_s3_versions_and_namespace_isolation() {
    if let Ok(endpoint) = std::env::var(ENDPOINT) {
        exercise_s3(&endpoint).await;
        return;
    }
    let docker = testcontainers::clients::Cli::default();
    let image = testcontainers::GenericImage::new("rustfs/rustfs", "latest")
        .with_exposed_port(9000)
        .with_env_var("RUSTFS_ACCESS_KEY", ACCESS_KEY)
        .with_env_var("RUSTFS_SECRET_KEY", SECRET_KEY);
    let container = docker.run(testcontainers::RunnableImage::from((
        image,
        vec!["/data".to_string()],
    )));
    let endpoint = format!("http://127.0.0.1:{}", container.get_host_port_ipv4(9000));
    wait_for_s3(&endpoint).await;
    // Per-child environment avoids racing global AWS credentials with other tests.
    // 子进程独立环境避免与其他测试竞争全局 AWS 凭证。
    let mut child = tokio::process::Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            TEST_NAME.split_once("::").unwrap().1,
            "--ignored",
            "--nocapture",
        ])
        .env(ENDPOINT, &endpoint)
        .env("AWS_ACCESS_KEY_ID", ACCESS_KEY)
        .env("AWS_SECRET_ACCESS_KEY", SECRET_KEY)
        .env_remove("AWS_SESSION_TOKEN")
        .env_remove("AWS_PROFILE")
        .kill_on_drop(true);
    let status = tokio::time::timeout(Duration::from_secs(90), child.status())
        .await
        .expect("S3 acceptance timed out")
        .unwrap();
    assert!(status.success(), "S3 child failed: {status}");
}

pub(super) async fn wait_for_s3(endpoint: &str) {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(response) = client.get(endpoint).send().await {
                if response.status().is_success()
                    || response.status() == reqwest::StatusCode::FORBIDDEN
                {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("RustFS did not become ready");
}

async fn exercise_s3(endpoint: &str) {
    let config = aws_sdk_s3::config::Builder::new()
        .behavior_version_latest()
        .region(aws_sdk_s3::config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_s3::config::Credentials::new(
            ACCESS_KEY,
            SECRET_KEY,
            None,
            None,
            "isolated-test",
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
    let raw = object_store::aws::AmazonS3Builder::new()
        .with_access_key_id(ACCESS_KEY)
        .with_secret_access_key(SECRET_KEY)
        .with_region("us-east-1")
        .with_bucket_name(BUCKET)
        .with_endpoint(endpoint)
        .with_allow_http(true)
        .build()
        .unwrap();
    let sentinel = Path::from("objects/unchanged");
    raw.put(&sentinel, Bytes::from_static(b"object\0\n").into())
        .await
        .unwrap();
    let fs = backend_tests::service(
        Arc::new(MemoryKvStore::new()),
        ContentStorage::S3 {
            bucket: BUCKET.into(),
            prefix: "project-fs".into(),
            region: "us-east-1".into(),
            endpoint: Some(endpoint.into()),
            allow_http: true,
        },
    )
    .await;
    let project = fs.projects.create("s3", "", "").await.unwrap();
    let access = fs
        .resolve_access_context(&project.project_id, "", "s3-test")
        .await
        .unwrap();
    backend_tests::write(&fs, &access, "/file", "create", b"a\0b\n").await;
    let pinned = fs.open(&access, "/file", "read", None).await.unwrap();
    backend_tests::write(&fs, &access, "/file", "append", b"\xffz\n").await;
    assert_eq!(fs.collect_garbage().await.unwrap(), 0);
    assert_eq!(fs.content.keys(&access.project).await.unwrap().len(), 2);
    assert_eq!(
        fs.read(&access, &pinned.handle_id, 0, 32)
            .await
            .unwrap()
            .as_ref(),
        b"a\0b\n"
    );
    let current = fs.open(&access, "/file", "read", None).await.unwrap();
    assert_eq!(current.entry.content_revision, 2);
    assert_eq!(
        fs.read(&access, &current.handle_id, 0, 32)
            .await
            .unwrap()
            .as_ref(),
        b"a\0b\n\xffz\n"
    );
    fs.close(&access, &pinned.handle_id).await.unwrap();
    fs.close(&access, &current.handle_id).await.unwrap();
    assert_eq!(fs.collect_garbage().await.unwrap(), 1);
    let pending = fs.open(&access, "/pending", "create", None).await.unwrap();
    fs.write(&access, &pending.handle_id, 0, b"discard")
        .await
        .unwrap();
    assert_eq!(fs.content.keys(&access.project).await.unwrap().len(), 1);
    fs.abort(&access, &pending.handle_id).await.unwrap();
    fs.remove_entry(&access, "/file").await.unwrap();
    assert_eq!(fs.collect_garbage().await.unwrap(), 1);
    assert!(fs.content.keys(&access.project).await.unwrap().is_empty());
    assert_eq!(
        raw.get(&sentinel)
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .as_ref(),
        b"object\0\n"
    );
}
