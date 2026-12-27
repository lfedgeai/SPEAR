//! Current task repository contracts / 当前 Task 仓储契约。
use super::*;
use crate::proto::sms::{
    task_executable_reference, ExecutableType, TaskExecutable, TaskExecutableReference,
    TaskSchedulingStrategy, TaskStatus, TaskUriReference,
};
use crate::storage::MemoryKvStore;

fn test_task(task_id: &str, endpoint: &str) -> Task {
    Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: task_id.to_string(),
        name: format!("task-{task_id}"),
        description: "demo".to_string(),
        status: TaskStatus::Registered as i32,
        priority: 0,
        endpoint: endpoint.to_string(),
        version: "v1".to_string(),
        capabilities: vec!["echo".to_string()],
        registered_at: 1,
        last_heartbeat: 1,
        metadata: Default::default(),
        config: Default::default(),
        executable: Some(TaskExecutable {
            r#type: ExecutableType::Process as i32,
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Uri(TaskUriReference {
                    uri: "file:///tmp/demo.wasm".to_string(),
                })),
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
async fn task_repository_round_trips_snapshots() {
    let repo = TaskRepository::new(Arc::new(MemoryKvStore::new()));
    let task = test_task("task-1", "echo");

    repo.upsert_task(&task).await.expect("upsert task");

    let tasks = repo.list_tasks().await.expect("list tasks");
    assert_eq!(tasks, vec![task]);
}

#[tokio::test]
async fn task_repository_deletes_snapshots() {
    let repo = TaskRepository::new(Arc::new(MemoryKvStore::new()));
    let task = test_task("task-1", "echo");
    repo.upsert_task(&task).await.expect("upsert task");

    let deleted = repo.delete_task(&task.task_id).await.expect("delete task");

    assert!(deleted);
    assert!(repo.list_tasks().await.expect("list tasks").is_empty());
}

#[tokio::test]
async fn task_repository_get_and_exists_follow_snapshot_lifecycle() {
    let repo = TaskRepository::new(Arc::new(MemoryKvStore::new()));
    let task = test_task("task-1", "echo");

    assert!(!repo.task_exists(&task.task_id).await.expect("check exists"));
    assert!(repo
        .get_task(&task.task_id)
        .await
        .expect("get task")
        .is_none());

    repo.upsert_task(&task).await.expect("upsert task");

    assert!(repo.task_exists(&task.task_id).await.expect("check exists"));
    assert_eq!(
        repo.get_task(&task.task_id).await.expect("get task"),
        Some(task.clone())
    );

    repo.delete_task(&task.task_id).await.expect("delete task");

    assert!(!repo.task_exists(&task.task_id).await.expect("check exists"));
    assert!(repo
        .get_task(&task.task_id)
        .await
        .expect("get task")
        .is_none());
}

#[tokio::test]
async fn task_repository_resolves_persisted_endpoint_index() {
    let repo = TaskRepository::new(Arc::new(MemoryKvStore::new()));
    let task = test_task("task-1", "Echo_01");
    repo.upsert_task(&task).await.expect("upsert task");

    let persisted = repo
        .get_task(&task.task_id)
        .await
        .expect("get task")
        .expect("persisted task");
    assert_eq!(persisted.endpoint, "echo_01");

    let resolved = repo
        .resolve_routable_task_by_endpoint("echo_01")
        .await
        .expect("resolve endpoint");
    assert_eq!(
        resolved.map(|task| task.task_id),
        Some("task-1".to_string())
    );

    repo.delete_task(&task.task_id).await.expect("delete task");
    assert!(repo
        .resolve_routable_task_by_endpoint("echo_01")
        .await
        .expect("resolve endpoint")
        .is_none());
}
