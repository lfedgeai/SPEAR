//! Domain integration contracts / 领域集成契约。

use super::cleanup_orphan_instances;
use crate::proto::sms::{Instance, InstanceStatus, Task, TaskStatus};
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::task_repository::TaskRepository;
use crate::storage::kv::MemoryKvStore;
use std::collections::HashMap;
use std::sync::Arc;

fn make_instance(instance_id: &str, task_id: &str, updated_at_ms: i64) -> Instance {
    Instance {
        instance_id: instance_id.to_string(),
        task_id: task_id.to_string(),
        node_uuid: "node-a".to_string(),
        status: InstanceStatus::Running as i32,
        created_at_ms: updated_at_ms,
        updated_at_ms,
        last_seen_ms: updated_at_ms,
        current_execution_id: String::new(),
        bootstrapped: false,
        metadata: HashMap::new(),
    }
}

fn make_task(task_id: &str) -> Task {
    let mut task = Task::default();
    task.task_id = task_id.to_string();
    task.name = task_id.to_string();
    task.status = TaskStatus::Active as i32;
    task.endpoint = format!("ep-{}", task_id);
    task.version = "v1".to_string();
    task.metadata = HashMap::new();
    task.config = HashMap::new();
    task.desired_replicas = 1;
    task
}

#[tokio::test]
async fn cleanup_orphan_instances_tombstones_missing_task_rows() {
    let repository_kv = Arc::new(MemoryKvStore::new());
    let task_repository = Arc::new(TaskRepository::new(repository_kv.clone()));
    task_repository
        .upsert_task(&make_task("task-live"))
        .await
        .unwrap();
    let idx = Arc::new(InstanceExecutionIndex::default());

    let live = make_instance("inst-live", "task-live", 100);
    idx.upsert_instance_record(live.clone()).await.unwrap();
    let orphan = make_instance("inst-orphan", "task-missing", 120);
    idx.upsert_instance_record(orphan.clone()).await.unwrap();

    let cleaned = cleanup_orphan_instances(task_repository, idx.clone())
        .await
        .unwrap();
    assert_eq!(cleaned, 1);
    assert!(idx.get_instance("inst-live").await.unwrap().is_some());
    assert!(idx.get_instance("inst-orphan").await.unwrap().is_none());
    let (live, _) = idx
        .list_task_instances("task-live", 200, 10, "")
        .await
        .unwrap();
    assert_eq!(live.len(), 1);
    let (orphan, _) = idx
        .list_task_instances("task-missing", 200, 10, "")
        .await
        .unwrap();
    assert!(orphan.is_empty());
}

/// Unrelated metadata must not size the task snapshot working set.
/// 无关元数据不应决定任务快照工作集的大小。
#[cfg(feature = "rocksdb")]
#[tokio::test(flavor = "current_thread")]
async fn cleanup_allocation_ignores_unrelated_metadata() {
    use crate::storage::kv::KvStore;

    let mut measurements = Vec::new();
    for (variant, unrelated) in [("control", 1), ("stress", 64)] {
        let kv = Arc::new(MemoryKvStore::new());
        let repository = Arc::new(TaskRepository::new(kv.clone()));
        repository.upsert_task(&make_task("live")).await.unwrap();
        for i in 0..unrelated {
            kv.put(&format!("unrelated:{i}"), &vec![0; 1024])
                .await
                .unwrap();
        }
        let index = Arc::new(InstanceExecutionIndex::default());
        let instance = make_instance("instance", "live", 100);
        index
            .upsert_instance_record(instance.clone())
            .await
            .unwrap();
        let demand = repository.list_tasks().await.unwrap().len();
        let sizing = kv.count().await.unwrap();
        cleanup_orphan_instances(repository.clone(), index.clone())
            .await
            .unwrap();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(
            cleanup_orphan_instances(repository, index.clone()),
        )
        .await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-637", "variant": variant,
                "test": "cleanup_allocation_ignores_unrelated_metadata",
                "demand": demand, "sizing": sizing, "metric": "bytes",
                "observed": observed, "status": "completed"
            })
        );
        assert_eq!(result.unwrap(), 0);
        assert_eq!(
            index.get_instance("instance").await.unwrap(),
            Some(instance)
        );
        assert!(observed > 0);
        measurements.push(observed);
    }
    // KvStore::scan_prefix returns only matching pairs, before snapshot decoding.
    // KvStore::scan_prefix 仅返回匹配键值对，再解码快照，无关记录不参与分配。
    assert_eq!(measurements[0], measurements[1]);
}

/// Point lookups allocate for one decoded task, not the whole repository.
/// 点查只为解码的单条任务分配，不加载整个仓库。
#[cfg(feature = "rocksdb")]
#[tokio::test(flavor = "current_thread")]
async fn task_exists_allocation_is_independent_of_repository_size() {
    let mut measurements = Vec::new();
    for (variant, count) in [("control", 2), ("stress", 64)] {
        let repository = Arc::new(TaskRepository::new(Arc::new(MemoryKvStore::new())));
        for i in 0..count {
            repository
                .upsert_task(&make_task(&format!("task-{i}")))
                .await
                .unwrap();
        }
        let id = "task-0";
        let demand = usize::from(repository.get_task(id).await.unwrap().is_some());
        let sizing = repository.list_tasks().await.unwrap().len();
        super::task_exists(repository.clone(), id).await.unwrap();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(super::task_exists(
            repository.clone(),
            id,
        ))
        .await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-638", "variant": variant,
                "test": "task_exists_allocation_is_independent_of_repository_size",
                "demand": demand, "sizing": sizing, "metric": "bytes",
                "observed": observed, "status": "completed"
            })
        );
        assert!(result.unwrap());
        assert!(!super::task_exists(repository, "missing").await.unwrap());
        assert!(observed > 0);
        measurements.push(observed);
    }
    // TaskRepository::get_task uses one KvStore::get and decodes only that value.
    // TaskRepository::get_task 仅调用一次 KvStore::get 并解码该值。
    assert_eq!(measurements[0], measurements[1]);
}
