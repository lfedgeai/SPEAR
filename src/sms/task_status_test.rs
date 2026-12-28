//! Tests for runtime status updates and deletion lifecycle in SMS.
//! SMS 运行态更新与删除生命周期测试。
use tonic::Request;

use crate::config::base::StorageConfig;
use crate::proto::sms::{
    execution_index_service_server::ExecutionIndexService as ExecutionIndexServiceTrait,
    execution_registry_service_server::ExecutionRegistryService as ExecutionRegistryServiceTrait,
    instance_registry_service_server::InstanceRegistryService as InstanceRegistryServiceTrait,
    node_service_server::NodeService as NodeServiceTrait, task_executable_reference,
    task_placement_assignment_service_server::TaskPlacementAssignmentService as TaskPlacementAssignmentServiceTrait,
    task_service_server::TaskService as TaskServiceTrait, CompleteTaskDeletionRequest,
    DeleteExecutionRequest, DeleteTaskRequest, ExecutableType, GetExecutionRequest, GetTaskRequest,
    Instance, InstanceStatus, ListNodeTaskAssignmentsRequest, ListTaskInstancesRequest,
    ListTasksRequest, Node, RegisterNodeRequest, RegisterTaskRequest, ResolveEndpointRequest,
    TaskDependencyFailureClass, TaskExecutable, TaskExecutableReference, TaskPriority,
    TaskReadiness, TaskStatus, TaskUriReference, UpdateTaskStatusRequest,
};
use crate::sms::service::SmsServiceImpl;
use crate::sms::task_repository::TaskRepository;
use crate::sms::tasks::TaskRegistry;
use crate::storage::MemoryKvStore;
use std::sync::Arc;
use tempfile::tempdir;
use url::Url;
use uuid::Uuid;

fn get_task_view_task(response: &crate::proto::sms::GetTaskResponse) -> &crate::proto::sms::Task {
    response
        .item
        .as_ref()
        .and_then(|item| item.task.as_ref())
        .expect("get task should return task view")
}

fn get_task_view_operational_state(
    response: &crate::proto::sms::GetTaskResponse,
) -> &crate::proto::sms::TaskOperationalState {
    response
        .item
        .as_ref()
        .and_then(|item| item.operational_state.as_ref())
        .expect("get task should return operational state")
}

/// Both deletion paths preserve a failed execution with its original reconciliation reason.
/// 两条删除收口路径均保留失败执行及其原始收口原因。
fn assert_execution_reconciled_for_deletion(execution: &crate::proto::sms::Execution) {
    assert_eq!(
        execution.status,
        crate::proto::sms::ExecutionStatus::Failed as i32
    );
    assert!(execution.completed_at_ms >= execution.started_at_ms);
    assert!(execution.updated_at_ms > execution.started_at_ms);
    assert_eq!(
        execution
            .metadata
            .get("stale_running_reconciled")
            .map(String::as_str),
        Some("true")
    );
    // The live cleanup loop may finish before the RPC's eager reconciliation.
    // 活动的后台清理循环可能先于 RPC 的主动收口完成。
    let reason = execution
        .metadata
        .get("stale_running_reason")
        .map(String::as_str);
    assert!(
        matches!(reason, Some("task_deleting" | "task_deleted")),
        "unexpected deletion reconciliation reason: {reason:?}"
    );
}

async fn create_test_sms_service() -> SmsServiceImpl {
    let storage_config = StorageConfig {
        backend: "memory".to_string(),
        data_dir: "/tmp/test_sms".to_string(),
        max_cache_size_mb: 100,
    };
    SmsServiceImpl::with_storage_config(&storage_config)
        .await
        .unwrap()
}

