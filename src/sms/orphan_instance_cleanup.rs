use std::sync::Arc;

use crate::proto::sms::Instance;
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::task_repository::TaskRepository;
use crate::sms::{error::SmsError, error::SmsResult};

/// Commit the tombstone and membership removal together / 同次提交墓碑与成员关系删除。
pub(crate) async fn tombstone_orphan_instance(
    idx: &InstanceExecutionIndex,
    inst: &Instance,
    deleted_at_ms: i64,
) -> SmsResult<bool> {
    let outcome = idx
        .retire(
            &inst.instance_id,
            &inst.task_id,
            &inst.node_uuid,
            super::instance_execution_index::RetirementReason::OwnerDeletedUnconfirmed,
            deleted_at_ms,
        )
        .await?;
    Ok(outcome == crate::proto::sms::RetirementOutcome::Applied)
}

pub(crate) async fn cleanup_orphan_instances(
    task_repository: Arc<TaskRepository>,
    idx: Arc<InstanceExecutionIndex>,
) -> SmsResult<usize> {
    let instances = idx.list_all_instances().await?;
    if instances.is_empty() {
        return Ok(0);
    }

    let mut active_task_ids: std::collections::HashSet<String> = task_repository
        .list_tasks()
        .await?
        .into_iter()
        .map(|task| task.task_id)
        .collect();
    // Marker recovery owns both the missing task's member rows and its mailboxes.
    // 带标记的已删任务由收尾流程一并处理成员和邮箱，不能在此抢先摘除。
    active_task_ids.extend(task_repository.pending_deletion_cleanup().await?);

    let mut cleaned = 0usize;
    for inst in instances {
        if active_task_ids.contains(&inst.task_id) {
            continue;
        }
        let deleted_at_ms = chrono::Utc::now().timestamp_millis();
        if tombstone_orphan_instance(&idx, &inst, deleted_at_ms).await? {
            cleaned += 1;
        }
    }
    Ok(cleaned)
}

pub(crate) async fn task_exists(
    task_repository: Arc<TaskRepository>,
    task_id: &str,
) -> Result<bool, SmsError> {
    task_repository.task_exists(task_id).await
}

#[cfg(test)]
mod tests;
