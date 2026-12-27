//! Storage errors remain independent while SMS owns protocol classification.
//! 存储错误保持独立，协议分类由 SMS 负责。

use spear_next::sms::services::error::SmsError;
use spear_next::storage::kv::{serialization, KvError, KvStore, MemoryKvStore};
use std::error::Error;
use tonic::Code;

#[test]
fn kv_backend_source_survives_the_sms_boundary() {
    let error = KvError::backend("read", std::io::Error::other("disk failure"));
    let error = SmsError::from(error);
    let storage = error.source().unwrap().downcast_ref::<KvError>().unwrap();
    let cause = storage
        .source()
        .unwrap()
        .downcast_ref::<std::io::Error>()
        .unwrap();
    assert_eq!(cause.kind(), std::io::ErrorKind::Other);
    let status = tonic::Status::from(error);
    assert_eq!(status.code(), Code::Internal);
    assert_eq!(status.message(), "Storage error: read: disk failure");
}

#[test]
fn kv_errors_map_to_protocol_codes_without_changing_domain_errors() {
    for (error, code, message) in [
        (
            SmsError::from(KvError::InvalidArgument("cursor".into())),
            Code::InvalidArgument,
            "Invalid request: cursor",
        ),
        (
            SmsError::from(KvError::Configuration("backend".into())),
            Code::InvalidArgument,
            "Configuration error: backend",
        ),
        (
            SmsError::from(KvError::Unsupported("sync")),
            Code::Internal,
            "Unsupported storage operation: sync",
        ),
        (
            SmsError::NotFound("task".into()),
            Code::NotFound,
            "Not found: task",
        ),
        (
            SmsError::Conflict("endpoint".into()),
            Code::AlreadyExists,
            "Conflict: endpoint",
        ),
    ] {
        let status = tonic::Status::from(error);
        assert_eq!(status.code(), code);
        assert_eq!(status.message(), message);
    }
}

#[test]
fn kv_codec_keeps_serde_source_and_complete_error_text() {
    let error = serialization::deserialize::<serde_json::Value>(b"{").unwrap_err();
    assert!(matches!(error, KvError::Codec { .. }));
    assert!(error.source().unwrap().is::<serde_json::Error>());
    let status = tonic::Status::from(SmsError::from(error));
    assert_eq!(status.code(), Code::Internal);
    // serde_json's object parser requires a closing member or brace.
    // serde_json 对象解析要求后续成员或闭合大括号。
    assert_eq!(status.message(), "Serialization error: Failed to deserialize value: EOF while parsing an object at line 1 column 1");
}

#[tokio::test]
async fn kv_missing_and_invalid_page_are_distinct_outcomes() {
    let store = MemoryKvStore::new();
    assert_eq!(store.get(&"missing".into()).await.unwrap(), None);
    assert!(!store.delete(&"missing".into()).await.unwrap());
    let error = store
        .scan_prefix_page("prefix:", Some("other:"), 1, false)
        .await
        .unwrap_err();
    assert!(matches!(error, KvError::InvalidArgument(_)));
    let status = tonic::Status::from(SmsError::from(error));
    assert_eq!(status.code(), Code::InvalidArgument);
    assert_eq!(
        status.message(),
        "Invalid request: KV cursor is outside its prefix"
    );
}

#[tokio::test]
async fn kv_invalid_backend_is_configuration_not_serialization() {
    use spear_next::storage::{create_kv_store_from_config, KvStoreConfig};
    let mut config = KvStoreConfig::memory();
    config.backend = "unknown".into();
    assert!(matches!(
        create_kv_store_from_config(&config).await,
        Err(KvError::Configuration(_))
    ));
}

#[cfg(feature = "rocksdb")]
#[test]
fn kv_backend_open_preserves_io_source_and_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("not-directory");
    std::fs::write(&path, b"retained\0\n").unwrap();
    let error = spear_next::storage::RocksDbKvStore::new(&path).unwrap_err();
    assert!(matches!(error, KvError::Backend { .. }));
    assert!(error.source().unwrap().is::<std::io::Error>());
    assert_eq!(std::fs::read(&path).unwrap(), b"retained\0\n");
}

#[test]
fn kv_modules_have_no_application_or_protocol_dependency() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/storage");
    let mut pending = vec![root];
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            pending.extend(
                std::fs::read_dir(path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            for forbidden in ["crate::sms", "crate::spearlet", "tonic::", "axum::"] {
                assert!(
                    !source.contains(forbidden),
                    "{} references {forbidden}",
                    path.display()
                );
            }
        }
    }
}
