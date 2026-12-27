//! Process-owned periodic SMS work / 由进程持有的 SMS 周期维护任务。
use super::service::SmsServiceImpl;
use std::time::Duration;
use tokio::task::{JoinError, JoinSet};
use tokio::time::{interval, Interval, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

#[cfg(test)]
mod tests;

/// Owned by the process, never by a clone of the RPC service.
/// 由进程持有，不放入可克隆的 RPC 服务。
#[must_use = "retain the maintenance owner until shutdown"]
pub struct SmsMaintenance {
    mutation_tracker: super::tasks::TaskMutationTracker,
    stop: CancellationToken,
    workers: JoinSet<()>,
}

impl SmsMaintenance {
    pub fn start(service: &SmsServiceImpl) -> Self {
        let stop = CancellationToken::new();
        let mut workers = JoinSet::new();
        workers.spawn(cleanup_loop(service.clone(), stop.clone()));
        workers.spawn(assignment_loop(service.clone(), stop.clone()));
        let fs = service.project_fs.clone();
        let fs_stop = stop.clone();
        workers.spawn(async move {
            let mut timer = interval(fs.maintenance_interval());
            timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
            while next_tick(&mut timer, &fs_stop).await {
                if let Err(error) = fs.collect_garbage().await {
                    warn!(%error, "Project filesystem maintenance failed");
                }
            }
        });
        Self {
            stop,
            workers,
            mutation_tracker: service.tasks.mutation_tracker.clone(),
        }
    }

    /// A maintenance pass may fail and retry, but a loop must not disappear.
    /// 单轮维护可失败并重试，但循环本身不得提前退出。
    pub async fn unexpected_exit(&mut self) -> std::io::Error {
        match self.workers.join_next().await {
            Some(Err(error)) => std::io::Error::other(error),
            _ => std::io::Error::other("SMS maintenance worker stopped unexpectedly"),
        }
    }

    /// Stop between passes and join all workers, including after a worker panic.
    /// 在两轮之间停止；即使某个任务 panic 也等待其余任务退出。
    pub async fn shutdown(mut self) -> Result<(), JoinError> {
        self.stop.cancel();
        let mut first_error = None;
        while let Some(result) = self.workers.join_next().await {
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
        // Maintenance can initiate Task mutations too. Join producers before closing writes.
        // 维护循环也可发起 Task 变更；先等待生产者，再关闭并排空写入。
        self.mutation_tracker.drain().await;
        first_error.map_or(Ok(()), Err)
    }
}

async fn next_tick(timer: &mut Interval, stop: &CancellationToken) -> bool {
    tokio::select! {
        biased;
        _ = stop.cancelled() => false,
        _ = timer.tick() => true,
    }
}

async fn assignment_loop(service: SmsServiceImpl, stop: CancellationToken) {
    let mut timer = interval(Duration::from_secs(
        service.config.assignment_reconcile_interval.max(1),
    ));
    while next_tick(&mut timer, &stop).await {
        if let Err(error) = service.reconcile_all_task_assignments().await {
            warn!(%error, "Periodic task assignment reconciliation failed");
        }
    }
}

async fn cleanup_loop(service: SmsServiceImpl, stop: CancellationToken) {
    let mut timer = interval(Duration::from_secs(service.config.cleanup_interval.max(1)));
    while next_tick(&mut timer, &stop).await {
        cleanup_once(&service).await;
    }
}

async fn cleanup_once(service: &SmsServiceImpl) {
    let timeout = service.config.heartbeat_timeout;
    let marked = service
        .node_service
        .write()
        .await
        .mark_unhealthy_nodes_offline(timeout)
        .await;
    match marked {
        Ok(nodes) if !nodes.is_empty() => info!(
            count = nodes.len(),
            ?nodes,
            "Marked unhealthy nodes offline"
        ),
        Err(error) => warn!(%error, "Failed to mark unhealthy nodes offline"),
        _ => {}
    }
    if let Err(error) = service
        .resource_service
        .cleanup_stale_resources(timeout)
        .await
    {
        warn!(%error, "Failed to clean stale resources");
    }
    let now = chrono::Utc::now().timestamp_millis();
    if let Err(error) = service
        .mailbox_service
        .collect_garbage(now.max(0) as u64)
        .await
    {
        warn!(%error, "Failed to collect orphaned mailbox records");
    }
    match service
        .tasks
        .reconcile_running(&service.instance_execution_index, now)
        .await
    {
        Ok(result) if result.reconciled > 0 => warn!(
            scanned_running = result.scanned_running,
            reconciled = result.reconciled,
            "Reconciled stale running executions"
        ),
        Err(error) => warn!(%error, "Periodic stale running execution reconciliation failed"),
        _ => {}
    }
}
