use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::spearlet::controller::Controller;
use crate::spearlet::execution::TaskExecutionManager;

/// Poll authoritative assignments independently of event subscriptions.
/// 独立于事件订阅，定期拉取权威分配状态。
pub struct TaskAssignmentReconciler {
    manager: Arc<TaskExecutionManager>,
    cancel: CancellationToken,
}

impl TaskAssignmentReconciler {
    pub fn new(manager: Arc<TaskExecutionManager>) -> Self {
        Self {
            manager,
            cancel: CancellationToken::new(),
        }
    }

    async fn run(&self, period: Duration) {
        let mut ticker = tokio::time::interval(period);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = self.cancel.cancelled() => return,
                _ = ticker.tick() => {}
            }
            // Finish application of a snapshot before stopping; never cancel halfway through mutation.
            // 停止前完成本轮快照应用，避免在状态修改中途取消。
            if let Err(error) = self.manager.reconcile_assignments_from_sms(None).await {
                warn!(error = %error, "Task assignment full reconcile failed");
            }
        }
    }
}

#[async_trait::async_trait]
impl Controller for TaskAssignmentReconciler {
    fn name(&self) -> &'static str {
        "task_assignment_reconciler"
    }

    async fn serve(&self) -> std::io::Result<()> {
        self.run(Duration::from_secs(15)).await;
        Ok(())
    }

    fn shutdown(&self) {
        self.cancel.cancel();
    }
}

#[cfg(test)]
pub(crate) mod tests;
