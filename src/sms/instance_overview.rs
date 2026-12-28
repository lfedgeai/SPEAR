//! Dashboard projection of persisted instance state, without mutating the hot index.
//! 基于持久化实例状态的 Dashboard 投影，不修改活跃索引。

use crate::proto::sms::{
    GetInstanceOverviewRequest, Instance, InstanceOverview, InstanceStatus, TerminationRecord,
};
use crate::sms::instance_execution_index::is_instance_active_and_fresh;

/// Count node observations without inferring membership from executions.
/// 按节点观测计数，不从执行记录推断实例成员。
pub(crate) async fn read(
    index: &crate::sms::instance_execution_index::InstanceExecutionIndex,
    task_ids: &std::collections::HashSet<String>,
    now_ms: i64,
    request: &GetInstanceOverviewRequest,
) -> Result<InstanceOverview, crate::sms::services::error::SmsError> {
    let mut instances = index.list_all_instances().await?;
    instances.retain(|i| task_ids.contains(&i.task_id));
    // Stable ID order for drill-down only. / 仅在分页查看明细时按稳定的 ID 排序。
    if request.stale_terminating.is_some() {
        instances.sort_unstable_by(|a, b| a.instance_id.cmp(&b.instance_id));
    }
    Ok(summarize(
        &instances,
        now_ms,
        index.stale_after_ms(),
        request,
    ))
}

/// Categories are exclusive; missing heartbeat evidence never means healthy.
/// 分类互斥；缺少心跳证据绝不视为健康。
pub(crate) fn summarize(
    instances: &[Instance],
    now_ms: i64,
    stale_after_ms: i64,
    request: &GetInstanceOverviewRequest,
) -> InstanceOverview {
    let mut counts = InstanceOverview::default();
    for instance in instances {
        let status = InstanceStatus::try_from(instance.status).unwrap_or(InstanceStatus::Unknown);
        if status == InstanceStatus::Terminated {
            continue;
        }
        counts.total += 1;
        if instance.last_seen_ms <= 0 || instance.last_seen_ms > now_ms {
            counts.unknown += 1;
            continue;
        }
        let stale = !is_instance_active_and_fresh(
            instance.status,
            instance.last_seen_ms,
            now_ms,
            stale_after_ms,
        );
        match status {
            InstanceStatus::Terminating => {
                if stale {
                    counts.stale_terminating += 1
                } else {
                    counts.terminating += 1
                }
                if request.stale_terminating == Some(stale)
                    && instance.instance_id > request.after_instance_id
                {
                    // Keep only a bounded page; counts always cover the full snapshot.
                    // 仅保留一页明细；计数始终覆盖完整快照。
                    if counts.records.len() < 20 {
                        counts.records.push(TerminationRecord {
                            instance_id: instance.instance_id.clone(),
                            last_seen_ms: instance.last_seen_ms,
                        });
                    } else if counts.next_after_instance_id.is_empty() {
                        counts.next_after_instance_id =
                            counts.records.last().unwrap().instance_id.clone();
                    }
                }
            }
            InstanceStatus::Running | InstanceStatus::Idle => {
                if stale {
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
