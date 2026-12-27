use super::*;
use crate::sms::blob_store::*;

// Exercise the shared lifecycle with real local I/O; S3 transport has a live E2E.
// 用真实本地 I/O 验证共享生命周期；S3 传输由真实 E2E 验证。
pub(super) async fn test_store() -> (KvBlobStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let content = ContentStore::local(dir.path().to_str().unwrap())
        .await
        .unwrap();
    let consumers = Arc::new(ObjectConsumerRepository::new(Arc::new(
        crate::storage::MemoryKvStore::new(),
    )));
    let store = KvBlobStore::open(
        content,
        consumers,
        "blobs/".into(),
        BlobStoreStatus {
            backend: "rustfs-blobstore".into(),
            healthy: true,
            message: "test".into(),
        },
        64 * 1024 * 1024,
    )
    .await
    .unwrap();
    (store, dir)
}
#[tokio::test]
async fn rustfs_store_round_trips_blob_content_and_metadata() {
    let (store, _dir) = test_store().await;

    let created = store
        .put_blob(PutBlobRequest {
            name: Some("demo.wasm".to_string()),
            content_type: Some("application/wasm".to_string()),
            bytes: vec![1, 2, 3, 4],
            classification: crate::sms::blob_store::BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::ExecutableWasm,
                task_executable_types: vec![BlobExecutableType::Wasm],
            },
        })
        .await
        .expect("put should succeed");

    let content = store
        .get_blob(&created.key)
        .await
        .expect("get should succeed");
    let metadata = store
        .get_blob_metadata(&created.key)
        .await
        .expect("metadata should succeed");

    assert_eq!(content.bytes, vec![1, 2, 3, 4]);
    assert_eq!(content.content_type.as_deref(), Some("application/wasm"));
    assert_eq!(metadata.name.as_deref(), Some("demo.wasm"));
    assert_eq!(metadata.size, 4);
    assert_eq!(metadata.ref_count, 0);
    assert!(!metadata.pinned);
    assert_eq!(metadata.classification.source, BlobSource::UserUploaded);
    assert_eq!(
        metadata.classification.task_executable_types,
        vec![BlobExecutableType::Wasm]
    );
}

#[tokio::test]
async fn rustfs_store_lifecycle_changes_gate_delete() {
    let (store, _dir) = test_store().await;
    let created = store
        .put_blob(PutBlobRequest {
            name: Some("artifact.bin".to_string()),
            content_type: Some("application/octet-stream".to_string()),
            bytes: vec![7; 8],
            classification: crate::sms::blob_store::BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::GenericFile,
                task_executable_types: vec![
                    BlobExecutableType::Binary,
                    BlobExecutableType::Script,
                    BlobExecutableType::Container,
                    BlobExecutableType::Process,
                ],
            },
        })
        .await
        .expect("put should succeed");

    let retained = store
        .retain_blob(&created.key)
        .await
        .expect("retain should succeed");
    assert_eq!(retained.ref_count, 1);
    assert!(matches!(
        store.delete_blob(&created.key).await,
        Err(BlobStoreError::Conflict(
            "Referenced objects cannot be deleted"
        ))
    ));

    let released = store
        .release_blob(&created.key)
        .await
        .expect("release should succeed");
    assert_eq!(released.ref_count, 0);

    let pinned = store
        .pin_blob(&created.key)
        .await
        .expect("pin should succeed");
    assert!(pinned.pinned);
    assert!(matches!(
        store.delete_blob(&created.key).await,
        Err(BlobStoreError::Conflict("Pinned objects cannot be deleted"))
    ));

    store
        .unpin_blob(&created.key)
        .await
        .expect("unpin should succeed");
    store
        .delete_blob(&created.key)
        .await
        .expect("delete should succeed");
    assert!(matches!(
        store.get_blob_metadata(&created.key).await,
        Err(BlobStoreError::NotFound)
    ));
}

#[tokio::test]
async fn rustfs_store_initializes_bucket_once_and_lists_items() {
    let (store, _dir) = test_store().await;

    let first = store
        .put_blob(PutBlobRequest {
            name: Some("alpha.txt".to_string()),
            content_type: Some("text/plain".to_string()),
            bytes: b"alpha".to_vec(),
            classification: crate::sms::blob_store::BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::GenericFile,
                task_executable_types: vec![
                    BlobExecutableType::Binary,
                    BlobExecutableType::Script,
                    BlobExecutableType::Container,
                    BlobExecutableType::Process,
                ],
            },
        })
        .await
        .expect("first put should succeed");
    let second = store
        .put_blob(PutBlobRequest {
            name: Some("beta.txt".to_string()),
            content_type: Some("text/plain".to_string()),
            bytes: b"beta".to_vec(),
            classification: crate::sms::blob_store::BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::GenericFile,
                task_executable_types: vec![
                    BlobExecutableType::Binary,
                    BlobExecutableType::Script,
                    BlobExecutableType::Container,
                    BlobExecutableType::Process,
                ],
            },
        })
        .await
        .expect("second put should succeed");

    let page = store
        .list_blobs(ListBlobsRequest {
            query: Some("beta".to_string()),
            limit: Some(10),
            offset: Some(0),
            ..Default::default()
        })
        .await
        .expect("list should succeed");
    let status = store.status().await.expect("status should succeed");

    assert_eq!(page.total_count, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].key, second.key);
    assert!(status.healthy);
    assert_eq!(store.status().await.unwrap(), status);
    assert_ne!(first.key, second.key);
}

#[tokio::test]
async fn rustfs_store_list_filters_by_usage_and_source() {
    let (store, _dir) = test_store().await;

    let _ = store
        .put_blob(PutBlobRequest {
            name: Some("tool.wasm".to_string()),
            content_type: Some("application/wasm".to_string()),
            bytes: vec![1],
            classification: crate::sms::blob_store::BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::ExecutableWasm,
                task_executable_types: vec![BlobExecutableType::Wasm],
            },
        })
        .await
        .expect("put wasm should succeed");
    let artifact = store
        .put_blob(PutBlobRequest {
            name: Some("semantic.json".to_string()),
            content_type: Some("application/json".to_string()),
            bytes: br#"{"ok":true}"#.to_vec(),
            classification: crate::sms::blob_store::BlobClassification {
                source: BlobSource::ExecutionArtifact,
                kind: BlobKind::CaptureArtifact,
                task_executable_types: Vec::new(),
            },
        })
        .await
        .expect("put artifact should succeed");

    let executable_page = store
        .list_blobs(ListBlobsRequest {
            usage: Some(crate::sms::blob_store::BlobUsage::TaskExecutable),
            ..Default::default()
        })
        .await
        .expect("usage list should succeed");
    let artifact_page = store
        .list_blobs(ListBlobsRequest {
            source: Some(BlobSource::ExecutionArtifact),
            ..Default::default()
        })
        .await
        .expect("source list should succeed");

    assert_eq!(executable_page.total_count, 1);
    assert_eq!(artifact_page.total_count, 1);
    assert_eq!(artifact_page.items[0].key, artifact.key);
}
