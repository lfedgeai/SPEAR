//! Persistence, resource bounds and lifecycle regressions using real KV and local I/O.
//! 使用真实 KV 与本地 I/O 验证持久化、资源边界及生命周期。
use super::metadata::*;
use super::*;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::storage::{kv::KvStore, MemoryKvStore};

fn request(bytes: &[u8]) -> PutBlobRequest {
    PutBlobRequest {
        name: Some("binary\0name\n".into()),
        content_type: Some("application/octet-stream".into()),
        bytes: bytes.to_vec(),
        classification: BlobClassification {
            source: BlobSource::UserUploaded,
            kind: BlobKind::GenericFile,
            task_executable_types: Vec::new(),
        },
    }
}

async fn open(dir: &tempfile::TempDir, kv: Arc<dyn KvStore>) -> SharedBlobStore {
    local_fs_blob_store(
        dir.path().display().to_string(),
        Arc::new(ObjectConsumerRepository::new(kv)),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn objects_reopen_preserves_binary_metadata_and_lifecycle_without_sidecars() {
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(MemoryKvStore::new());
    let store = open(&dir, kv.clone()).await;
    let created = store.put_blob(request(b"exact\0bytes\n")).await.unwrap();
    store.retain_blob(&created.key).await.unwrap();
    store.pin_blob(&created.key).await.unwrap();
    drop(store);
    let store = open(&dir, kv.clone()).await;
    let meta = store.get_blob_metadata(&created.key).await.unwrap();
    assert_eq!(meta.name, Some("binary\0name\n".into()));
    assert_eq!(meta.ref_count, 1);
    assert!(meta.pinned);
    assert_eq!(
        store.get_blob(&created.key).await.unwrap().bytes,
        b"exact\0bytes\n"
    );
    assert!(!dir
        .path()
        .join(format!("{}.meta.json", created.key))
        .exists());
    assert_eq!(
        store.get_blob_range(&created.key, 5, 64).await.unwrap(),
        b"\0bytes\n"
    );
    assert_eq!(
        store
            .get_blob_range(&created.key, u64::MAX, 64)
            .await
            .unwrap(),
        b""
    );
    assert!(store.delete_blob(&created.key).await.is_err());
    assert!(kv
        .get(&format!("{PREFIX}{}", created.key))
        .await
        .unwrap()
        .is_some());
    println!(
        "\nUT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-427","status":"not_applicable",
            "source":"src/sms/blob_store.rs:BlobStore",
            "reason":"Trait declaration adds no capacity calculation; real range allocation is exercised through the concrete store in the paired resource test."
        })
    );
}

#[tokio::test]
async fn objects_first_activation_refuses_existing_content_and_unknown_layout() {
    for name in ["legacy.json", "blobs/00000000-0000-0000-0000-000000000001"] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"keep\0\n").unwrap();
        let kv = Arc::new(MemoryKvStore::new());
        let result = local_fs_blob_store(
            dir.path().display().to_string(),
            Arc::new(ObjectConsumerRepository::new(kv.clone())),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(std::fs::read(file).unwrap(), b"keep\0\n");
        assert!(kv.get(&LAYOUT_KEY.into()).await.unwrap().is_none());
    }
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(MemoryKvStore::new());
    kv.put(&LAYOUT_KEY.into(), &b"future\n".to_vec())
        .await
        .unwrap();
    assert!(local_fs_blob_store(
        dir.path().display().to_string(),
        Arc::new(ObjectConsumerRepository::new(kv.clone()))
    )
    .await
    .is_err());
    assert_eq!(
        kv.get(&LAYOUT_KEY.into()).await.unwrap().unwrap(),
        b"future\n"
    );
}

