//! Domain integration contracts / 领域集成契约。

use super::*;
use crate::proto::sms::InstanceStatus;
use crate::sms::task_repository::TaskRepository;
use crate::sms::tasks::TaskRegistry as TaskRegistryImpl;
use crate::storage::kv::MemoryKvStore;

fn build_running_execution(
    execution_id: &str,
    instance_id: &str,
    now_ms: i64,
) -> crate::proto::sms::Execution {
    crate::proto::sms::Execution {
        execution_id: execution_id.to_string(),
        invocation_id: "inv-1".to_string(),
        task_id: "task-1".to_string(),
        function_name: "run".to_string(),
        node_uuid: "node-1".to_string(),
        instance_id: instance_id.to_string(),
        status: ExecutionStatus::Running as i32,
        started_at_ms: now_ms - 10_000,
        completed_at_ms: 0,
        log_ref: None,
        metadata: std::collections::HashMap::new(),
        updated_at_ms: now_ms - 10_000,
    }
}

async fn task_registry_with_task(
    status: Option<i32>,
) -> (Arc<RwLock<TaskRegistryImpl>>, Arc<TaskRepository>) {
    let task_registry = Arc::new(RwLock::new(TaskRegistryImpl::new()));
    let task_repository = Arc::new(TaskRepository::new(Arc::new(MemoryKvStore::new())));
    if let Some(status) = status {
        let task = crate::proto::sms::Task {
            project_id: "00000000-0000-4000-8000-000000000001".to_string(),
            task_id: "task-1".to_string(),
            name: "task-1".to_string(),
            status,
            ..Default::default()
        };
        let mut registry = task_registry.write().await;
        registry
            .register_task(task.clone())
            .await
            .expect("task register should succeed");
        task_repository
            .upsert_task(&task)
            .await
            .expect("task persist should succeed");
    }
    (task_registry, task_repository)
}

#[tokio::test]
async fn reconciles_running_execution_when_instance_is_missing() {
    let index = InstanceExecutionIndex::default();
    let (task_registry, task_repository) =
        task_registry_with_task(Some(TaskStatus::Active as i32)).await;
    let now_ms = 1_000_000;
    index
        .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
        .await
        .expect("execution upsert should succeed");
    // Reporting now creates the synthetic instance atomically; remove it explicitly.
    // 上报现在会原子创建派生实例，因此显式移除以构造缺失场景。
    index
        .tombstone_instance_record("inst-1", "task-1", now_ms)
        .await
        .unwrap();

    let result =
        reconcile_stale_running_executions(&index, &task_registry, &task_repository, now_ms)
            .await
            .expect("reconcile should succeed");
    let execution = index
        .get_execution("exe-1")
        .await
        .expect("get should succeed")
        .expect("execution should exist");

    assert_eq!(result.scanned_running, 1);
    assert_eq!(result.reconciled, 1);
    assert_eq!(execution.status, ExecutionStatus::Failed as i32);
    assert_eq!(
        execution
            .metadata
            .get("stale_running_reason")
            .map(String::as_str),
        Some("missing_instance")
    );
}

#[tokio::test]
async fn keeps_running_execution_when_instance_is_fresh_and_current() {
    let index = InstanceExecutionIndex::default();
    let (task_registry, task_repository) =
        task_registry_with_task(Some(TaskStatus::Active as i32)).await;
    let now_ms = 1_000_000;
    index
        .upsert_instance_record(Instance {
            instance_id: "inst-1".to_string(),
            task_id: "task-1".to_string(),
            node_uuid: "node-1".to_string(),
            status: InstanceStatus::Running as i32,
            created_at_ms: now_ms - 20_000,
            updated_at_ms: now_ms,
            last_seen_ms: now_ms,
            current_execution_id: "exe-1".to_string(),
            bootstrapped: false,
            metadata: std::collections::HashMap::new(),
        })
        .await
        .expect("instance upsert should succeed");
    index
        .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
        .await
        .expect("execution upsert should succeed");

    let result =
        reconcile_stale_running_executions(&index, &task_registry, &task_repository, now_ms)
            .await
            .expect("reconcile should succeed");
    let execution = index
        .get_execution("exe-1")
        .await
        .expect("get should succeed")
        .expect("execution should exist");

    assert_eq!(result.reconciled, 0);
    assert_eq!(execution.status, ExecutionStatus::Running as i32);
}

