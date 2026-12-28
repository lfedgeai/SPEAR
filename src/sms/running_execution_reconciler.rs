use std::sync::Arc;

use tokio::sync::RwLock;

use crate::proto::sms::{Execution, ExecutionStatus, Instance};
use crate::sms::instance_execution_index::{is_instance_active_and_fresh, InstanceExecutionIndex};
use crate::sms::services::error::SmsError;
use crate::sms::task_repository::TaskRepository;
use crate::sms::tasks::TaskRegistry as TaskRegistryImpl;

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
    MissingInstance,
    InstanceInactive,
    InstanceNotCurrent,
}

impl StaleRunningReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::MissingTask => "missing_task",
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
    task_registry: &Arc<RwLock<TaskRegistryImpl>>,
    task_repository: &Arc<TaskRepository>,
    now_ms: i64,
) -> Result<RunningExecutionReconcileResult, SmsError> {
    let running = list_running_executions(index).await?;
    let mut result = RunningExecutionReconcileResult {
        scanned_running: running.len(),
        reconciled: 0,
    };

    for execution in running {
        let Some(reason) =
            stale_reason_for_execution(index, task_registry, task_repository, &execution, now_ms)
                .await?
        else {
            continue;
        };
        result.reconciled += usize::from(
            reconcile_execution_with_custom_reason(index, &execution, reason.as_str(), now_ms)
                .await?,
        );
    }

    Ok(result)
}

/// Reconcile running executions that belong to one task using an explicit terminal reason.
/// 使用显式终态原因收口某个 task 下面所有仍处于 running 的 execution。
pub(crate) async fn reconcile_running_executions_for_task(
    index: &InstanceExecutionIndex,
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
        result.reconciled += usize::from(
            reconcile_execution_with_custom_reason(index, &execution, reason, now_ms).await?,
        );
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
    task_registry: &Arc<RwLock<TaskRegistryImpl>>,
    task_repository: &Arc<TaskRepository>,
    execution: &Execution,
    now_ms: i64,
) -> Result<Option<StaleRunningReason>, SmsError> {
    if !task_exists(task_registry, task_repository, &execution.task_id).await? {
        return Ok(Some(StaleRunningReason::MissingTask));
    }

    let instance = index.get_instance(&execution.instance_id).await?;
    Ok(match instance {
        // Execution and observation travel separately. Allow the observation to arrive.
        // 执行和实例观测独立传输，允许观测稍后到达。
        None if now_ms.saturating_sub(execution.updated_at_ms.max(execution.started_at_ms))
            <= index.stale_after_ms() =>
        {
            None
        }
        None => Some(StaleRunningReason::MissingInstance),
        Some(instance) => stale_reason_with_instance(index, execution, &instance, now_ms),
    })
}

async fn task_exists(
    task_registry: &Arc<RwLock<TaskRegistryImpl>>,
    task_repository: &Arc<TaskRepository>,
    task_id: &str,
) -> Result<bool, SmsError> {
    if task_repository.task_exists(task_id).await? {
        return Ok(true);
    }
    let task_registry = {
        let svc = task_registry.read().await;
        svc.clone()
    };
    Ok(task_registry.get_task(task_id).await?.is_some())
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

async fn reconcile_execution_with_custom_reason(
    index: &InstanceExecutionIndex,
    execution: &Execution,
    reason: &str,
    now_ms: i64,
) -> Result<bool, SmsError> {
    let reconciled = build_reconciled_execution_with_reason(execution, reason, now_ms);
    // One typed commit updates the record and every dependent view.
    // 一次类型化提交更新记录及所有依赖视图。
    index.reconcile_execution(execution, reconciled).await
}

#[cfg(test)]
mod tests;
