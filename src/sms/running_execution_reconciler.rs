use std::sync::Arc;

use tokio::sync::RwLock;
use tracing::warn;

use crate::proto::sms::{EventOp, Execution, ExecutionStatus, Instance, TaskStatus};
use crate::sms::instance_execution_index::{is_instance_active_and_fresh, InstanceExecutionIndex};
use crate::sms::services::error::SmsError;
use crate::sms::services::task_service::TaskService as TaskServiceImpl;
use crate::sms::unified_events::UnifiedEventBus;

/// Summary of one stale-running reconciliation pass.
/// 一次 stale-running 收口扫描的结果摘要。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RunningExecutionReconcileResult {
    pub(crate) scanned_running: usize,
    pub(crate) reconciled: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StaleRunningReason {
    MissingTask,
    TaskDeleting,
    MissingInstance,
    InstanceInactive,
    InstanceNotCurrent,
}

impl StaleRunningReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::MissingTask => "missing_task",
            Self::TaskDeleting => "task_deleting",
            Self::MissingInstance => "missing_instance",
            Self::InstanceInactive => "instance_inactive",
            Self::InstanceNotCurrent => "instance_not_current",
        }
    }
}

/// Reconcile persisted running executions whose backing instance can no longer confirm liveness.
/// 收口那些底层实例已无法证明仍然存活的持久化 running execution。
pub(crate) async fn reconcile_stale_running_executions(
    index: &InstanceExecutionIndex,
    task_service: &Arc<RwLock<TaskServiceImpl>>,
    unified_events: &Arc<UnifiedEventBus>,
    now_ms: i64,
) -> Result<RunningExecutionReconcileResult, SmsError> {
    let running = list_running_executions(index).await?;
    let mut result = RunningExecutionReconcileResult {
        scanned_running: running.len(),
        reconciled: 0,
    };

    for execution in running {
        let Some(reason) =
            stale_reason_for_execution(index, task_service, &execution, now_ms).await?
        else {
            continue;
        };
        reconcile_execution(index, unified_events, &execution, reason, now_ms).await?;
        result.reconciled += 1;
    }

    Ok(result)
}

/// Reconcile running executions that belong to one task using an explicit terminal reason.
/// 使用显式终态原因收口某个 task 下面所有仍处于 running 的 execution。
pub(crate) async fn reconcile_running_executions_for_task(
    index: &InstanceExecutionIndex,
    unified_events: &Arc<UnifiedEventBus>,
    task_id: &str,
    reason: &'static str,
    now_ms: i64,
) -> Result<RunningExecutionReconcileResult, SmsError> {
    let running = list_running_executions_for_task(index, task_id).await?;
    let mut result = RunningExecutionReconcileResult {
        scanned_running: running.len(),
        reconciled: 0,
    };

    for execution in running {
        reconcile_execution_with_custom_reason(index, unified_events, &execution, reason, now_ms)
            .await?;
        result.reconciled += 1;
    }

    Ok(result)
}

async fn list_running_executions(
    index: &InstanceExecutionIndex,
) -> Result<Vec<Execution>, SmsError> {
    let mut page_token = String::new();
    let mut out = Vec::new();
    loop {
        let (mut page, next_page_token) = index
            .list_executions(None, Some("running"), 256, &page_token)
            .await?;
        out.append(&mut page);
        if next_page_token.is_empty() {
            break;
        }
        page_token = next_page_token;
    }
    Ok(out)
}

async fn list_running_executions_for_task(
    index: &InstanceExecutionIndex,
    task_id: &str,
) -> Result<Vec<Execution>, SmsError> {
    let mut page_token = String::new();
    let mut out = Vec::new();
    loop {
        let (mut page, next_page_token) = index
            .list_executions(Some(task_id), Some("running"), 256, &page_token)
            .await?;
        out.append(&mut page);
        if next_page_token.is_empty() {
            break;
        }
        page_token = next_page_token;
    }
    Ok(out)
}

