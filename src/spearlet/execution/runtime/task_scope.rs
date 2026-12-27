//! Structured host work: scheduling is independent of business operations and FDs.
//! 结构化宿主任务：调度独立于业务操作和 FD。

use futures::{future::BoxFuture, FutureExt};
use parking_lot::Mutex;
use std::{future::Future, panic::AssertUnwindSafe, sync::Arc, time::Duration};
use tokio::runtime::Handle;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskFailure {
    Cancelled,
    Timeout,
    Panicked,
}

/// Run cancellable work while keeping its resource owner alive for async cleanup.
/// 执行可取消工作，同时保留资源所有者以便进行异步清理。
pub struct TaskContext {
    cancel: CancellationToken,
    cancelled: BoxFuture<'static, ()>,
    deadline: Option<tokio::time::Instant>,
}

impl TaskContext {
    pub async fn run<T>(self, work: impl Future<Output = T>) -> Result<T, TaskFailure> {
        let deadline = async {
            match self.deadline {
                Some(deadline) => tokio::time::sleep_until(deadline).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err(TaskFailure::Cancelled),
            _ = self.cancelled => Err(TaskFailure::Cancelled),
            _ = deadline => Err(TaskFailure::Timeout),
            result = AssertUnwindSafe(work).catch_unwind() =>
                result.map_err(|_| TaskFailure::Panicked),
        }
    }
}

#[derive(Debug)]
struct Inner {
    closed: Mutex<bool>,
    cancel: CancellationToken,
    abort: CancellationToken,
    tracker: TaskTracker,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.abort.cancel();
        self.tracker.close();
    }
}

#[derive(Clone, Debug)]
pub struct HostTaskScope(Arc<Inner>);

impl Default for HostTaskScope {
    fn default() -> Self {
        Self(Arc::new(Inner {
            closed: Mutex::new(false),
            cancel: CancellationToken::new(),
            abort: CancellationToken::new(),
            tracker: TaskTracker::new(),
        }))
    }
}

impl HostTaskScope {
    pub fn is_closed(&self) -> bool {
        *self.0.closed.lock()
    }

    /// Admission and closure share one lock: shutdown cannot miss a newly accepted task.
    /// 接收任务与关闭共用一把锁，shutdown 不会遗漏刚接收的任务。
    pub fn spawn<F, T>(
        &self,
        runtime: &Handle,
        cancelled: impl Future<Output = ()> + Send + 'static,
        timeout: Option<Duration>,
        work: F,
        complete: impl FnOnce(Result<T, TaskFailure>) + Send + 'static,
    ) -> bool
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        self.spawn_with_context(runtime, cancelled, timeout, move |context| async move {
            complete(context.run(work).await);
        })
    }

    /// The runner awaits context.run(work), then bounded cleanup, in the same tracked task.
    /// runner 在同一个被跟踪任务中等待 context.run(work)，然后执行有界清理。
    /// Do not spawn detached cleanup or put unbounded work outside context.run.
    /// 不要启动分离的清理任务，也不要在 context.run 之外执行无界工作。
    pub fn spawn_with_context<F>(
        &self,
        runtime: &Handle,
        cancelled: impl Future<Output = ()> + Send + 'static,
        timeout: Option<Duration>,
        run: impl FnOnce(TaskContext) -> F + Send + 'static,
    ) -> bool
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let closed = self.0.closed.lock();
        if *closed {
            return false;
        }
        let context = TaskContext {
            cancel: self.0.cancel.clone(),
            cancelled: Box::pin(cancelled),
            deadline: timeout.map(|duration| tokio::time::Instant::now() + duration),
        };
        let abort = self.0.abort.clone();
        self.0.tracker.spawn_on(
            async move {
                tokio::select! {
                    biased;
                    _ = abort.cancelled() => {}
                    _ = run(context) => {}
                }
            },
            runtime,
        );
        true
    }

    /// Track borrowed, possibly non-Send work without moving it off the caller's thread.
    /// 跟踪借用的、可能非 Send 的工作，不将其移出调用者线程。
    /// The runner owns bounded cleanup after context.run, just like a spawned task.
    /// runner 与后台任务一样，在 context.run 之后负责有界清理。
    pub async fn run_inline<F, T>(
        &self,
        cancelled: impl Future<Output = ()> + Send + 'static,
        timeout: Option<Duration>,
        run: impl FnOnce(TaskContext) -> F,
    ) -> Result<T, TaskFailure>
    where
        F: Future<Output = T>,
    {
        let (context, _tracked) = {
            let closed = self.0.closed.lock();
            if *closed {
                return Err(TaskFailure::Cancelled);
            }
            let context = TaskContext {
                cancel: self.0.cancel.clone(),
                cancelled: Box::pin(cancelled),
                deadline: timeout.map(|duration| tokio::time::Instant::now() + duration),
            };
            (context, self.0.tracker.token())
        };
        Ok(run(context).await)
    }

    pub fn cancel(&self) {
        *self.0.closed.lock() = true;
        self.0.cancel.cancel();
        self.0.tracker.close();
    }

    /// Await after releasing host/FD locks; cancellation also drops pending I/O futures.
    /// 释放 host/FD 锁后等待；取消也会丢弃正在等待的 I/O future。
    pub async fn shutdown(&self) {
        self.shutdown_with_grace(Duration::from_secs(3)).await;
    }

    /// Give owned async cleanup a grace period, then drop remaining spawned futures.
    /// 为异步清理保留宽限期，随后丢弃剩余后台 future。
    /// Borrowed inline work must unwind on its caller; this cannot preempt synchronous code.
    /// 借用的 inline 工作必须在调用线程退出；此机制不能抢占同步代码。
    async fn shutdown_with_grace(&self, grace: Duration) {
        self.cancel();
        if tokio::time::timeout(grace, self.0.tracker.wait())
            .await
            .is_ok()
        {
            return;
        }
        tracing::warn!("host task cleanup exceeded grace period; aborting spawned work");
        self.0.abort.cancel();
        self.0.tracker.wait().await;
    }
}
