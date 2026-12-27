//! Query contracts use durable records, not speculative registry entries.
//! 查询契约使用持久记录，而非登记表中的预提交记录。
use super::*;
use crate::proto::sms::{TaskReadiness, TaskStatus};
use crate::sms::tasks::test_support::isolated_sms_service;

fn missing_executable_task() -> Task {
    use crate::proto::sms::{
        task_executable_reference, TaskExecutable, TaskExecutableReference, TaskObjectReference,
    };
    let mut value = task("task", "project");
    value.executable = Some(TaskExecutable {
        reference: Some(TaskExecutableReference {
            target: Some(task_executable_reference::Target::Object(
                TaskObjectReference {
                    key: "missing-query-executable".into(),
                },
            )),
        }),
        ..Default::default()
    });
    value
}

fn task(id: &str, project: &str) -> Task {
    Task {
        task_id: id.into(),
        project_id: project.into(),
        endpoint: id.into(),
        name: id.into(),
        status: TaskStatus::Registered as i32,
        ..Default::default()
    }
}

#[tokio::test]
async fn reads_persisted_tasks_not_speculative_registry_records() {
    let service = isolated_sms_service();
    let queries = service.task_queries();
    let durable = task("durable", "project");
    queries.task_repository.upsert_task(&durable).await.unwrap();
    service
        .tasks
        .test_registry()
        .write()
        .await
        .register_task(task("speculative", "project"))
        .await
        .unwrap();
    assert_eq!(
        queries.get("durable").await.unwrap().unwrap().task,
        Some(durable)
    );
    assert!(queries.get("speculative").await.unwrap().is_none());
    assert!(queries.resolve("speculative").await.unwrap().is_none());
    let page = queries.list(&TaskListQuery::default()).await.unwrap();
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items[0].task.as_ref().unwrap().task_id, "durable");
}

#[tokio::test]
async fn project_filter_precedes_count_sort_and_pagination() {
    let service = isolated_sms_service();
    let queries = service.task_queries();
    for value in [
        task("a", "other"),
        task("b", "selected"),
        task("c", "selected"),
    ] {
        queries.task_repository.upsert_task(&value).await.unwrap();
    }
    let page = queries
        .list(&TaskListQuery {
            project_id: "selected".into(),
            limit: Some(1),
            offset: Some(1),
            sort_by: Some("name".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(page.total_count, 2);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].task, Some(task("c", "selected")));
    let empty = queries
        .list(&TaskListQuery {
            project_id: "selected".into(),
            offset: Some(2),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(empty.total_count, 2);
    assert!(empty.items.is_empty());
}

#[tokio::test]
async fn get_reuses_stored_readiness_but_resolution_revalidates() {
    let service = isolated_sms_service();
    let queries = service.task_queries();
    let value = missing_executable_task();
    queries.task_repository.upsert_task(&value).await.unwrap();
    let stored = TaskOperationalState {
        task_id: "task".into(),
        readiness: TaskReadiness::Ready as i32,
        message: "stored state".into(),
        checked_at_ms: 1,
        ..Default::default()
    };
    queries.states.upsert_state(&stored).await.unwrap();
    assert_eq!(
        queries
            .get("task")
            .await
            .unwrap()
            .unwrap()
            .operational_state,
        Some(stored)
    );
    // The referenced object is missing: resolving must not trust old readiness.
    // 引用的对象缺失，解析不得信任旧的就绪状态。
    let resolved = queries.resolve("TASK").await.unwrap().unwrap();
    assert!(!resolved.routable);
    let state = resolved.item.unwrap().operational_state.unwrap();
    assert!(is_task_bootstrap_blocked(&state));
    assert_eq!(queries.states.get_state("task").await.unwrap(), Some(state));
}

#[tokio::test]
async fn missing_stored_state_is_refreshed_without_mutating_task() {
    let service = isolated_sms_service();
    let queries = service.task_queries();
    let value = missing_executable_task();
    queries.task_repository.upsert_task(&value).await.unwrap();
    assert!(queries.states.get_state("task").await.unwrap().is_none());
    let view = queries.get("task").await.unwrap().unwrap();
    assert_eq!(view.task, Some(value.clone()));
    assert!(is_task_bootstrap_blocked(
        view.operational_state.as_ref().unwrap()
    ));
    assert_eq!(
        queries.task_repository.get_task("task").await.unwrap(),
        Some(value)
    );
    assert_eq!(
        queries.states.get_state("task").await.unwrap(),
        view.operational_state
    );
}

#[tokio::test]
async fn invalid_endpoint_propagates_error_instead_of_missing() {
    let service = isolated_sms_service();
    let error = service.task_queries().resolve("a/b").await.unwrap_err();
    assert!(matches!(
        error,
        TaskQueryError::Endpoint(SmsError::InvalidRequest(_))
    ));
}

#[tokio::test]
async fn corrupt_snapshots_fail_closed_for_every_query() {
    use crate::storage::kv::KvStore;
    let service = isolated_sms_service();
    let kv = Arc::new(crate::storage::MemoryKvStore::new());
    let mut queries = service.task_queries();
    queries.task_repository = Arc::new(TaskRepository::new(kv.clone()));
    // Invalid protobuf must remain an error, never an absent or empty task.
    // 非法 protobuf 必须保留为错误，不得伪装为任务不存在或空列表。
    kv.put(&"task:snapshot:broken".into(), &vec![0xff])
        .await
        .unwrap();
    kv.put(&"task:endpoint:broken".into(), &b"broken".to_vec())
        .await
        .unwrap();
    assert!(matches!(
        queries.get("broken").await,
        Err(TaskQueryError::Snapshot(SmsError::Serialization(_)))
    ));
    assert!(matches!(
        queries.list(&TaskListQuery::default()).await,
        Err(TaskQueryError::Snapshots(SmsError::Serialization(_)))
    ));
    assert!(matches!(
        queries.resolve("broken").await,
        Err(TaskQueryError::Endpoint(SmsError::Serialization(_)))
    ));
    assert!(matches!(
        queries.exists("broken").await,
        Err(SmsError::Serialization(_))
    ));
}

#[test]
fn task_adapter_does_not_access_mutable_domain_handles() {
    // Guard the concrete adapter boundary without introducing a DI framework.
    // 约束具体适配层边界，不引入依赖注入框架。
    let adapter = include_str!("../../task_rpc.rs");
    for forbidden in [
        ".task_repository",
        ".operational_state_repository",
        ".registry",
        ".write().await",
        "list_tasks_with_filters_from_snapshots",
    ] {
        assert!(
            !adapter.contains(forbidden),
            "adapter bypasses use cases: {forbidden}"
        );
    }
    let domain = include_str!("../domain.rs");
    for field in [
        "registry",
        "task_repository",
        "operational_state_repository",
    ] {
        assert!(domain.contains(&format!("pub(super) {field}:")));
    }
}
