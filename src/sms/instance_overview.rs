//! Dashboard projection of persisted instance state, without mutating the hot index.
//! 基于持久化实例状态的 Dashboard 投影，不修改活跃索引。

use crate::proto::sms::{Instance, InstanceOverview, InstanceStatus};
use crate::sms::instance_execution_index::is_instance_active_and_fresh;

/// Resolve completed execution projections without changing persisted records.
/// 解析已结束执行的派生投影，不修改持久化记录。
pub(crate) async fn read(
    index: &crate::sms::instance_execution_index::InstanceExecutionIndex,
    now_ms: i64,
) -> Result<InstanceOverview, crate::sms::services::error::SmsError> {
    let mut instances = index.list_all_instances().await?;
    for instance in &mut instances {
        if crate::sms::instance_execution_index::is_synthetic_execution_instance(instance)
            && !instance.current_execution_id.trim().is_empty()
        {
            if let Some(execution) = index.get_execution(&instance.current_execution_id).await? {
                if execution.instance_id == instance.instance_id
                    && execution.task_id == instance.task_id
                    && crate::sms::is_execution_terminal(execution.status)
                {
                    instance.status = InstanceStatus::Terminated as i32;
                }
            }
        }
    }
    Ok(summarize(&instances, now_ms, index.stale_after_ms()))
}

/// Categories are exclusive; missing heartbeat evidence never means healthy.
/// 分类互斥；缺少心跳证据绝不视为健康。
pub(crate) fn summarize(
    instances: &[Instance],
    now_ms: i64,
    stale_after_ms: i64,
) -> InstanceOverview {
    let mut counts = InstanceOverview::default();
    for instance in instances {
        let status = InstanceStatus::try_from(instance.status).unwrap_or(InstanceStatus::Unknown);
        if status == InstanceStatus::Terminated {
            continue;
        }
        counts.total += 1;
        match status {
            InstanceStatus::Terminating => counts.terminating += 1,
            InstanceStatus::Running | InstanceStatus::Idle => {
                if instance.last_seen_ms <= 0 || instance.last_seen_ms > now_ms {
                    counts.unknown += 1;
                } else if !is_instance_active_and_fresh(
                    instance.status,
                    instance.last_seen_ms,
                    now_ms,
                    stale_after_ms,
                ) {
                    counts.stale += 1;
                } else if status == InstanceStatus::Running {
                    counts.running += 1;
                } else {
                    counts.idle += 1;
                }
            }
            _ => counts.unknown += 1,
        }
    }
    counts
}

#[cfg(test)]
mod tests;
