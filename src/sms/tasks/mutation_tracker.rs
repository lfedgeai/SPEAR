//! Track admitted Task mutations until they finish, even if the RPC is cancelled.
//! 跟踪已接纳的 Task 变更直至结束，即使对应的 RPC 已取消。
use crate::sms::services::error::SmsError;
use parking_lot::Mutex;
use std::{future::Future, sync::Arc};
use tokio::task::JoinHandle;
use tokio_util::task::TaskTracker;

#[derive(Clone, Debug, Default)]
pub(crate) struct TaskMutationTracker(Arc<Mutex<TaskTracker>>);

impl TaskMutationTracker {
    pub(super) fn spawn<F>(&self, mutation: F) -> Result<JoinHandle<F::Output>, SmsError>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        // TaskTracker alone permits spawn after close; serialize admission with close.
        // TaskTracker 关闭后仍允许 spawn，因此必须将准入与关闭串行化。
        let tracker = self.0.lock();
        if tracker.is_closed() {
            return Err(SmsError::ServiceUnavailable(
                "Task writes are draining".into(),
            ));
        }
        Ok(tracker.spawn(mutation))
    }

    pub(crate) async fn drain(&self) {
        let tracker = {
            let tracker = self.0.lock();
            tracker.close();
            tracker.clone()
        };
        tracker.wait().await;
    }
}
