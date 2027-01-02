//! Real isolated RustFS acceptance for immutable upload tickets; no metadata publication.
//! 不可变上传票据的真实隔离 RustFS 验收；不执行文件系统元数据发布。
#![cfg(feature = "sms-rustfs")]

use aws_sdk_s3::{
    config::{Credentials, Region},
    types::{CorsConfiguration, CorsRule},
    Client,
};
use sha2::{Digest, Sha256};
use spear_next::storage::content::upload::{S3UploadStore, UploadError, UploadSpec, UploadTicket};
use std::time::Duration;
use uuid::Uuid;

const BUCKET: &str = "projectfs-upload-probe";
const ORIGIN: &str = "https://admin.example.invalid";
const DATA: &[u8] = b"a\0b\n";

#[tokio::test]
#[ignore = "Requires Docker and rustfs/rustfs / 需要 Docker 和 rustfs/rustfs"]
async fn upload_rustfs_enforces_immutability_checksums_retries_and_cors() {
    let docker = testcontainers::clients::Cli::default();
    let image = testcontainers::GenericImage::new("rustfs/rustfs", "latest")
        .with_exposed_port(9000)
        .with_env_var("RUSTFS_ACCESS_KEY", "projectfs-test")
        .with_env_var("RUSTFS_SECRET_KEY", "projectfs-test-secret");
    let container = docker.run(testcontainers::RunnableImage::from((
        image,
        vec!["/data".into()],
    )));
    let endpoint = format!("http://127.0.0.1:{}", container.get_host_port_ipv4(9000));
    wait_ready(&endpoint).await;
    let client = Client::from_conf(
        aws_sdk_s3::config::Builder::new()
            .behavior_version_latest()
            .region(Region::new("us-east-1"))
            .credentials_provider(Credentials::new(
                "projectfs-test",
                "projectfs-test-secret",
                None,
                None,
                "isolated-test",
            ))
            .endpoint_url(&endpoint)
            .force_path_style(true)
            .build(),
    );
    client.create_bucket().bucket(BUCKET).send().await.unwrap();
    configure_cors(&client).await;
    let store = S3UploadStore::new(client.clone(), BUCKET, "project-fs", 16).unwrap();
    let project = Uuid::new_v4();
    let content = Uuid::new_v4();
    let spec = UploadSpec::new(4, Sha256::digest(DATA).into(), "application/octet-stream").unwrap();
    let ticket = store
        .prepare(project, content, &spec, Duration::from_secs(120))
        .await
        .unwrap();
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();

    check_cors(&http, &ticket).await;
    assert_eq!(
        store.verify(project, content, &spec).await.unwrap_err(),
        UploadError::NotFound
    );
    assert_eq!(put(&http, &ticket, DATA).await, 200);
    // Ignore the first PUT result operationally: HEAD confirms the same immutable object.
    // 模拟忽略首次 PUT 回包：HEAD 确认同一不可变对象。
    store.verify(project, content, &spec).await.unwrap();
    assert_eq!(put(&http, &ticket, DATA).await, 412);
    store.verify(project, content, &spec).await.unwrap();

    let wrong_length =
        UploadSpec::new(3, Sha256::digest(DATA).into(), "application/octet-stream").unwrap();
    assert_eq!(
        store
            .verify(project, content, &wrong_length)
            .await
            .unwrap_err(),
        UploadError::Mismatch
    );
    let replacement = UploadSpec::new(
        4,
        Sha256::digest(b"new!").into(),
        "application/octet-stream",
    )
    .unwrap();
    let overwrite = store
        .prepare(project, content, &replacement, Duration::from_secs(120))
        .await
        .unwrap();
    assert_eq!(put(&http, &overwrite, b"new!").await, 412);
    let bytes = client
        .get_object()
        .bucket(BUCKET)
        .key(format!("project-fs/{project}/content/{content}"))
        .send()
        .await
        .unwrap()
        .body
        .collect()
        .await
        .unwrap()
        .into_bytes();
    assert_eq!(bytes.as_ref(), DATA);

    let bad_content = Uuid::new_v4();
    let bad = store
        .prepare(project, bad_content, &spec, Duration::from_secs(120))
        .await
        .unwrap();
    assert_eq!(put(&http, &bad, b"bad!").await, 400);
    assert_eq!(
        store.verify(project, bad_content, &spec).await.unwrap_err(),
        UploadError::NotFound
    );

    let race_content = Uuid::new_v4();
    let first = store
        .prepare(project, race_content, &spec, Duration::from_secs(120))
        .await
        .unwrap();
    let second = store
        .prepare(
            project,
            race_content,
            &replacement,
            Duration::from_secs(120),
        )
        .await
        .unwrap();
    let (a, b) = tokio::join!(put(&http, &first, DATA), put(&http, &second, b"new!"));
    assert!((a == 200 && matches!(b, 409 | 412)) || (b == 200 && matches!(a, 409 | 412)));
    store
        .verify(
            project,
            race_content,
            if a == 200 { &spec } else { &replacement },
        )
        .await
        .unwrap();
}

async fn put(http: &reqwest::Client, ticket: &UploadTicket, bytes: &'static [u8]) -> u16 {
    let mut request = http.put(&ticket.url);
    for (name, value) in &ticket.headers {
        request = request.header(name.as_str(), value);
    }
    // Do not unwrap/log reqwest errors, which may include the bearer URL.
    // 不直接 unwrap/记录 reqwest 错误，避免泄露 bearer URL。
    match request.body(bytes).send().await {
        Ok(response) => response.status().as_u16(),
        Err(_) => panic!("Direct upload transport failed"),
    }
}

async fn configure_cors(client: &Client) {
    let rule = CorsRule::builder()
        .allowed_origins(ORIGIN)
        .allowed_methods("PUT")
        .allowed_methods("HEAD")
        .allowed_headers("content-type")
        .allowed_headers("if-none-match")
        .allowed_headers("x-amz-checksum-sha256")
        .expose_headers("x-amz-checksum-sha256")
        .build()
        .unwrap();
    client
        .put_bucket_cors()
        .bucket(BUCKET)
        .cors_configuration(
            CorsConfiguration::builder()
                .cors_rules(rule)
                .build()
                .unwrap(),
        )
        .send()
        .await
        .unwrap();
}

async fn check_cors(http: &reqwest::Client, ticket: &UploadTicket) {
    let preflight = http
        .request(reqwest::Method::OPTIONS, &ticket.url)
        .header("Origin", ORIGIN)
        .header("Access-Control-Request-Method", "PUT")
        .header(
            "Access-Control-Request-Headers",
            "content-type,if-none-match,x-amz-checksum-sha256",
        )
        .send()
        .await
        .unwrap();
    assert!(preflight.status().is_success());
    assert_eq!(preflight.headers()["access-control-allow-origin"], ORIGIN);
    let rejected = http
        .request(reqwest::Method::OPTIONS, &ticket.url)
        .header("Origin", "https://untrusted.example.invalid")
        .header("Access-Control-Request-Method", "PUT")
        .send()
        .await
        .unwrap();
    assert!(!rejected
        .headers()
        .contains_key("access-control-allow-origin"));
}

async fn wait_ready(endpoint: &str) {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if client
                .get(endpoint)
                .send()
                .await
                .is_ok_and(|r| matches!(r.status().as_u16(), 200 | 403))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("RustFS startup timed out");
}
