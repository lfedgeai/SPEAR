use super::*;

async fn temp_store() -> SharedBlobStore {
    local_fs_blob_store(
        std::env::temp_dir()
            .join(format!("spear-local-fs-blobstore-{}", Uuid::new_v4()))
            .to_string_lossy()
            .to_string(),
        std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
            std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
        )),
    )
    .await
    .expect("initialize test Objects store")
}

#[tokio::test]
async fn local_store_round_trips_blob_content_and_metadata() {
    let store = temp_store().await;
    let created = store
        .put_blob(PutBlobRequest {
            name: Some("demo.wasm".to_string()),
            content_type: Some("application/wasm".to_string()),
            bytes: vec![1, 2, 3],
            classification: BlobClassification {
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
    let meta = store
        .get_blob_metadata(&created.key)
        .await
        .expect("meta should succeed");

    assert_eq!(content.bytes, vec![1, 2, 3]);
    assert_eq!(content.content_type.as_deref(), Some("application/wasm"));
    assert_eq!(meta.name.as_deref(), Some("demo.wasm"));
    assert_eq!(meta.size, 3);
    assert_eq!(meta.classification.source, BlobSource::UserUploaded);
    assert_eq!(meta.classification.kind, BlobKind::ExecutableWasm);
    assert_eq!(
        meta.classification.task_executable_types,
        vec![BlobExecutableType::Wasm]
    );
}

#[tokio::test]
async fn local_store_lifecycle_changes_gate_delete() {
    let store = temp_store().await;
    let created = store
        .put_blob(PutBlobRequest {
            name: Some("demo.bin".to_string()),
            content_type: Some("application/octet-stream".to_string()),
            bytes: vec![9; 8],
            classification: BlobClassification {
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
async fn local_store_list_filters_by_usage_and_source() {
    let store = temp_store().await;
    let _ = store
        .put_blob(PutBlobRequest {
            name: Some("tool.wasm".to_string()),
            content_type: Some("application/wasm".to_string()),
            bytes: vec![1, 2],
            classification: BlobClassification {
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
            classification: BlobClassification {
                source: BlobSource::ExecutionArtifact,
                kind: BlobKind::CaptureArtifact,
                task_executable_types: Vec::new(),
            },
        })
        .await
        .expect("put artifact should succeed");

    let executable_page = store
        .list_blobs(ListBlobsRequest {
            usage: Some(BlobUsage::TaskExecutable),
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
    assert_eq!(
        executable_page.items[0].classification.kind,
        BlobKind::ExecutableWasm
    );
    assert_eq!(artifact_page.total_count, 1);
    assert_eq!(artifact_page.items[0].key, artifact.key);
}