#[tokio::test]
async fn objects_pending_recovery_removes_only_unpublished_and_deleting_content() {
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(MemoryKvStore::new());
    let store = open(&dir, kv.clone()).await;
    let live = store.put_blob(request(b"live\0\n")).await.unwrap();
    let repo = ObjectMetadataRepository::new(kv.clone());
    for state in [State::Uploading, State::Deleting] {
        let created = store.put_blob(request(b"pending\n")).await.unwrap();
        let old = repo.get(&created.key).await.unwrap();
        let mut pending = old.clone();
        pending.state = state;
        repo.save(&pending, Some(&old)).await.unwrap();
    }
    // Unknown files are never adopted or guessed to be garbage.
    // 不接管未知文件，也不将其猜测为垃圾。
    std::fs::write(dir.path().join("unknown"), b"unknown\n").unwrap();
    drop(store);
    let store = open(&dir, kv.clone()).await;
    assert_eq!(
        store
            .list_blobs(Default::default())
            .await
            .unwrap()
            .total_count,
        1
    );
    assert_eq!(store.get_blob(&live.key).await.unwrap().bytes, b"live\0\n");
    assert_eq!(
        std::fs::read(dir.path().join("unknown")).unwrap(),
        b"unknown\n"
    );
    assert!(kv.scan_prefix(PENDING).await.unwrap().is_empty());
}

#[tokio::test]
async fn objects_concurrent_retain_is_serialized_and_corrupt_indexes_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(MemoryKvStore::new());
    let store = open(&dir, kv.clone()).await;
    let created = store.put_blob(request(b"protected\n")).await.unwrap();
    let mut tasks = Vec::new();
    for _ in 0..32 {
        let store = store.clone();
        let key = created.key.clone();
        tasks.push(tokio::spawn(async move {
            store.retain_blob(&key).await.unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(
        store
            .get_blob_metadata(&created.key)
            .await
            .unwrap()
            .ref_count,
        32
    );
    let record = ObjectMetadataRepository::new(kv.clone())
        .get(&created.key)
        .await
        .unwrap();
    kv.delete(&record.index()).await.unwrap();
    drop(store);
    assert!(local_fs_blob_store(
        dir.path().display().to_string(),
        Arc::new(ObjectConsumerRepository::new(kv))
    )
    .await
    .is_err());
    assert_eq!(
        std::fs::read(dir.path().join(created.key)).unwrap(),
        b"protected\n"
    );
}

#[tokio::test]
async fn objects_pages_and_ranges_have_bounded_retained_capacity() {
    let mut capacities = Vec::new();
    for total in [16usize, 256] {
        let dir = tempfile::tempdir().unwrap();
        let kv = Arc::new(MemoryKvStore::new());
        let store = open(&dir, kv).await;
        let mut keys = Vec::new();
        for _ in 0..total {
            keys.push(
                store
                    .put_blob(request(&vec![b'x'; total * 16]))
                    .await
                    .unwrap()
                    .key,
            );
        }
        let page = store
            .list_blobs(ListBlobsRequest {
                limit: Some(4),
                offset: Some(2),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(page.total_count, total);
        assert_eq!(page.items.len(), 4);
        let range = store.get_blob_range(&keys[0], 0, 16).await.unwrap();
        assert_eq!(range, vec![b'x'; 16]);
        assert!(range.capacity() <= 32);
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-428", "variant":if total == 16 {"control"} else {"stress"},
                "test":"objects_pages_and_ranges_have_bounded_retained_capacity",
                "demand":16, "sizing":total * 16, "metric":"capacity",
                "observed":range.capacity(), "status":"completed"
            })
        );
        capacities.push(page.items.capacity());
        assert!(page.items.capacity() <= 8);
        assert!(store
            .list_blobs(ListBlobsRequest {
                limit: Some(1001),
                ..Default::default()
            })
            .await
            .is_err());
        assert_eq!(
            store
                .list_blobs(ListBlobsRequest {
                    offset: Some(usize::MAX),
                    ..Default::default()
                })
                .await
                .unwrap()
                .total_count,
            total
        );
    }
    assert_eq!(capacities[0], capacities[1]);
}

#[tokio::test]
async fn objects_unknown_commit_blocks_consumers_and_reads_until_sync_recovers() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(super::test_kv::FaultKv::default());
    let consumers = Arc::new(ObjectConsumerRepository::new(kv.clone()));
    let store = local_fs_blob_store(dir.path().display().to_string(), consumers.clone())
        .await
        .unwrap();
    let created = store.put_blob(request(b"unknown\0\n")).await.unwrap();
    kv.unknown.store(true, Ordering::Release);
    assert!(store.pin_blob(&created.key).await.is_err());
    assert!(store.get_blob_metadata(&created.key).await.is_err());
    assert!(consumers.list_active_consumers(&created.key).await.is_err());
    assert!(store.delete_blob(&created.key).await.is_err());
    kv.sync_failed.store(false, Ordering::Release);
    assert!(store.get_blob_metadata(&created.key).await.unwrap().pinned);
    assert_eq!(
        store.get_blob(&created.key).await.unwrap().bytes,
        b"unknown\0\n"
    );
}

#[tokio::test]
async fn objects_cancelled_publication_retains_domain_guard_until_atomic_commit() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(super::test_kv::FaultKv::default());
    let consumers = Arc::new(ObjectConsumerRepository::new(kv.clone()));
    let store = local_fs_blob_store(dir.path().display().to_string(), consumers.clone())
        .await
        .unwrap();
    let created = store.put_blob(request(b"cancel\0\n")).await.unwrap();
    kv.pause.store(true, Ordering::Release);
    let task = {
        let store = store.clone();
        let key = created.key.clone();
        tokio::spawn(async move { store.retain_blob(&key).await })
    };
    kv.entered.notified().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert!(consumers.lifecycle.try_write().is_err());
    kv.resume.notify_one();
    assert_eq!(
        store
            .get_blob_metadata(&created.key)
            .await
            .unwrap()
            .ref_count,
        1
    );
    assert!(store.delete_blob(&created.key).await.is_err());
}

