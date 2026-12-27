//! Real task collaborators with deterministic storage failure and cancellation boundaries.
//! 使用真实 Task 协作者，确定性控制存储失败和取消边界。
use super::*;
use crate::proto::sms::{
    task_executable_reference::Target, TaskExecutable, TaskExecutableReference, TaskObjectReference,
};
use crate::sms::admin_credentials::AdminCredentialsState;
use crate::sms::mailbox::repository_kv::KvMailboxRepository;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::sms::placement::{planner::PlacementPlanner, state::PlacementState};
use crate::sms::services::{
    node_service::NodeService, resource_service::ResourceService,
    task_assignment_service::TaskAssignmentService,
};
use crate::sms::task_operational_state::{
    KvTaskOperationalStateRepository, TaskOperationalStateService,
};
use crate::sms::task_repository::TaskRepository;
use crate::storage::kv::{KvStore, MemoryKvStore};
use std::sync::atomic::Ordering;
use tokio::sync::RwLock;

mod fault_kv;
mod recovery;
use fault_kv::FaultKv;

async fn fixture(kv: Arc<dyn KvStore>) -> (TaskLifecycle, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let consumers = Arc::new(ObjectConsumerRepository::new(kv.clone()));
    let blobs = crate::sms::blob_store::local_fs_blob_store(
        root.path().to_str().unwrap(),
        consumers.clone(),
    )
    .await
    .unwrap();
    let snapshots = Arc::new(TaskRepository::new(kv.clone()));
    let tasks = TaskDomainContext::new(
        Arc::new(RwLock::new(TaskRegistry::new())),
        snapshots.clone(),
        Arc::new(KvTaskOperationalStateRepository::new(kv.clone())),
        consumers,
        blobs,
        Arc::new(AdminCredentialsState::new(kv.clone()).await.unwrap()),
    );
    let nodes = Arc::new(RwLock::new(NodeService::new()));
    let index = Arc::new(InstanceExecutionIndex::new(kv.clone(), 1000, 60_000));
    let placement = TaskPlacement::new(
        PlacementPlanner::new(
            nodes.clone(),
            Arc::new(ResourceService::new()),
            Arc::new(PlacementState::new()),
            index.clone(),
            60,
        ),
        TaskOperationalStateService::new(
            tasks.operational_state_validator.clone(),
            tasks.operational_state_repository.clone(),
        ),
        Arc::new(TaskAssignmentService::new()),
        nodes,
    );
    let mailbox = Arc::new(MailboxServiceImpl::new(
        Arc::new(KvMailboxRepository::new(kv.clone())),
        snapshots,
        index.clone(),
    ));
    (
        TaskLifecycle::new(
            tasks,
            Arc::new(ProjectRepository::new(kv)),
            index,
            placement,
            mailbox,
        ),
        root,
    )
}