/// Unregister must use the same active-instance gate as normal deletion.
/// 注销必须使用与正常删除相同的活跃实例检查。
#[tokio::test]
async fn unregister_reports_pending_while_instances_are_active() {
    let service = create_test_sms_service().await;
    let project = service.projects.create("test", "", "").await.unwrap();
    let registered = TaskServiceTrait::register_task(
        &service,
        Request::new(RegisterTaskRequest {
            project_id: project.project_id,
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .into_inner();
    let task_id = registered.task_id;
    let now = chrono::Utc::now().timestamp_millis();
    InstanceRegistryServiceTrait::report_instance(
        &service,
        Request::new(crate::proto::sms::InstanceObservation {
            sequence: 1,
            snapshot: Some(Instance {
                instance_id: Uuid::new_v4().to_string(),
                task_id: task_id.clone(),
                node_uuid: "node".into(),
                status: InstanceStatus::Running as i32,
                created_at_ms: now,
                updated_at_ms: now,
                last_seen_ms: now,
                ..Default::default()
            }),
        }),
    )
    .await
    .unwrap();
    let response = TaskServiceTrait::unregister_task(
        &service,
        Request::new(crate::proto::sms::UnregisterTaskRequest {
            task_id: task_id.clone(),
            reason: "requested".into(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(!response.success);
    assert_eq!(response.task_id, task_id);
    assert_eq!(
        response.message,
        "Task deletion requested; Task deletion pending: 1 active instance(s) still registered"
    );
    let task = service
        .tasks
        .test_task_repository()
        .get_task(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, TaskStatus::Deleting as i32);
    assert_eq!(task.desired_replicas, 0);
    assert_eq!(task.deletion_reason, "requested");
}

fn file_uri_for_path(path: &std::path::Path) -> String {
    Url::from_file_path(path).expect("file uri").to_string()
}

fn durable_test_task(task_id: &str, endpoint: &str, status: TaskStatus) -> crate::proto::sms::Task {
    crate::proto::sms::Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: task_id.to_string(),
        name: format!("task-{task_id}"),
        description: "durable".to_string(),
        status: status as i32,
        priority: TaskPriority::Normal as i32,
        endpoint: endpoint.to_string(),
        version: "v1".to_string(),
        capabilities: vec!["echo".to_string()],
        registered_at: 1,
        last_heartbeat: 1,
        metadata: Default::default(),
        config: Default::default(),
        executable: None,
        result_uris: Vec::new(),
        last_result_uri: String::new(),
        last_result_status: String::new(),
        last_completed_at: 0,
        last_result_metadata: Default::default(),
        deletion_requested_at: 0,
        deletion_reason: String::new(),
        desired_replicas: 1,
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
    }
}

#[tokio::test]
async fn test_update_task_status_active_then_inactive() {
    let sms_service = create_test_sms_service().await;

    let req = RegisterTaskRequest {
        project_id: sms_service
            .projects
            .create("test", "", "")
            .await
            .unwrap()
            .project_id,
        name: "echo".to_string(),
        description: "simple echo".to_string(),
        priority: TaskPriority::Normal as i32,
        endpoint: "echo".to_string(),
        version: "1.0.0".to_string(),
        capabilities: vec!["echo".to_string()],
        metadata: std::collections::HashMap::new(),
        config: std::collections::HashMap::new(),
        executable: None,
        desired_replicas: 1,
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
    };
    let resp = TaskServiceTrait::register_task(&sms_service, Request::new(req))
        .await
        .unwrap();
    let task_id = resp.get_ref().task_id.clone();

    let update_req = UpdateTaskStatusRequest {
        task_id: task_id.clone(),
        status: TaskStatus::Registered as i32,
        node_uuid: Uuid::new_v4().to_string(),
        status_version: 1,
        updated_at: chrono::Utc::now().timestamp(),
        reason: "registered".to_string(),
    };
    let update_resp = TaskServiceTrait::update_task_status(&sms_service, Request::new(update_req))
        .await
        .unwrap();
    assert!(update_resp.get_ref().success);

    let get_resp = TaskServiceTrait::get_task(
        &sms_service,
        Request::new(GetTaskRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap();
    let task = get_task_view_task(get_resp.get_ref());
    assert_eq!(task.status, TaskStatus::Registered as i32);

    let update_req2 = UpdateTaskStatusRequest {
        task_id: task_id.clone(),
        status: TaskStatus::Inactive as i32,
        node_uuid: Uuid::new_v4().to_string(),
        status_version: 2,
        updated_at: chrono::Utc::now().timestamp(),
        reason: "deactivate".to_string(),
    };
    let update_resp2 =
        TaskServiceTrait::update_task_status(&sms_service, Request::new(update_req2))
            .await
            .unwrap();
    assert!(update_resp2.get_ref().success);

    let get_resp2 = TaskServiceTrait::get_task(
        &sms_service,
        Request::new(GetTaskRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap();
    let task2 = get_task_view_task(get_resp2.get_ref());
    assert_eq!(task2.status, TaskStatus::Inactive as i32);

    let update_req3 = UpdateTaskStatusRequest {
        task_id: task_id.clone(),
        status: TaskStatus::Active as i32,
        node_uuid: Uuid::new_v4().to_string(),
        status_version: 3,
        updated_at: chrono::Utc::now().timestamp(),
        reason: "activate".to_string(),
    };
    let update_resp3 =
        TaskServiceTrait::update_task_status(&sms_service, Request::new(update_req3))
            .await
            .unwrap();
    assert!(update_resp3.get_ref().success);

    let get_resp3 = TaskServiceTrait::get_task(
        &sms_service,
        Request::new(GetTaskRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap();
    let task3 = get_task_view_task(get_resp3.get_ref());
    assert_eq!(task3.status, TaskStatus::Active as i32);
}

#[tokio::test]
async fn test_task_snapshots_survive_sms_restart() {
    let kv = Arc::new(MemoryKvStore::new());
    let repo: TaskRepository = TaskRepository::new(kv);
    let task = durable_test_task("task-1", "echo", TaskStatus::Registered);
    repo.upsert_task(&task).await.expect("persist task");

    let mut restored = TaskRegistry::new();
    let restored_count = restored
        .restore_persisted_tasks(repo.list_tasks().await.expect("list tasks"))
        .await
        .expect("restore tasks");

    assert_eq!(restored_count, 1);
    assert_eq!(
        restored
            .get_task("task-1")
            .await
            .expect("get task")
            .as_ref()
            .map(|value| value.endpoint.as_str()),
        Some("echo")
    );
    assert_eq!(
        restored
            .resolve_routable_task_by_endpoint("echo")
            .await
            .expect("resolve endpoint")
            .as_ref()
            .map(|value| value.task_id.as_str()),
        Some("task-1")
    );
}

#[tokio::test]
async fn test_deleting_task_snapshot_survives_restart_without_becoming_routable() {
    let kv = Arc::new(MemoryKvStore::new());
    let repo: TaskRepository = TaskRepository::new(kv);
    let task = durable_test_task("task-1", "echo-delete", TaskStatus::Deleting);
    repo.upsert_task(&task).await.expect("persist task");

    let mut restored = TaskRegistry::new();
    restored
        .restore_persisted_tasks(repo.list_tasks().await.expect("list tasks"))
        .await
        .expect("restore tasks");

    assert_eq!(
        restored
            .get_task("task-1")
            .await
            .expect("get task")
            .as_ref()
            .map(|value| value.status),
        Some(TaskStatus::Deleting as i32)
    );
    assert!(restored
        .resolve_routable_task_by_endpoint("echo-delete")
        .await
        .expect("resolve deleting endpoint")
        .is_none());
}

#[tokio::test]
async fn resolve_endpoint_returns_blocked_operational_state_for_missing_file_dependency() {
    let sms_service = create_test_sms_service().await;
    let missing_path = std::env::temp_dir().join(format!("missing-{}.bin", Uuid::new_v4()));
    let response = TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "blocked-task".to_string(),
            description: "blocked".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "blocked-endpoint".to_string(),
            version: "1.0.0".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: Some(TaskExecutable {
                r#type: ExecutableType::Process as i32,
                reference: Some(TaskExecutableReference {
                    target: Some(task_executable_reference::Target::Uri(TaskUriReference {
                        uri: file_uri_for_path(&missing_path),
                    })),
                }),
                name: "missing.bin".to_string(),
                checksum_sha256: String::new(),
                args: Vec::new(),
                env: std::collections::HashMap::new(),
            }),
            desired_replicas: 1,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .expect("register task")
    .into_inner();
    assert!(response.success);

    let resolved = TaskServiceTrait::resolve_endpoint(
        &sms_service,
        Request::new(ResolveEndpointRequest {
            endpoint: "blocked-endpoint".to_string(),
        }),
    )
    .await
    .expect("resolve endpoint")
    .into_inner();
    assert!(resolved.matched);
    let resolution = resolved
        .resolution
        .expect("blocked task should surface resolution");
    assert!(!resolution.routable);
    let state = resolution
        .item
        .as_ref()
        .and_then(|item| item.operational_state.as_ref())
        .expect("blocked task should surface operational state");
    assert_eq!(state.readiness, TaskReadiness::Blocked as i32);
    assert_eq!(
        state.failure_class,
        TaskDependencyFailureClass::TaskDependencyFailureExecutableMissing as i32
    );
    assert!(state.bootstrap_blocked);

    let fetched = TaskServiceTrait::get_task(
        &sms_service,
        Request::new(GetTaskRequest {
            task_id: response.task_id,
        }),
    )
    .await
    .expect("get task")
    .into_inner();
    assert!(fetched.found);
    let fetched_state = get_task_view_operational_state(&fetched);
    assert_eq!(fetched_state.readiness, TaskReadiness::Blocked as i32);
}

#[tokio::test]
async fn list_tasks_returns_task_views_with_operational_states() {
    let sms_service = create_test_sms_service().await;
    let temp_dir = tempdir().expect("temp dir");
    let existing_path = temp_dir.path().join("tool.bin");
    std::fs::write(&existing_path, b"echo").expect("write tool");

    for (name, endpoint, uri) in [
        (
            "ready-task",
            "ready-endpoint",
            file_uri_for_path(&existing_path),
        ),
        (
            "blocked-task",
            "blocked-endpoint",
            file_uri_for_path(&temp_dir.path().join("missing.bin")),
        ),
    ] {
        let response = TaskServiceTrait::register_task(
            &sms_service,
            Request::new(RegisterTaskRequest {
                project_id: sms_service
                    .projects
                    .create("test", "", "")
                    .await
                    .unwrap()
                    .project_id,
                name: name.to_string(),
                description: name.to_string(),
                priority: TaskPriority::Normal as i32,
                endpoint: endpoint.to_string(),
                version: "1.0.0".to_string(),
                capabilities: vec!["echo".to_string()],
                metadata: std::collections::HashMap::new(),
                config: std::collections::HashMap::new(),
                executable: Some(TaskExecutable {
                    r#type: ExecutableType::Process as i32,
                    reference: Some(TaskExecutableReference {
                        target: Some(task_executable_reference::Target::Uri(TaskUriReference {
                            uri,
                        })),
                    }),
                    name: "tool.bin".to_string(),
                    checksum_sha256: String::new(),
                    args: Vec::new(),
                    env: std::collections::HashMap::new(),
                }),
                desired_replicas: 1,
                scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
            }),
        )
        .await
        .expect("register task")
        .into_inner();
        assert!(response.success);
    }

    let listed = TaskServiceTrait::list_tasks(
        &sms_service,
        Request::new(ListTasksRequest {
            project_id: String::new(),
            status_filter: -1,
            priority_filter: -1,
            limit: 10,
            offset: 0,
            q: String::new(),
            sort_by: String::new(),
            sort_desc: false,
        }),
    )
    .await
    .expect("list tasks")
    .into_inner();

    assert_eq!(listed.items.len(), 2);
    let readiness_by_name = listed
        .items
        .iter()
        .filter_map(|item| {
            Some((
                item.task.as_ref()?.name.clone(),
                item.operational_state.as_ref()?.readiness,
            ))
        })
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(
        readiness_by_name.get("ready-task"),
        Some(&(TaskReadiness::Ready as i32))
    );
    assert_eq!(
        readiness_by_name.get("blocked-task"),
        Some(&(TaskReadiness::Blocked as i32))
    );
}

#[tokio::test]
async fn register_task_generates_node_local_assignment() {
    let sms_service = create_test_sms_service().await;
    let node_uuid = Uuid::new_v4().to_string();
    NodeServiceTrait::register_node(
        &sms_service,
        Request::new(RegisterNodeRequest {
            node: Some(Node {
                uuid: node_uuid.clone(),
                ip_address: "127.0.0.1".to_string(),
                port: 12345,
                http_port: 0,
                status: "online".to_string(),
                last_heartbeat: chrono::Utc::now().timestamp(),
                registered_at: chrono::Utc::now().timestamp(),
                metadata: std::collections::HashMap::new(),
            }),
        }),
    )
    .await
    .unwrap();

    TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "echo".to_string(),
            description: "simple echo".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "echo".to_string(),
            version: "1.0.0".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: None,
            desired_replicas: 2,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .unwrap();

    let assignments = TaskPlacementAssignmentServiceTrait::list_node_task_assignments(
        &sms_service,
        Request::new(ListNodeTaskAssignmentsRequest { node_uuid }),
    )
    .await
    .unwrap()
    .into_inner()
    .assignments;
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].desired_instances, 2);
}

#[tokio::test]
async fn test_update_task_status_nonexistent_task() {
    let sms_service = create_test_sms_service().await;

    let update_req = UpdateTaskStatusRequest {
        task_id: Uuid::new_v4().to_string(),
        status: TaskStatus::Active as i32,
        node_uuid: Uuid::new_v4().to_string(),
        status_version: 1,
        updated_at: chrono::Utc::now().timestamp(),
        reason: "activate".to_string(),
    };
    let update_resp = TaskServiceTrait::update_task_status(&sms_service, Request::new(update_req))
        .await
        .unwrap();
    assert!(!update_resp.get_ref().success);
}

#[tokio::test]
async fn test_register_task_sets_registered_status() {
    let sms_service = create_test_sms_service().await;

    let req = RegisterTaskRequest {
        project_id: sms_service
            .projects
            .create("test", "", "")
            .await
            .unwrap()
            .project_id,
        name: "echo".to_string(),
        description: "simple echo".to_string(),
        priority: TaskPriority::Normal as i32,
        endpoint: "echo".to_string(),
        version: "1.0.0".to_string(),
        capabilities: vec!["echo".to_string()],
        metadata: std::collections::HashMap::new(),
        config: std::collections::HashMap::new(),
        executable: None,
        desired_replicas: 1,
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
    };
    let resp = TaskServiceTrait::register_task(&sms_service, Request::new(req))
        .await
        .unwrap();
    let registered = resp.get_ref();
    assert!(registered.success);
    let task_id = registered.task_id.clone();

    let get_resp = TaskServiceTrait::get_task(
        &sms_service,
        Request::new(GetTaskRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap();
    let task = get_task_view_task(get_resp.get_ref());
    assert_eq!(task.status, TaskStatus::Registered as i32);
}

#[tokio::test]
async fn delete_task_eagerly_completes_when_no_active_instances() {
    let sms_service = create_test_sms_service().await;

    let register_resp = TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "echo".to_string(),
            description: "simple echo".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "echo-delete".to_string(),
            version: "1.0.0".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: None,
            desired_replicas: 1,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .unwrap();
    let task_id = register_resp.get_ref().task_id.clone();

    let delete_resp = TaskServiceTrait::delete_task(
        &sms_service,
        Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "cleanup".to_string(),
            force: false,
        }),
    )
    .await
    .unwrap();
    assert!(delete_resp.get_ref().success);
    assert!(delete_resp.get_ref().task.is_none());
    assert_eq!(delete_resp.get_ref().message, "Task deleted successfully");

    // Late runtime reports must not recreate a task that eager deletion already removed.
    // 迟到的 runtime 上报不能重建已被立即删除的任务。
    for status in [TaskStatus::Registered, TaskStatus::Inactive] {
        let update = TaskServiceTrait::update_task_status(
            &sms_service,
            Request::new(UpdateTaskStatusRequest {
                task_id: task_id.clone(),
                status: status as i32,
                node_uuid: "late-node".to_string(),
                status_version: 2,
                updated_at: chrono::Utc::now().timestamp(),
                reason: "late runtime report".to_string(),
            }),
        )
        .await
        .unwrap()
        .into_inner();
        assert!(!update.success);
        assert_eq!(update.message, "Task not found");
        assert!(update.task.is_none());
    }

    let get_resp = TaskServiceTrait::get_task(
        &sms_service,
        Request::new(GetTaskRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(!get_resp.found);

    let resolve_resp = TaskServiceTrait::resolve_endpoint(
        &sms_service,
        Request::new(ResolveEndpointRequest {
            endpoint: "echo-delete".to_string(),
        }),
    )
    .await
    .unwrap();
    assert!(!resolve_resp.get_ref().matched);
}

#[tokio::test]
async fn complete_task_deletion_waits_for_active_instances_to_disappear() {
    let sms_service = create_test_sms_service().await;
    let register_resp = TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "task-delete-wait".to_string(),
            description: "task-delete-wait".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "task-delete-wait".to_string(),
            version: "v1".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: None,
            desired_replicas: 1,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .unwrap();
    let task_id = register_resp
        .get_ref()
        .task
        .as_ref()
        .unwrap()
        .task_id
        .clone();
    let now_ms = chrono::Utc::now().timestamp_millis();

    InstanceRegistryServiceTrait::report_instance(
        &sms_service,
        Request::new(crate::proto::sms::InstanceObservation {
            sequence: 1,
            snapshot: Some(Instance {
                instance_id: Uuid::new_v4().to_string(),
                task_id: task_id.clone(),
                node_uuid: "node-a".to_string(),
                status: InstanceStatus::Running as i32,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                last_seen_ms: now_ms,
                current_execution_id: String::new(),
                bootstrapped: false,
                metadata: std::collections::HashMap::new(),
            }),
        }),
    )
    .await
    .unwrap();

    let delete_resp = TaskServiceTrait::delete_task(
        &sms_service,
        Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "delete".to_string(),
            force: false,
        }),
    )
    .await
    .unwrap();
    assert!(delete_resp.get_ref().success);
    assert_eq!(
        delete_resp.get_ref().task.as_ref().unwrap().status,
        TaskStatus::Deleting as i32
    );

    let pending = TaskServiceTrait::complete_task_deletion(
        &sms_service,
        Request::new(CompleteTaskDeletionRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(!pending.success);

    let instance_id = ExecutionIndexServiceTrait::list_task_instances(
        &sms_service,
        Request::new(ListTaskInstancesRequest {
            task_id: task_id.clone(),
            limit: 10,
            page_token: String::new(),
        }),
    )
    .await
    .unwrap()
    .into_inner()
    .instances
    .first()
    .unwrap()
    .instance_id
    .clone();

    InstanceRegistryServiceTrait::retire_instance(
        &sms_service,
        Request::new(crate::proto::sms::RetireInstanceRequest {
            instance_id,
            task_id: task_id.clone(),
            node_uuid: "node-a".into(),
        }),
    )
    .await
    .unwrap();

    let complete = TaskServiceTrait::complete_task_deletion(
        &sms_service,
        Request::new(CompleteTaskDeletionRequest { task_id: task_id }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(complete.success);
}

#[tokio::test]
async fn delete_task_retries_eager_completion_for_existing_deleting_task() {
    // Stop startup-owned loops before testing the explicit retry, so the periodic
    // deletion path cannot consume the state this case must exercise.
    // 测试显式重试前结束启动运行时，防止周期删除先消费本用例必须验证的状态。
    // Periodic completion is tested separately with live background tasks.
    // 周期收尾由另一个保留后台任务的用例验证。
    let sms_service = std::thread::spawn(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(create_test_sms_service())
    })
    .join()
    .unwrap();
    let register_resp = TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "task-delete-retry".to_string(),
            description: "task-delete-retry".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "task-delete-retry".to_string(),
            version: "v1".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: None,
            desired_replicas: 1,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .unwrap();
    let task_id = register_resp.get_ref().task_id.clone();
    let now_ms = chrono::Utc::now().timestamp_millis();

    InstanceRegistryServiceTrait::report_instance(
        &sms_service,
        Request::new(crate::proto::sms::InstanceObservation {
            sequence: 1,
            snapshot: Some(Instance {
                instance_id: Uuid::new_v4().to_string(),
                task_id: task_id.clone(),
                node_uuid: "node-retry".to_string(),
                status: InstanceStatus::Running as i32,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                last_seen_ms: now_ms,
                current_execution_id: String::new(),
                bootstrapped: false,
                metadata: std::collections::HashMap::new(),
            }),
        }),
    )
    .await
    .unwrap();

    let first_delete = TaskServiceTrait::delete_task(
        &sms_service,
        Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "delete".to_string(),
            force: false,
        }),
    )
    .await
    .unwrap();
    assert!(first_delete.get_ref().success);
    assert_eq!(
        first_delete.get_ref().task.as_ref().unwrap().status,
        TaskStatus::Deleting as i32
    );

    let instance_id = ExecutionIndexServiceTrait::list_task_instances(
        &sms_service,
        Request::new(ListTaskInstancesRequest {
            task_id: task_id.clone(),
            limit: 10,
            page_token: String::new(),
        }),
    )
    .await
    .unwrap()
    .into_inner()
    .instances
    .first()
    .unwrap()
    .instance_id
    .clone();
    InstanceRegistryServiceTrait::retire_instance(
        &sms_service,
        Request::new(crate::proto::sms::RetireInstanceRequest {
            instance_id,
            task_id: task_id.clone(),
            node_uuid: "node-retry".into(),
        }),
    )
    .await
    .unwrap();

    assert_eq!(
        sms_service
            .tasks
            .test_task_repository()
            .get_task(&task_id)
            .await
            .unwrap()
            .unwrap()
            .status,
        TaskStatus::Deleting as i32
    );
    let retry_delete = TaskServiceTrait::delete_task(
        &sms_service,
        Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "retry".to_string(),
            force: false,
        }),
    )
    .await
    .unwrap();
    assert!(retry_delete.get_ref().success);
    assert!(retry_delete.get_ref().task.is_none());
    assert_eq!(retry_delete.get_ref().message, "Task deleted successfully");

    let fetched =
        TaskServiceTrait::get_task(&sms_service, Request::new(GetTaskRequest { task_id }))
            .await
            .unwrap()
            .into_inner();
    assert!(!fetched.found);
}

#[tokio::test]
async fn test_deleting_task_preserves_status_on_runtime_updates() {
    let sms_service = create_test_sms_service().await;
    let node_uuid = Uuid::new_v4().to_string();

    let register_resp = TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "echo".to_string(),
            description: "simple echo".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "echo-preserve".to_string(),
            version: "1.0.0".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: None,
            desired_replicas: 1,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .unwrap();
    let task_id = register_resp.get_ref().task_id.clone();

    // A live instance keeps deletion pending; without it eager deletion removes the task.
    // 活跃实例使删除保持待完成状态；没有实例时，立即删除会移除任务。
    let instance_id = Uuid::new_v4().to_string();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let report = InstanceRegistryServiceTrait::report_instance(
        &sms_service,
        Request::new(crate::proto::sms::InstanceObservation {
            sequence: 1,
            snapshot: Some(Instance {
                instance_id: instance_id.clone(),
                task_id: task_id.clone(),
                node_uuid: node_uuid.clone(),
                status: InstanceStatus::Running as i32,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                last_seen_ms: now_ms,
                ..Default::default()
            }),
        }),
    )
    .await
    .unwrap();
    assert!(report.get_ref().accepted);
    assert_eq!(report.get_ref().stored_updated_at_ms, now_ms);

    let delete_resp = TaskServiceTrait::delete_task(
        &sms_service,
        Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "cleanup".to_string(),
            force: true,
        }),
    )
    .await
    .unwrap();
    assert!(delete_resp.get_ref().success);
    let deleting = delete_resp.get_ref().task.as_ref().unwrap();
    assert_eq!(deleting.status, TaskStatus::Deleting as i32);

    for status in [TaskStatus::Registered, TaskStatus::Inactive] {
        let update_resp = TaskServiceTrait::update_task_status(
            &sms_service,
            Request::new(UpdateTaskStatusRequest {
                task_id: task_id.clone(),
                status: status as i32,
                node_uuid: node_uuid.clone(),
                status_version: 2,
                updated_at: now_ms / 1000 + 1,
                reason: "runtime cleanup".to_string(),
            }),
        )
        .await
        .unwrap();
        assert!(update_resp.get_ref().success);
        let updated = update_resp.get_ref().task.as_ref().unwrap();
        assert_eq!(updated.status, TaskStatus::Deleting as i32);
        assert_eq!(
            updated.deletion_requested_at,
            deleting.deletion_requested_at
        );
        assert_eq!(updated.deletion_reason, "cleanup");
        assert_eq!(
            updated.metadata.get("delete_force").map(String::as_str),
            Some("true")
        );
        let stored = sms_service
            .tasks
            .test_task_repository()
            .get_task(&task_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored, *updated);
    }

    // Finalization must still wait for instance removal after runtime status reports.
    // runtime 状态上报之后，最终删除仍必须等待实例移除。
    let pending = TaskServiceTrait::complete_task_deletion(
        &sms_service,
        Request::new(CompleteTaskDeletionRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap();
    assert!(!pending.get_ref().success);
    let removed = InstanceRegistryServiceTrait::retire_instance(
        &sms_service,
        Request::new(crate::proto::sms::RetireInstanceRequest {
            instance_id,
            task_id: task_id.clone(),
            node_uuid,
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        removed.get_ref().outcome(),
        crate::proto::sms::RetirementOutcome::Applied
    );

    let complete_resp = TaskServiceTrait::complete_task_deletion(
        &sms_service,
        Request::new(CompleteTaskDeletionRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap();
    assert!(complete_resp.get_ref().success);
    assert!(sms_service
        .tasks
        .test_task_repository()
        .get_task(&task_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn complete_task_deletion_reconciles_running_executions_and_allows_archive_delete() {
    let sms_service = create_test_sms_service().await;
    let register_resp = TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "task-delete-execution".to_string(),
            description: "task-delete-execution".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "task-delete-execution".to_string(),
            version: "v1".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: None,
            desired_replicas: 1,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .unwrap();
    let task_id = register_resp.get_ref().task_id.clone();
    let execution_id = Uuid::new_v4().to_string();
    let now_ms = chrono::Utc::now().timestamp_millis();

    ExecutionRegistryServiceTrait::report_execution(
        &sms_service,
        Request::new(crate::proto::sms::Execution {
            execution_id: execution_id.clone(),
            invocation_id: Uuid::new_v4().to_string(),
            task_id: task_id.clone(),
            function_name: "main".to_string(),
            node_uuid: "node-delete".to_string(),
            instance_id: "inst-delete".to_string(),
            status: crate::proto::sms::ExecutionStatus::Running as i32,
            started_at_ms: now_ms,
            completed_at_ms: 0,
            log_ref: None,
            metadata: std::collections::HashMap::new(),
            updated_at_ms: now_ms,
        }),
    )
    .await
    .unwrap();

    TaskServiceTrait::delete_task(
        &sms_service,
        Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "cleanup".to_string(),
            force: true,
        }),
    )
    .await
    .unwrap();

    let complete_resp = TaskServiceTrait::complete_task_deletion(
        &sms_service,
        Request::new(CompleteTaskDeletionRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap();
    assert!(complete_resp.get_ref().success);

    let execution = ExecutionIndexServiceTrait::get_execution(
        &sms_service,
        Request::new(GetExecutionRequest {
            execution_id: execution_id.clone(),
        }),
    )
    .await
    .unwrap()
    .into_inner()
    .execution
    .expect("execution should still exist before archive delete");
    assert_execution_reconciled_for_deletion(&execution);

    let delete_execution_resp = ExecutionIndexServiceTrait::delete_execution(
        &sms_service,
        Request::new(DeleteExecutionRequest {
            execution_id: execution_id.clone(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(delete_execution_resp.deleted);

    let deleted = ExecutionIndexServiceTrait::get_execution(
        &sms_service,
        Request::new(GetExecutionRequest { execution_id }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(!deleted.found);
}

#[tokio::test]
async fn task_deletion_keeps_execution_archive_without_observed_instance() {
    let sms_service = create_test_sms_service().await;
    let register_resp = TaskServiceTrait::register_task(
        &sms_service,
        Request::new(RegisterTaskRequest {
            project_id: sms_service
                .projects
                .create("test", "", "")
                .await
                .unwrap()
                .project_id,
            name: "task-delete-synth-instance".to_string(),
            description: "task-delete-synth-instance".to_string(),
            priority: TaskPriority::Normal as i32,
            endpoint: "task-delete-synth-instance".to_string(),
            version: "v1".to_string(),
            capabilities: vec!["echo".to_string()],
            metadata: std::collections::HashMap::new(),
            config: std::collections::HashMap::new(),
            executable: None,
            desired_replicas: 1,
            scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        }),
    )
    .await
    .unwrap();
    let task_id = register_resp.get_ref().task_id.clone();
    let execution_id = Uuid::new_v4().to_string();
    let instance_id = format!("inst-{}", Uuid::new_v4());
    let now_ms = chrono::Utc::now().timestamp_millis();

    let running_execution = crate::proto::sms::Execution {
        execution_id: execution_id.clone(),
        invocation_id: Uuid::new_v4().to_string(),
        task_id: task_id.clone(),
        function_name: "main".to_string(),
        node_uuid: "node-delete".to_string(),
        instance_id: instance_id.clone(),
        status: crate::proto::sms::ExecutionStatus::Running as i32,
        started_at_ms: now_ms,
        completed_at_ms: 0,
        log_ref: None,
        metadata: std::collections::HashMap::new(),
        updated_at_ms: now_ms,
    };
    ExecutionRegistryServiceTrait::report_execution(
        &sms_service,
        Request::new(running_execution.clone()),
    )
    .await
    .unwrap();
    // Execution history alone cannot establish membership. / 仅凭执行历史不能建立成员关系。
    let projected = ExecutionIndexServiceTrait::get_instance(
        &sms_service,
        Request::new(crate::proto::sms::GetInstanceRequest {
            instance_id: instance_id.clone(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(!projected.found);
    assert_eq!(projected.instance, None);

    TaskServiceTrait::delete_task(
        &sms_service,
        Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "cleanup".to_string(),
            force: true,
        }),
    )
    .await
    .unwrap();

    let complete_resp = TaskServiceTrait::complete_task_deletion(
        &sms_service,
        Request::new(CompleteTaskDeletionRequest {
            task_id: task_id.clone(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(
        complete_resp.success,
        "complete_task_deletion should succeed after synthetic instance reconciliation: {}",
        complete_resp.message
    );

    let instance_after = ExecutionIndexServiceTrait::get_instance(
        &sms_service,
        Request::new(crate::proto::sms::GetInstanceRequest { instance_id }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(!instance_after.found);

    let execution = ExecutionIndexServiceTrait::get_execution(
        &sms_service,
        Request::new(GetExecutionRequest { execution_id }),
    )
    .await
    .unwrap()
    .into_inner()
    .execution
    .expect("execution should remain for archive inspection");
    assert_execution_reconciled_for_deletion(&execution);
}

#[tokio::test]
async fn test_report_instance_rejects_missing_task_and_does_not_store_orphan() {
    let sms_service = create_test_sms_service().await;
    let now_ms = chrono::Utc::now().timestamp_millis();
    let instance_id = Uuid::new_v4().to_string();
    let task_id = Uuid::new_v4().to_string();

    let report = InstanceRegistryServiceTrait::report_instance(
        &sms_service,
        Request::new(crate::proto::sms::InstanceObservation {
            sequence: 1,
            snapshot: Some(Instance {
                instance_id: instance_id.clone(),
                task_id: task_id.clone(),
                node_uuid: "node-orphan".to_string(),
                status: InstanceStatus::Running as i32,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                last_seen_ms: now_ms,
                current_execution_id: String::new(),
                bootstrapped: false,
                metadata: std::collections::HashMap::new(),
            }),
        }),
    )
    .await
    .unwrap()
    .into_inner();

    assert!(!report.accepted);

    let stored = ExecutionIndexServiceTrait::get_instance(
        &sms_service,
        Request::new(crate::proto::sms::GetInstanceRequest { instance_id }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(!stored.found);

    let task_rows = ExecutionIndexServiceTrait::list_task_instances(
        &sms_service,
        Request::new(ListTaskInstancesRequest {
            task_id,
            limit: 10,
            page_token: String::new(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert!(task_rows.instances.is_empty());
}