/// Point snapshot reads must not allocate for unrelated tasks.
/// 快照点查不得为无关任务分配内存。
#[cfg(feature = "rocksdb")]
#[tokio::test(flavor = "current_thread")]
async fn reconciliation_allocation_ignores_unrelated_task_snapshots() {
    let mut measured = Vec::new();
    for (variant, count) in [("control", 1), ("stress", 32)] {
        let index = InstanceExecutionIndex::default();
        let (registry, snapshots) = task_registry_with_task(Some(TaskStatus::Active as i32)).await;
        for i in 1..count {
            snapshots
                .upsert_task(&crate::proto::sms::Task {
                    task_id: format!("other-{i}"),
                    ..Default::default()
                })
                .await
                .unwrap();
        }
        let now = 1_000_000;
        let execution = build_running_execution("execution", "instance", now);
        index
            .upsert_execution_record(execution.clone())
            .await
            .unwrap();
        // The synthetic instance is still fresh within the existing stale window.
        // 派生实例仍在既有新鲜度窗口内。
        let demand = list_running_executions(&index).await.unwrap().len();
        let sizing = snapshots.list_tasks().await.unwrap().len();
        reconcile_stale_running_executions(&index, &registry, &snapshots, now)
            .await
            .unwrap();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(
            reconcile_stale_running_executions(&index, &registry, &snapshots, now),
        )
        .await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-667", "variant": variant,
                "test": "reconciliation_allocation_ignores_unrelated_task_snapshots",
                "demand": demand, "sizing": sizing, "metric": "bytes",
                "observed": observed, "status": "completed"
            })
        );
        assert_eq!(
            result.unwrap(),
            RunningExecutionReconcileResult {
                scanned_running: 1,
                reconciled: 0
            }
        );
        assert_eq!(
            index.get_execution("execution").await.unwrap(),
            Some(execution)
        );
        measured.push(observed);
    }
    // get_task decodes only the requested record, independent of repository size.
    // get_task 只解码指定记录，与仓库总量无关。
    assert!(measured[0] > 0);
    assert_eq!(measured[0], measured[1]);
}

#[tokio::test]
async fn reconciles_running_execution_when_instance_is_not_current_anymore() {
    let index = InstanceExecutionIndex::default();
    let (task_registry, task_repository) =
        task_registry_with_task(Some(TaskStatus::Active as i32)).await;
    let now_ms = 1_000_000;
    let later_ms = now_ms + 180_000;
    index
        .upsert_instance_record(Instance {
            instance_id: "inst-1".to_string(),
            task_id: "task-1".to_string(),
            node_uuid: "node-1".to_string(),
            status: InstanceStatus::Running as i32,
            created_at_ms: now_ms - 20_000,
            updated_at_ms: later_ms,
            last_seen_ms: later_ms,
            current_execution_id: "exe-2".to_string(),
            bootstrapped: false,
            metadata: std::collections::HashMap::new(),
        })
        .await
        .expect("instance upsert should succeed");
    index
        .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
        .await
        .expect("execution upsert should succeed");

    let result =
        reconcile_stale_running_executions(&index, &task_registry, &task_repository, later_ms)
            .await
            .expect("reconcile should succeed");
    let execution = index
        .get_execution("exe-1")
        .await
        .expect("get should succeed")
        .expect("execution should exist");

    assert_eq!(result.reconciled, 1);
    assert_eq!(execution.status, ExecutionStatus::Failed as i32);
    assert_eq!(
        execution
            .metadata
            .get("stale_running_reason")
            .map(String::as_str),
        Some("instance_not_current")
    );
}

#[tokio::test]
async fn reconciles_running_execution_when_instance_is_inactive() {
    let index = InstanceExecutionIndex::default();
    let (task_registry, task_repository) =
        task_registry_with_task(Some(TaskStatus::Active as i32)).await;
    let now_ms = 1_000_000;
    index
        .upsert_instance_record(Instance {
            instance_id: "inst-1".to_string(),
            task_id: "task-1".to_string(),
            node_uuid: "node-1".to_string(),
            status: InstanceStatus::Running as i32,
            created_at_ms: now_ms - 20_000,
            updated_at_ms: now_ms,
            last_seen_ms: now_ms,
            current_execution_id: "exe-1".to_string(),
            bootstrapped: false,
            metadata: std::collections::HashMap::new(),
        })
        .await
        .expect("instance upsert should succeed");
    index
        .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
        .await
        .expect("execution upsert should succeed");

    let result = reconcile_stale_running_executions(
        &index,
        &task_registry,
        &task_repository,
        now_ms + 180_000,
    )
    .await
    .expect("reconcile should succeed");
    let execution = index
        .get_execution("exe-1")
        .await
        .expect("get should succeed")
        .expect("execution should exist");

    assert_eq!(result.reconciled, 1);
    assert_eq!(execution.status, ExecutionStatus::Failed as i32);
    assert_eq!(
        execution
            .metadata
            .get("stale_running_reason")
            .map(String::as_str),
        Some("instance_inactive")
    );
}

#[tokio::test]
async fn reconciles_running_execution_when_task_is_missing() {
    let index = InstanceExecutionIndex::default();
    let (task_registry, task_repository) = task_registry_with_task(None).await;
    let now_ms = 1_000_000;
    index
        .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
        .await
        .expect("execution upsert should succeed");

    let result =
        reconcile_stale_running_executions(&index, &task_registry, &task_repository, now_ms)
            .await
            .expect("reconcile should succeed");
    let execution = index
        .get_execution("exe-1")
        .await
        .expect("get should succeed")
        .expect("execution should exist");

    assert_eq!(result.reconciled, 1);
    assert_eq!(execution.status, ExecutionStatus::Failed as i32);
    assert_eq!(
        execution
            .metadata
            .get("stale_running_reason")
            .map(String::as_str),
        Some("missing_task")
    );
}

