//! The public Task repository preserves current-record storage when renamed.
//! 公开 Task 仓储更名后保持当前记录的存储契约。

use std::sync::Arc;

use prost::Message;
use spear_next::proto::sms::Task;
use spear_next::sms::task_repository::TaskRepository;
use spear_next::storage::{kv::KvStore, MemoryKvStore};

#[tokio::test]
async fn task_repository_overwrites_current_record_with_unchanged_keys() {
    let kv = Arc::new(MemoryKvStore::new());
    let repository = TaskRepository::new(kv.clone());
    let mut task = Task {
        task_id: "task".into(),
        project_id: "project".into(),
        endpoint: "first".into(),
        ..Default::default()
    };
    repository.upsert_task(&task).await.unwrap();

    // A second repository uses the same records, not a separate in-memory copy.
    // 第二个仓储读取同一份记录，而非独立的内存副本。
    let reader = TaskRepository::new(kv.clone());
    assert_eq!(reader.get_task("task").await.unwrap(), Some(task.clone()));
    task.name = "updated".into();
    task.endpoint = "second".into();
    repository.upsert_task(&task).await.unwrap();

    assert_eq!(reader.list_tasks().await.unwrap(), vec![task.clone()]);
    assert_eq!(
        reader.resolve_task_by_endpoint("second").await.unwrap(),
        Some(task.clone())
    );
    assert!(reader
        .resolve_task_by_endpoint("first")
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        kv.get(&"task:snapshot:task".into()).await.unwrap(),
        Some(task.encode_to_vec())
    );
    assert_eq!(
        kv.get(&"task:endpoint:second".into()).await.unwrap(),
        Some(b"task".to_vec())
    );
    let mut keys = kv.keys_with_prefix("task:").await.unwrap();
    keys.sort();
    assert_eq!(keys, vec!["task:endpoint:second", "task:snapshot:task"]);

    assert!(repository.delete_task("task").await.unwrap());
    assert!(reader.get_task("task").await.unwrap().is_none());
    assert!(kv.keys_with_prefix("task:").await.unwrap().is_empty());
}