#[tokio::test]
async fn objects_rejected_delete_preserves_content_and_every_metadata_key() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(super::test_kv::FaultKv::default());
    let store = open(&dir, kv.clone()).await;
    let created = store.put_blob(request(b"reject\0\n")).await.unwrap();
    let before = kv.scan_prefix("object:").await.unwrap();
    kv.reject.store(true, Ordering::Release);
    assert!(store.delete_blob(&created.key).await.is_err());
    assert_eq!(kv.scan_prefix("object:").await.unwrap(), before);
    assert_eq!(
        store.get_blob(&created.key).await.unwrap().bytes,
        b"reject\0\n"
    );
}

#[tokio::test]
async fn objects_consumer_record_and_task_index_commit_atomically() {
    use crate::proto::sms::{
        task_executable_reference, Task, TaskExecutable, TaskExecutableReference,
        TaskObjectReference,
    };
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(super::test_kv::FaultKv::default());
    let consumers = Arc::new(ObjectConsumerRepository::new(kv.clone()));
    let store = local_fs_blob_store(dir.path().display().to_string(), consumers.clone())
        .await
        .unwrap();
    let object = store.put_blob(request(b"consumer\0\n")).await.unwrap();
    let task = Task {
        task_id: "consumer-task".into(),
        executable: Some(TaskExecutable {
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Object(
                    TaskObjectReference {
                        key: object.key.clone(),
                    },
                )),
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    kv.reject.store(true, Ordering::Release);
    assert!(consumers.sync_task_consumers(&task).await.is_err());
    assert!(kv.scan_prefix("object_consumer:").await.unwrap().is_empty());
    kv.reject.store(false, Ordering::Release);
    consumers.sync_task_consumers(&task).await.unwrap();
    assert_eq!(kv.scan_prefix("object_consumer:").await.unwrap().len(), 2);
    assert!(store.delete_blob(&object.key).await.is_err());
    assert_eq!(
        store.get_blob(&object.key).await.unwrap().bytes,
        b"consumer\0\n"
    );
    consumers
        .release_task_consumers(&task.task_id)
        .await
        .unwrap();
    store.delete_blob(&object.key).await.unwrap();
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn objects_rocksdb_reopen_keeps_authoritative_protection() {
    let dir = tempfile::tempdir().unwrap();
    let db = tempfile::tempdir().unwrap();
    let kv = Arc::new(crate::storage::kv::RocksDbKvStore::new(db.path()).unwrap());
    let store = open(&dir, kv.clone()).await;
    let created = store.put_blob(request(b"durable\0\n")).await.unwrap();
    store.pin_blob(&created.key).await.unwrap();
    drop(store);
    drop(kv);
    let store = open(
        &dir,
        Arc::new(crate::storage::kv::RocksDbKvStore::new(db.path()).unwrap()),
    )
    .await;
    assert!(store.get_blob_metadata(&created.key).await.unwrap().pinned);
    assert!(store.delete_blob(&created.key).await.is_err());
    assert_eq!(
        store.get_blob(&created.key).await.unwrap().bytes,
        b"durable\0\n"
    );
}