async fn seed(app: &TaskLifecycle, status: TaskStatus) -> Task {
    let task = Task {
        task_id: "task".into(),
        endpoint: "endpoint".into(),
        status: status as i32,
        project_id: app
            .projects
            .create("Project", "", "")
            .await
            .unwrap()
            .project_id,
        executable: Some(TaskExecutable {
            reference: Some(TaskExecutableReference {
                target: Some(Target::Object(TaskObjectReference {
                    key: "object".into(),
                })),
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    app.restore(&mut *app.tasks.registry.write().await, &task)
        .await
        .unwrap();
    task
}

#[tokio::test]
async fn completion_requires_deletion_intent_without_touching_index() {
    let kv = Arc::new(FaultKv::default());
    let (app, _root) = fixture(kv.clone()).await;
    let task = seed(&app, TaskStatus::Registered).await;
    kv.reject_index.store(true, Ordering::Release);
    assert!(matches!(
        app.complete_deletion(task.task_id.clone()).await.unwrap(),
        DeletionCompletion::NotDeleting
    ));
    assert_eq!(
        app.tasks
            .task_repository
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task)
    );
}

#[tokio::test]
async fn deletion_is_idempotent_and_late_observations_cannot_resurrect() {
    let (app, _root) = fixture(Arc::new(MemoryKvStore::new())).await;
    seed(&app, TaskStatus::Registered).await;
    assert!(matches!(
        app.request_deletion("task".into(), "requested".into(), true)
            .await
            .unwrap(),
        DeletionOutcome::Deleted
    ));
    assert!(matches!(
        app.complete_deletion("task".into()).await.unwrap(),
        DeletionCompletion::AlreadyDeleted
    ));
    for observation in [
        TaskObservation::Status {
            status: TaskStatus::Registered as i32,
            updated_at: 42,
        },
        TaskObservation::Result {
            uri: "result".into(),
            status: "done".into(),
            completed_at: 43,
            metadata: HashMap::new(),
        },
    ] {
        assert!(app
            .observe("task".into(), observation)
            .await
            .unwrap()
            .is_none());
    }
    assert!(app
        .tasks
        .task_repository
        .get_task("task")
        .await
        .unwrap()
        .is_none());
    assert!(app
        .tasks
        .registry
        .read()
        .await
        .get_task("task")
        .await
        .unwrap()
        .is_none());
    assert!(app
        .tasks
        .object_consumer_repository
        .list_active_consumers("object")
        .await
        .unwrap()
        .is_empty());
    assert!(app
        .tasks
        .task_repository
        .pending_deletion_cleanup()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn observations_preserve_deleting_and_merge_current_results() {
    let (app, _root) = fixture(Arc::new(MemoryKvStore::new())).await;
    seed(&app, TaskStatus::Deleting).await;
    let task = app
        .observe(
            "task".into(),
            TaskObservation::Status {
                status: TaskStatus::Registered as i32,
                updated_at: 42,
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, TaskStatus::Deleting as i32);
    assert_eq!(task.last_heartbeat, 42);
    for uri in ["first", "second", "first"] {
        app.observe(
            "task".into(),
            TaskObservation::Result {
                uri: uri.into(),
                status: "done".into(),
                completed_at: 43,
                metadata: HashMap::new(),
            },
        )
        .await
        .unwrap();
    }
    let task = app
        .tasks
        .task_repository
        .get_task("task")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.result_uris, ["first", "second"]);
    assert_eq!(task.last_result_uri, "first");
    assert_eq!(task.last_result_status, "done");
    assert_eq!(task.last_completed_at, 43);
    assert_eq!(task.status, TaskStatus::Deleting as i32);
}

#[tokio::test]
async fn delete_or_sync_failure_restores_snapshot_endpoint_and_protection() {
    for sync_failure in [false, true] {
        let kv = Arc::new(FaultKv::default());
        let (app, _root) = fixture(kv.clone()).await;
        let task = seed(&app, TaskStatus::Deleting).await;
        if sync_failure {
            kv.fail_sync.store(true, Ordering::Release);
        } else {
            kv.fail_delete.store(true, Ordering::Release);
        }
        assert!(app.complete_deletion("task".into()).await.is_err());
        assert_eq!(
            app.tasks.task_repository.get_task("task").await.unwrap(),
            Some(task.clone())
        );
        assert_eq!(
            app.tasks
                .task_repository
                .resolve_task_by_endpoint("endpoint")
                .await
                .unwrap(),
            Some(task)
        );
        assert_eq!(
            app.tasks
                .object_consumer_repository
                .list_active_consumers("object")
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(app
            .complete_deletion("task".into())
            .await
            .unwrap()
            .is_complete());
    }
}

#[tokio::test]
async fn release_failure_keeps_durable_retry_without_resurrection() {
    let kv = Arc::new(FaultKv::default());
    let (app, _root) = fixture(kv.clone()).await;
    seed(&app, TaskStatus::Deleting).await;
    kv.fail_release.store(true, Ordering::Release);
    assert!(app.complete_deletion("task".into()).await.is_err());
    assert!(app
        .tasks
        .task_repository
        .get_task("task")
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        app.tasks
            .task_repository
            .pending_deletion_cleanup()
            .await
            .unwrap(),
        ["task"]
    );
    assert_eq!(
        app.tasks
            .object_consumer_repository
            .list_active_consumers("object")
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(app
        .complete_deletion("task".into())
        .await
        .unwrap()
        .is_complete());
    assert!(app
        .tasks
        .task_repository
        .pending_deletion_cleanup()
        .await
        .unwrap()
        .is_empty());
    assert!(app
        .tasks
        .object_consumer_repository
        .list_active_consumers("object")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn cancelled_completion_retains_locks_until_write_finishes() {
    let kv = Arc::new(FaultKv::default());
    let (app, _root) = fixture(kv.clone()).await;
    seed(&app, TaskStatus::Deleting).await;
    kv.pause_delete.store(true, Ordering::Release);
    let running = app.clone();
    let caller = tokio::spawn(async move { running.complete_deletion("task".into()).await });
    tokio::time::timeout(std::time::Duration::from_secs(2), kv.entered.notified())
        .await
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert!(app.tasks.registry.try_write().is_err());
    assert!(app.projects.membership.try_write().is_err());
    let observer = app.clone();
    let late = tokio::spawn(async move {
        observer
            .observe(
                "task".into(),
                TaskObservation::Status {
                    status: TaskStatus::Registered as i32,
                    updated_at: 42,
                },
            )
            .await
    });
    kv.resume.notify_one();
    // Joining through the same lock observes the worker's completed authoritative writes.
    // 通过同一把锁等待，观测 worker 已完成的权威写入。
    let registry = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        app.tasks.registry.write(),
    )
    .await
    .unwrap();
    assert!(registry.get_task("task").await.unwrap().is_none());
    drop(registry);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(2), late)
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .is_none()
    );
    assert!(app
        .tasks
        .task_repository
        .get_task("task")
        .await
        .unwrap()
        .is_none());
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn missing_observation_allocation_ignores_identifier_capacity() {
    use crate::storage::kv::allocation_tests::measure;
    let (app, _root) = fixture(Arc::new(MemoryKvStore::new())).await;
    app.observe(
        "missing".into(),
        TaskObservation::Status {
            status: 0,
            updated_at: 1,
        },
    )
    .await
    .unwrap();
    let mut measured = Vec::new();
    for (variant, capacity) in [("control", 7), ("stress", 256)] {
        let mut id = String::with_capacity(capacity);
        id.push_str("missing");
        let demand = id.len();
        let sizing = id.capacity();
        let (result, observed) = measure(app.observe(
            id,
            TaskObservation::Status {
                status: 0,
                updated_at: 1,
            },
        ))
        .await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-731", "variant":variant,
                "test":"missing_observation_allocation_ignores_identifier_capacity",
                "demand":demand, "sizing":sizing, "metric":"bytes", "observed":observed, "status":"completed"
            })
        );
        assert!(result.unwrap().is_none());
        measured.push(observed);
    }
    // Key construction uses string length, never the caller's spare capacity.
    // 键构造使用字符串长度，不使用调用方预留容量。
    assert_eq!(measured[0], measured[1]);
}
