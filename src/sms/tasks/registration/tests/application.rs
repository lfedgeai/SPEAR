//! Exercise registration and real derived collaborators without an SMS server.
//! 不启动 SMS 服务器，验证注册与真实派生协作者。
use super::*;
use crate::proto::sms::{Node, TaskReadiness};
use crate::sms::admin_credentials::AdminCredentialsState;
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::placement::{planner::PlacementPlanner, state::PlacementState};
use crate::sms::services::{
    node_service::NodeService, resource_service::ResourceService,
    task_assignment_service::TaskAssignmentService,
};
use crate::sms::task_operational_state::{
    KvTaskOperationalStateRepository, TaskOperationalStateService, TaskOperationalStateValidator,
};
use std::sync::atomic::Ordering;
use std::time::Duration;

async fn application(
    kv: Arc<FaultKv>,
) -> (RegisterTask, Arc<TaskAssignmentService>, tempfile::TempDir) {
    let writes = fixture(kv.clone());
    let root = tempfile::tempdir().unwrap();
    let blobs = crate::sms::blob_store::local_fs_blob_store(
        root.path().to_str().unwrap(),
        writes.consumers.clone(),
    )
    .await
    .unwrap();
    let state = TaskOperationalStateService::new(
        TaskOperationalStateValidator::new(
            blobs,
            Arc::new(AdminCredentialsState::new(kv.clone()).await.unwrap()),
        ),
        Arc::new(KvTaskOperationalStateRepository::new(kv.clone())),
    );
    let nodes = Arc::new(RwLock::new(NodeService::new()));
    nodes
        .write()
        .await
        .register_node(Node {
            uuid: "node".into(),
            ip_address: "127.0.0.1".into(),
            port: 1,
            status: "online".into(),
            last_heartbeat: chrono::Utc::now().timestamp(),
            ..Default::default()
        })
        .await
        .unwrap();
    let index = Arc::new(InstanceExecutionIndex::new(kv, 1000, 60_000));
    let planner = PlacementPlanner::new(
        nodes.clone(),
        Arc::new(ResourceService::new()),
        Arc::new(PlacementState::new()),
        index,
        60,
    );
    let assignments = Arc::new(TaskAssignmentService::new());
    let placement = TaskPlacement::new(planner, state, assignments.clone(), nodes);
    (RegisterTask { writes, placement }, assignments, root)
}

#[tokio::test]
async fn registration_refreshes_state_and_assignments_after_durable_commit() {
    let kv = Arc::new(FaultKv::default());
    let (app, assignments, _root) = application(kv.clone()).await;
    let mut request = input(&app.writes).await;
    request.executable = None;
    let task = app.execute(request).await.unwrap();
    assert_eq!(
        app.writes
            .task_repository
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task.clone())
    );
    let state = KvTaskOperationalStateRepository::new(kv)
        .get_state(&task.task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.readiness, TaskReadiness::Ready as i32);
    let actual = assignments.list_task_assignments(&task.task_id).await;
    assert_eq!(actual.len(), 1);
    assert_eq!(actual[0].task_id, task.task_id);
    assert_eq!(actual[0].node_uuid, "node");
    assert_eq!(actual[0].desired_instances, 1);
}

#[tokio::test]
async fn failed_state_persistence_does_not_rollback_registration_or_placement() {
    let kv = Arc::new(FaultKv::default());
    let (app, assignments, _root) = application(kv.clone()).await;
    let mut request = input(&app.writes).await;
    request.executable = None;
    *kv.fail_prefix.lock().unwrap() = Some("task:operational_state:");
    let task = app.execute(request).await.unwrap();
    assert_eq!(
        app.writes
            .task_repository
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert_eq!(
        assignments.list_task_assignments(&task.task_id).await.len(),
        1
    );
    let repo = KvTaskOperationalStateRepository::new(kv.clone());
    assert!(repo.get_state(&task.task_id).await.unwrap().is_none());
    *kv.fail_prefix.lock().unwrap() = None;
    app.placement.reconcile(&task).await.unwrap();
    assert_eq!(
        repo.get_state(&task.task_id)
            .await
            .unwrap()
            .unwrap()
            .readiness,
        TaskReadiness::Ready as i32
    );
}

#[tokio::test]
async fn missing_dependency_is_persisted_but_never_assigned() {
    let kv = Arc::new(FaultKv::default());
    let (app, assignments, _root) = application(kv.clone()).await;
    let request = input(&app.writes).await;
    let task = app.execute(request).await.unwrap();
    assert_eq!(
        app.writes
            .task_repository
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert!(assignments
        .list_task_assignments(&task.task_id)
        .await
        .is_empty());
    let state = KvTaskOperationalStateRepository::new(kv)
        .get_state(&task.task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.readiness, TaskReadiness::Blocked as i32);
    assert!(state.bootstrap_blocked);
}

#[tokio::test]
async fn failed_placement_keeps_registration_and_reconciliation_recovers() {
    let kv = Arc::new(FaultKv::default());
    let (app, assignments, _root) = application(kv.clone()).await;
    let mut request = input(&app.writes).await;
    request.executable = None;
    kv.fail_index_read.store(true, Ordering::Release);
    let task = app.execute(request).await.unwrap();
    assert_eq!(
        app.writes
            .task_repository
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert!(assignments
        .list_task_assignments(&task.task_id)
        .await
        .is_empty());
    kv.fail_index_read.store(false, Ordering::Release);
    app.placement.reconcile(&task).await.unwrap();
    let actual = assignments.list_task_assignments(&task.task_id).await;
    assert_eq!(actual.len(), 1);
    assert_eq!(actual[0].desired_instances, 1);
    assert_eq!(actual[0].node_uuid, "node");
}

#[tokio::test]
async fn mandatory_failure_never_starts_derived_refresh() {
    let kv = Arc::new(FaultKv::default());
    let (app, assignments, _root) = application(kv.clone()).await;
    let mut request = input(&app.writes).await;
    request.executable = None;
    *kv.fail_prefix.lock().unwrap() = Some("task:snapshot:");
    assert!(matches!(
        app.execute(request).await,
        Err(RegistrationError::Snapshot(_))
    ));
    assert!(kv
        .keys_with_prefix("task:operational_state:")
        .await
        .unwrap()
        .is_empty());
    assert!(assignments.list_node_assignments("node").await.is_empty());
}

#[tokio::test]
async fn derived_refresh_does_not_hold_authoritative_write_locks() {
    let kv = Arc::new(FaultKv::default());
    let (app, assignments, _root) = application(kv.clone()).await;
    let mut request = input(&app.writes).await;
    request.executable = None;
    kv.pause_state.store(true, Ordering::Release);
    let running = app.clone();
    let caller = tokio::spawn(async move { running.execute(request).await });
    tokio::time::timeout(Duration::from_secs(2), kv.entered.notified())
        .await
        .unwrap();
    // A paused derived write must not retain either authoritative lock.
    // 暂停的派生写入不得继续占有任何权威写锁。
    assert!(app.writes.projects.membership.try_write().is_ok());
    assert!(app.writes.registry.try_write().is_ok());
    kv.resume.notify_one();
    let task = caller.await.unwrap().unwrap();
    assert_eq!(
        assignments.list_task_assignments(&task.task_id).await.len(),
        1
    );
}
