//! One weakly owned sweeper per shared runtime; it never publishes or performs RPCs.
//! 每个共享 runtime 仅有一个弱引用回收任务，绝不发布内容或执行 RPC。
use super::*;
use std::sync::atomic::Ordering;

impl ProjectFilesRuntime {
    pub(in crate::spearlet::task_files) fn start_maintenance(self: &Arc<Self>) {
        self.start_with_interval(Duration::from_secs(30));
    }

    fn start_with_interval(
        self: &Arc<Self>,
        period: Duration,
    ) -> Option<tokio::task::JoinHandle<()>> {
        if self.maintenance_started.swap(true, Ordering::AcqRel) {
            return None;
        }
        let runtime = Arc::downgrade(self);
        let shutdown = self.shutdown.clone();
        Some(tokio::spawn(async move {
            let mut ticks = tokio::time::interval(period);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => return,
                    _ = ticks.tick() => {
                        let Some(runtime) = runtime.upgrade() else { return };
                        runtime.sweep(Instant::now());
                    }
                }
            }
        }))
    }

    pub(super) fn sweep(&self, now: Instant) {
        self.entries.lock().retain(|_, write| {
            if write.expired(now) {
                write.stop();
                false
            } else {
                true
            }
        });
        self.owners
            .lock()
            .retain(|_, owner| ExecutionFileOwner::retained(owner, now));
    }
}

impl Drop for ProjectFilesRuntime {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

#[cfg(test)]
#[path = "maintenance_tests.rs"]
mod tests;
