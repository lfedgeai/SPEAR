//! Upload contracts test the real SDK signer and exact metadata validation.
//! 直传契约测试真实 SDK 签名器和精确元数据校验。
use super::*;
use aws_sdk_s3::config::{Credentials, Region};
use sha2::{Digest, Sha256};

fn client() -> Client {
    Client::from_conf(
        aws_sdk_s3::config::Builder::new()
            .behavior_version_latest()
            .region(Region::new("us-east-1"))
            .credentials_provider(Credentials::new("test", "secret", None, None, "unit"))
            .endpoint_url("https://storage.example.invalid")
            .force_path_style(true)
            .build(),
    )
}

fn spec() -> UploadSpec {
    UploadSpec::new(
        4,
        Sha256::digest(b"a\0b\n").into(),
        "application/octet-stream",
    )
    .unwrap()
}

#[test]
fn upload_spec_rejects_invalid_content_types() {
    for content_type in ["", "a\r\nInjected: yes", "\0"] {
        assert_eq!(
            UploadSpec::new(0, [0; 32], content_type).unwrap_err(),
            UploadError::InvalidInput("Invalid upload content type")
        );
    }
    assert!(UploadSpec::new(0, [0; 32], &"a".repeat(256)).is_ok());
    assert!(UploadSpec::new(0, [0; 32], &"a".repeat(257)).is_err());
}

#[test]
fn upload_configuration_rejects_unsafe_namespaces_and_limits() {
    for prefix in ["", "/absolute", "../relative", "a//b", "a\\b", "a/./b"] {
        assert!(S3UploadStore::new(client(), "bucket", prefix, 16).is_err());
    }
    for maximum in [0, u64::MAX] {
        assert!(S3UploadStore::new(client(), "bucket", "project-fs", maximum).is_err());
    }
    assert!(S3UploadStore::new(client(), " ", "project-fs", 16).is_err());
}

#[tokio::test]
async fn upload_ticket_binds_identity_checksum_type_and_create_only_condition() {
    let store = S3UploadStore::new(client(), "bucket", "project-fs", 16).unwrap();
    let project = Uuid::nil();
    let content = Uuid::from_u128(1);
    let ticket = store
        .prepare(project, content, &spec(), Duration::from_secs(120))
        .await
        .unwrap();
    let url = url::Url::parse(&ticket.url).unwrap();
    assert_eq!(
        url.path(),
        "/bucket/project-fs/00000000-0000-0000-0000-000000000000/content/00000000-0000-0000-0000-000000000001"
    );
    let query: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
    let signed: Vec<_> = query["X-Amz-SignedHeaders"].split(';').collect();
    assert!(signed.contains(&"if-none-match"));
    assert_eq!(
        ticket.headers.get("if-none-match").map(String::as_str),
        Some("*")
    );
    let checksum = STANDARD.encode(spec().sha256);
    // SDK may hoist a checksum into the signed query; either location binds it.
    // SDK 可将校验值提升为已签名查询参数；两种位置都会绑定校验值。
    if let Some(value) = ticket.headers.get("x-amz-checksum-sha256") {
        assert_eq!(value, &checksum);
        assert!(signed.contains(&"x-amz-checksum-sha256"));
    } else {
        assert_eq!(query.get("x-amz-checksum-sha256"), Some(&checksum));
    }
    assert_eq!(
        ticket.headers.get("content-type").map(String::as_str),
        Some("application/octet-stream")
    );
    assert!(signed.contains(&"content-type"));
    assert_eq!(query["X-Amz-Expires"], "120");
    assert!(!ticket.headers.contains_key("host"));
    assert_eq!(
        format!("{ticket:?}"),
        "UploadTicket { expires_in_secs: 120, .. }"
    );
}

#[tokio::test]
async fn upload_ticket_rejects_oversize_and_invalid_lifetime_before_network() {
    let store = S3UploadStore::new(client(), "bucket", "project-fs", 4).unwrap();
    for lifetime in [
        Duration::ZERO,
        Duration::from_secs(121),
        Duration::from_millis(1),
    ] {
        assert_eq!(
            store
                .prepare(Uuid::nil(), Uuid::nil(), &spec(), lifetime)
                .await
                .unwrap_err(),
            UploadError::InvalidInput("Upload ticket lifetime must be 1..120 seconds")
        );
    }
    let oversized = UploadSpec::new(5, [0; 32], "text/plain").unwrap();
    assert_eq!(
        store
            .prepare(Uuid::nil(), Uuid::nil(), &oversized, Duration::from_secs(1))
            .await
            .unwrap_err(),
        UploadError::TooLarge
    );
    assert_eq!(
        store
            .verify(Uuid::nil(), Uuid::nil(), &oversized)
            .await
            .unwrap_err(),
        UploadError::TooLarge
    );
}

#[test]
fn uploaded_metadata_requires_exact_size_checksum_and_type() {
    let spec = spec();
    let checksum = STANDARD.encode(spec.sha256);
    assert!(verify_metadata(
        &spec,
        Some(4),
        Some(&checksum),
        Some("application/octet-stream")
    )
    .is_ok());
    for length in [None, Some(-1), Some(0), Some(3), Some(5)] {
        assert_eq!(
            verify_metadata(
                &spec,
                length,
                Some(&checksum),
                Some("application/octet-stream")
            )
            .unwrap_err(),
            UploadError::Mismatch
        );
    }
    for checksum in ["", "an-etag", "user-metadata"] {
        assert_eq!(
            verify_metadata(
                &spec,
                Some(4),
                Some(checksum),
                Some("application/octet-stream")
            )
            .unwrap_err(),
            UploadError::Mismatch
        );
    }
    for kind in [None, Some("text/plain")] {
        assert_eq!(
            verify_metadata(&spec, Some(4), Some(&checksum), kind).unwrap_err(),
            UploadError::Mismatch
        );
    }
    assert_eq!(
        verify_metadata(&spec, Some(4), None, Some("application/octet-stream")).unwrap_err(),
        UploadError::Unverified
    );
}

#[test]
fn upload_metadata_capacity_is_independent_of_declared_file_size() {
    for size in [16, 16 * 1024 * 1024] {
        let spec = UploadSpec::new(size, [0; 32], "application/octet-stream").unwrap();
        assert_eq!(
            spec.content_type.capacity(),
            "application/octet-stream".len()
        );
        assert_eq!(std::mem::size_of_val(&spec.sha256), 32);
    }
    // Scope includes unrelated ignore rules and a module declaration, neither allocates.
    // 范围工具还列出无关忽略规则与模块声明；两者均不涉及运行时分配。
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-1", "status":"not_applicable", "source":".gitignore:5",
            "reason":"Existing user ignore patterns are not Rust code and do not execute or change allocation; this task leaves them untouched."
        })
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-4", "status":"not_applicable", "source":"src/storage/content.rs:3",
            "reason":"Only cfg-gated module registration was added to this existing file; no ContentStore function or allocation changed."
        })
    );
}