#[tokio::test]
async fn reconciles_running_execution_when_task_is_deleting() {
    let index = InstanceExecutionIndex::default();
    let (task_registry, task_repository) =
        task_registry_with_task(Some(TaskStatus::Deleting as i32)).await;
    let now_ms = 1_000_000;
    index
        .upsert_instance_record(Instance {
            instance_id: "inst-1".to_string(),
            task_id: "task-1".to_string(),
            node_uuid: "node-1".to_string(),
            status: InstanceStatus::Running as i32,
            created_at_ms: now_ms - 20_000,
            updated_at_ms: now_ms,
            last_seen_ms: now_ms,
            current_execution_id: "exe-1".to_string(),
            bootstrapped: false,
            metadata: std::collections::HashMap::new(),
        })
        .await
        .expect("instance upsert should succeed");
    index
        .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
        .await
        .expect("execution upsert should succeed");

    let result =
        reconcile_stale_running_executions(&index, &task_registry, &task_repository, now_ms)
            .await
            .expect("reconcile should succeed");
    let execution = index
        .get_execution("exe-1")
        .await
        .expect("get should succeed")
        .expect("execution should exist");

    assert_eq!(result.reconciled, 1);
    assert_eq!(execution.status, ExecutionStatus::Failed as i32);
    assert_eq!(
        execution
            .metadata
            .get("stale_running_reason")
            .map(String::as_str),
        Some("task_deleting")
    );
}

#[tokio::test]
async fn targeted_task_reconcile_marks_running_execution_failed() {
    let index = InstanceExecutionIndex::default();
    let now_ms = 1_000_000;
    index
        .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
        .await
        .expect("execution upsert should succeed");

    let result =
        reconcile_running_executions_for_task(&index, "task-1", "task_deleted", now_ms + 1)
            .await
            .expect("task reconcile should succeed");
    let execution = index
        .get_execution("exe-1")
        .await
        .expect("get should succeed")
        .expect("execution should exist");

    assert_eq!(result.scanned_running, 1);
    assert_eq!(result.reconciled, 1);
    assert_eq!(execution.status, ExecutionStatus::Failed as i32);
    assert_eq!(
        execution
            .metadata
            .get("stale_running_reason")
            .map(String::as_str),
        Some("task_deleted")
    );
}

/// Exercise both orderings explicitly, without racing the background timer.
/// 显式覆盖两种顺序，不与后台定时器竞争。
#[tokio::test]
async fn deletion_reconciliation_preserves_terminal_record_in_both_orders() {
    for periodic_first in [true, false] {
        let index = InstanceExecutionIndex::default();
        let (registry, repository) =
            task_registry_with_task(Some(TaskStatus::Deleting as i32)).await;
        let now_ms = 1_000_000;
        let running = build_running_execution("exe-1", "inst-1", now_ms);
        index
            .upsert_execution_record(running.clone())
            .await
            .unwrap();
        assert_eq!(
            index
                .get_instance("inst-1")
                .await
                .unwrap()
                .unwrap()
                .metadata
                .get("synthetic_execution_projection")
                .map(String::as_str),
            Some("true")
        );

        let reason = if periodic_first {
            "task_deleting"
        } else {
            "task_deleted"
        };
        let mut expected = running;
        expected.status = ExecutionStatus::Failed as i32;
        expected.completed_at_ms = now_ms;
        expected.updated_at_ms = now_ms;
        expected.metadata = std::collections::HashMap::from([
            ("stale_running_reconciled".into(), "true".into()),
            ("stale_running_reason".into(), reason.into()),
            ("stale_running_reconciled_at_ms".into(), "1000000".into()),
        ]);

        for (step, periodic) in [periodic_first, !periodic_first].into_iter().enumerate() {
            let result = if periodic {
                reconcile_stale_running_executions(
                    &index,
                    &registry,
                    &repository,
                    now_ms + step as i64,
                )
                .await
            } else {
                reconcile_running_executions_for_task(
                    &index,
                    "task-1",
                    "task_deleted",
                    now_ms + step as i64,
                )
                .await
            }
            .unwrap();
            let expected_count = usize::from(step == 0);
            assert_eq!(result.scanned_running, expected_count);
            assert_eq!(result.reconciled, expected_count);
            // Compare the full record: the second pass must not rewrite timestamps or metadata.
            // 比较完整记录：第二次扫描不得改写时间戳或元数据。
            assert_eq!(
                index.get_execution("exe-1").await.unwrap(),
                Some(expected.clone())
            );
            assert!(index.get_instance("inst-1").await.unwrap().is_none());
        }
    }
}
