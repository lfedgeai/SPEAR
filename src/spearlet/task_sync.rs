//! Task lifecycle polling is independent of assignment and event transport failures.
//! Task 生命周期轮询独立于分配查询和事件传输故障。

use crate::spearlet::{controller::Controller, execution::TaskExecutionManager};
use std::{sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

pub struct TaskStateReconciler {
    manager: Arc<TaskExecutionManager>,
    cancel: CancellationToken,
}

impl TaskStateReconciler {
    pub fn new(manager: Arc<TaskExecutionManager>) -> Self {
        Self {
            manager,
            cancel: CancellationToken::new(),
        }
    }

    async fn run(&self) {
        let mut ticker = tokio::time::interval(Duration::from_secs(15));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = self.cancel.cancelled() => return,
                _ = ticker.tick() => {}
            }
            // Finish cleanup once started; the next tick retries incomplete work.
            // 已开始的清理不在中途取消；未完成的工作由下一轮重试。
            if let Err(error) = self.manager.reconcile_local_task_states().await {
                tracing::warn!(error = %error, "Task lifecycle reconcile failed");
            }
        }
    }
}

#[async_trait::async_trait]
impl Controller for TaskStateReconciler {
    fn name(&self) -> &'static str {
        "task_state_reconciler"
    }

    async fn serve(&self) -> std::io::Result<()> {
        self.run().await;
        Ok(())
    }

    fn shutdown(&self) {
        self.cancel.cancel();
    }
}

#[cfg(test)]
mod tests;
