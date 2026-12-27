//! Consumer relationship regressions / 消费者关系回归。
use super::*;
use crate::proto::sms::{
    task_executable_reference, ExecutableType, TaskExecutable, TaskExecutableReference,
    TaskObjectReference, TaskSchedulingStrategy, TaskStatus, TaskUriReference,
};
use crate::storage::MemoryKvStore;

fn task_with_object(task_id: &str, object_key: &str) -> Task {
    Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: task_id.to_string(),
        name: format!("task-{task_id}"),
        description: "demo".to_string(),
        status: TaskStatus::Registered as i32,
        priority: 0,
        endpoint: "demo-endpoint".to_string(),
        version: "v1".to_string(),
        capabilities: vec!["echo".to_string()],
        registered_at: 1,
        last_heartbeat: 1,
        metadata: Default::default(),
        config: Default::default(),
        executable: Some(TaskExecutable {
            r#type: ExecutableType::Wasm as i32,
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Object(
                    TaskObjectReference {
                        key: object_key.to_string(),
                    },
                )),
            }),
            name: "demo".to_string(),
            checksum_sha256: String::new(),
            args: Vec::new(),
            env: Default::default(),
        }),
        result_uris: Vec::new(),
        last_result_uri: String::new(),
        last_result_status: String::new(),
        last_completed_at: 0,
        last_result_metadata: Default::default(),
        deletion_requested_at: 0,
        deletion_reason: String::new(),
        desired_replicas: 1,
        scheduling_strategy: TaskSchedulingStrategy::Spread as i32,
    }
}

#[tokio::test]
async fn sync_task_consumers_persists_active_record() {
    let repo = KvObjectConsumerRepository::new(Arc::new(MemoryKvStore::new()));
    let task = task_with_object("task-1", "object-a");

    repo.sync_task_consumers(&task)
        .await
        .expect("sync task consumers");

    let active = repo
        .list_active_consumers("object-a")
        .await
        .expect("list consumers");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].consumer_id, "task-1");
    assert_eq!(active[0].task_status.as_deref(), Some("registered"));
}

#[tokio::test]
async fn sync_task_consumers_releases_stale_object_reference() {
    let repo = KvObjectConsumerRepository::new(Arc::new(MemoryKvStore::new()));
    let original = task_with_object("task-1", "object-a");
    repo.sync_task_consumers(&original)
        .await
        .expect("sync original");

    let mut moved = original.clone();
    moved.executable = Some(TaskExecutable {
        reference: Some(TaskExecutableReference {
            target: Some(task_executable_reference::Target::Object(
                TaskObjectReference {
                    key: "object-b".to_string(),
                },
            )),
        }),
        ..original.executable.clone().expect("executable")
    });
    repo.sync_task_consumers(&moved).await.expect("sync moved");

    assert!(repo
        .list_active_consumers("object-a")
        .await
        .expect("list object a")
        .is_empty());
    assert_eq!(
        repo.list_active_consumers("object-b")
            .await
            .expect("list object b")
            .len(),
        1
    );
}

#[tokio::test]
async fn release_task_consumers_marks_records_released_without_deleting_history() {
    let repo = KvObjectConsumerRepository::new(Arc::new(MemoryKvStore::new()));
    let task = task_with_object("task-1", "object-a");
    repo.sync_task_consumers(&task).await.expect("sync task");

    repo.release_task_consumers("task-1")
        .await
        .expect("release task consumers");

    assert!(repo
        .list_active_consumers("object-a")
        .await
        .expect("list active")
        .is_empty());
    let history = repo.list_consumers("object-a").await.expect("list history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].consumer_status, ObjectConsumerStatus::Released);
}

#[tokio::test]
async fn sync_task_consumers_ignores_uri_references() {
    let repo = KvObjectConsumerRepository::new(Arc::new(MemoryKvStore::new()));
    let mut task = task_with_object("task-1", "object-a");
    task.executable = Some(TaskExecutable {
        reference: Some(TaskExecutableReference {
            target: Some(task_executable_reference::Target::Uri(TaskUriReference {
                uri: "file:///tmp/demo.wasm".to_string(),
            })),
        }),
        ..task.executable.clone().expect("executable")
    });

    repo.sync_task_consumers(&task).await.expect("sync task");

    assert!(repo
        .list_active_consumers("object-a")
        .await
        .expect("list active")
        .is_empty());
}

#[tokio::test]
async fn released_consumer_protects_snapshot_until_durable_rollback() {
    use crate::sms::task_repository::TaskRepository;
    let kv = Arc::new(MemoryKvStore::new());
    let repo = KvObjectConsumerRepository::new(kv.clone());
    let snapshots = TaskRepository::new(kv);
    let task = task_with_object("task-1", "object-a");
    repo.sync_task_consumers(&task).await.unwrap();
    snapshots.upsert_task(&task).await.unwrap();
    repo.release_task_consumers(&task.task_id).await.unwrap();

    assert!(repo.has_active_consumers("object-a").await.unwrap());
    assert!(repo
        .delete_task_consumer_records(&task.task_id)
        .await
        .is_err());
    assert_eq!(repo.list_consumers("object-a").await.unwrap().len(), 1);
    snapshots.delete_task(&task.task_id).await.unwrap();
    assert!(!repo.has_active_consumers("object-a").await.unwrap());
    repo.delete_task_consumer_records(&task.task_id)
        .await
        .unwrap();
    assert!(repo.list_consumers("object-a").await.unwrap().is_empty());
}

#[tokio::test]
async fn missing_dependencies_remain_blocked_tasks_but_pending_objects_reject_consumers() {
    use crate::sms::blob_store::{local_fs_blob_store, metadata::*, *};
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(MemoryKvStore::new());
    let repo = Arc::new(KvObjectConsumerRepository::new(kv.clone()));
    let store = local_fs_blob_store(dir.path().display().to_string(), repo.clone())
        .await
        .unwrap();
    let missing = uuid::Uuid::new_v4().to_string();
    repo.sync_task_consumers(&task_with_object("missing-task", &missing))
        .await
        .unwrap();
    assert!(repo.has_active_consumers(&missing).await.unwrap());

    let object = store
        .put_blob(PutBlobRequest {
            bytes: b"protected\0\n".to_vec(),
            name: None,
            content_type: None,
            classification: BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::GenericFile,
                task_executable_types: Vec::new(),
            },
        })
        .await
        .unwrap();
    let old = repo.metadata.get_ready(&object.key).await.unwrap();
    let mut pending = old.clone();
    pending.state = State::Deleting;
    pending.revision += 1;
    repo.metadata.save(&pending, Some(&old)).await.unwrap();
    assert!(repo
        .sync_task_consumers(&task_with_object("pending-task", &object.key))
        .await
        .is_err());
    assert!(!repo.has_active_consumers(&object.key).await.unwrap());
    assert_eq!(
        std::fs::read(dir.path().join(&object.key)).unwrap(),
        b"protected\0\n"
    );
}