async fn stale_reason_for_execution(
    index: &InstanceExecutionIndex,
    task_service: &Arc<RwLock<TaskServiceImpl>>,
    execution: &Execution,
    now_ms: i64,
) -> Result<Option<StaleRunningReason>, SmsError> {
    let task_state = load_task_state(task_service, &execution.task_id).await?;
    match task_state {
        TaskPresence::Missing => return Ok(Some(StaleRunningReason::MissingTask)),
        TaskPresence::Deleting => return Ok(Some(StaleRunningReason::TaskDeleting)),
        TaskPresence::Present => {}
    }

    let instance = index.get_instance(&execution.instance_id).await?;
    Ok(match instance {
        None => Some(StaleRunningReason::MissingInstance),
        Some(instance) => stale_reason_with_instance(index, execution, &instance, now_ms),
    })
}

async fn load_task_state(
    task_service: &Arc<RwLock<TaskServiceImpl>>,
    task_id: &str,
) -> Result<TaskPresence, SmsError> {
    let task_service = {
        let svc = task_service.read().await;
        svc.clone()
    };
    let task = task_service.get_task(task_id).await?;
    Ok(match task {
        None => TaskPresence::Missing,
        Some(task) if task.status == TaskStatus::Deleting as i32 => TaskPresence::Deleting,
        Some(_) => TaskPresence::Present,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskPresence {
    Missing,
    Deleting,
    Present,
}

fn stale_reason_with_instance(
    index: &InstanceExecutionIndex,
    execution: &Execution,
    instance: &Instance,
    now_ms: i64,
) -> Option<StaleRunningReason> {
    if !is_instance_active_and_fresh(
        instance.status,
        instance.last_seen_ms,
        now_ms,
        index.stale_after_ms(),
    ) {
        return Some(StaleRunningReason::InstanceInactive);
    }

    // If the instance is healthy but has already moved on from this execution for longer than one
    // stale window, the previous running record is considered orphaned and must be closed.
    // 如果实例健康但在超过一个 stale 窗口后已经不再指向该 execution，则把旧 running 记录视为孤儿并收口。
    let execution_age_ms =
        now_ms.saturating_sub(execution.updated_at_ms.max(execution.started_at_ms));
    if execution_age_ms > index.stale_after_ms()
        && instance.current_execution_id.trim() != execution.execution_id
    {
        return Some(StaleRunningReason::InstanceNotCurrent);
    }

    None
}

fn build_reconciled_execution_with_reason(
    execution: &Execution,
    reason: &str,
    now_ms: i64,
) -> Execution {
    let mut reconciled = execution.clone();
    reconciled.status = ExecutionStatus::Failed as i32;
    reconciled.completed_at_ms = now_ms.max(execution.started_at_ms);
    reconciled.updated_at_ms = now_ms.max(execution.updated_at_ms.saturating_add(1));
    reconciled
        .metadata
        .insert("stale_running_reconciled".to_string(), "true".to_string());
    reconciled
        .metadata
        .insert("stale_running_reason".to_string(), reason.to_string());
    reconciled.metadata.insert(
        "stale_running_reconciled_at_ms".to_string(),
        now_ms.to_string(),
    );
    reconciled
}

async fn reconcile_execution(
    index: &InstanceExecutionIndex,
    unified_events: &Arc<UnifiedEventBus>,
    execution: &Execution,
    reason: StaleRunningReason,
    now_ms: i64,
) -> Result<(), SmsError> {
    reconcile_execution_with_custom_reason(
        index,
        unified_events,
        execution,
        reason.as_str(),
        now_ms,
    )
    .await
}

async fn reconcile_execution_with_custom_reason(
    index: &InstanceExecutionIndex,
    unified_events: &Arc<UnifiedEventBus>,
    execution: &Execution,
    reason: &str,
    now_ms: i64,
) -> Result<(), SmsError> {
    let reconciled = build_reconciled_execution_with_reason(execution, reason, now_ms);
    let _ = index.upsert_execution_record(reconciled.clone()).await?;
    if let Err(error) = unified_events
        .publish_execution_event(&reconciled, EventOp::Upsert)
        .await
    {
        warn!(
            error = %error,
            execution_id = %reconciled.execution_id,
            reason,
            "publish stale running execution reconciliation event failed"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::InstanceStatus;
    use crate::sms::services::task_service::TaskService as TaskServiceImpl;
    use crate::sms::unified_events::UnifiedEventBus;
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

    async fn memory_bus() -> Arc<UnifiedEventBus> {
        Arc::new(UnifiedEventBus::new(Arc::new(MemoryKvStore::new())))
    }

    async fn task_service_with_task(status: Option<i32>) -> Arc<RwLock<TaskServiceImpl>> {
        let task_service = Arc::new(RwLock::new(TaskServiceImpl::new()));
        if let Some(status) = status {
            let mut svc = task_service.write().await;
            svc.register_task(crate::proto::sms::Task {
                task_id: "task-1".to_string(),
                name: "task-1".to_string(),
                status,
                ..Default::default()
            })
            .await
            .expect("task register should succeed");
        }
        task_service
    }

    #[tokio::test]
    async fn reconciles_running_execution_when_instance_is_missing() {
        let index = InstanceExecutionIndex::default();
        let bus = memory_bus().await;
        let task_service = task_service_with_task(Some(TaskStatus::Active as i32)).await;
        let now_ms = 1_000_000;
        index
            .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
            .await
            .expect("execution upsert should succeed");

        let result = reconcile_stale_running_executions(&index, &task_service, &bus, now_ms)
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
        let bus = memory_bus().await;
        let task_service = task_service_with_task(Some(TaskStatus::Active as i32)).await;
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
                metadata: std::collections::HashMap::new(),
            })
            .await
            .expect("instance upsert should succeed");
        index
            .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
            .await
            .expect("execution upsert should succeed");

        let result = reconcile_stale_running_executions(&index, &task_service, &bus, now_ms)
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

    #[tokio::test]
    async fn reconciles_running_execution_when_instance_is_not_current_anymore() {
        let index = InstanceExecutionIndex::default();
        let bus = memory_bus().await;
        let task_service = task_service_with_task(Some(TaskStatus::Active as i32)).await;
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
                metadata: std::collections::HashMap::new(),
            })
            .await
            .expect("instance upsert should succeed");
        index
            .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
            .await
            .expect("execution upsert should succeed");

        let result = reconcile_stale_running_executions(&index, &task_service, &bus, later_ms)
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
        let bus = memory_bus().await;
        let task_service = task_service_with_task(Some(TaskStatus::Active as i32)).await;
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
                metadata: std::collections::HashMap::new(),
            })
            .await
            .expect("instance upsert should succeed");
        index
            .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
            .await
            .expect("execution upsert should succeed");

        let result =
            reconcile_stale_running_executions(&index, &task_service, &bus, now_ms + 180_000)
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
        let bus = memory_bus().await;
        let task_service = task_service_with_task(None).await;
        let now_ms = 1_000_000;
        index
            .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
            .await
            .expect("execution upsert should succeed");

        let result = reconcile_stale_running_executions(&index, &task_service, &bus, now_ms)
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
        let bus = memory_bus().await;
        let task_service = task_service_with_task(Some(TaskStatus::Deleting as i32)).await;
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
                metadata: std::collections::HashMap::new(),
            })
            .await
            .expect("instance upsert should succeed");
        index
            .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
            .await
            .expect("execution upsert should succeed");

        let result = reconcile_stale_running_executions(&index, &task_service, &bus, now_ms)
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
        let bus = memory_bus().await;
        let now_ms = 1_000_000;
        index
            .upsert_execution_record(build_running_execution("exe-1", "inst-1", now_ms))
            .await
            .expect("execution upsert should succeed");

        let result = reconcile_running_executions_for_task(
            &index,
            &bus,
            "task-1",
            "task_deleted",
            now_ms + 1,
        )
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
}
