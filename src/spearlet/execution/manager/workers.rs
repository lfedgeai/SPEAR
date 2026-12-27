//! Process ownership of execution workers / 执行工作任务的进程级所有权。
use super::{
    ExecutionCompletionEvent, ExecutionError, ExecutionResult, InstanceLifecycleEvent, StopCause,
    TaskExecutionManager,
};
use std::sync::Arc;
use tokio::{
    sync::mpsc,
    task::{JoinError, JoinSet},
};
use tokio_util::{sync::CancellationToken, task::AbortOnDropHandle};

pub(super) struct WorkerInputs {
    pub(super) lifecycle: mpsc::UnboundedReceiver<InstanceLifecycleEvent>,
    pub(super) completions: mpsc::UnboundedReceiver<ExecutionCompletionEvent>,
}

/// The process retains this handle; transports only share the manager.
/// 进程持有此句柄；传输层只共享管理器。
#[must_use = "retain the worker owner until shutdown"]
pub struct ExecutionWorkers {
    manager: Arc<TaskExecutionManager>,
    stop: CancellationToken,
    maintenance: JoinSet<()>,
    dispatch: AbortOnDropHandle<Result<(), JoinError>>,
    stop_lifecycle: CancellationToken,
    lifecycle: AbortOnDropHandle<()>,
    stop_completion: CancellationToken,
    completion: AbortOnDropHandle<()>,
}

impl ExecutionWorkers {
    pub fn start(manager: Arc<TaskExecutionManager>) -> ExecutionResult<Self> {
        let inputs = manager.worker_inputs.lock().take().ok_or_else(|| {
            ExecutionError::InvalidConfiguration {
                message: "Execution workers have already been started".into(),
            }
        })?;
        let stop = CancellationToken::new();
        let stop_lifecycle = CancellationToken::new();
        let stop_completion = CancellationToken::new();
        let mut maintenance = JoinSet::new();
        let (m, t) = (manager.clone(), stop.clone());
        maintenance.spawn(async move { m.run_health_check_loop(t).await });
        let (m, t) = (manager.clone(), stop.clone());
        maintenance.spawn(async move { m.run_cleanup_loop(t).await });
        let (m, t) = (manager.clone(), stop.clone());
        maintenance.spawn(async move { m.run_metrics_collection_loop(t).await });
        let (m, t) = (manager.clone(), stop.clone());
        maintenance.spawn(async move { m.run_instance_heartbeat_loop(t).await });
        let (m, t) = (manager.clone(), stop_lifecycle.clone());
        let lifecycle =
            tokio::spawn(async move { m.run_instance_lifecycle_loop(inputs.lifecycle, t).await });
        let (m, t) = (manager.clone(), stop_completion.clone());
        let completion =
            tokio::spawn(async move { m.run_async_completion_loop(inputs.completions, t).await });
        let queue = manager.invocation.open();
        let m = manager.clone();
        let dispatch = tokio::spawn(async move { m.run_execution_work_loop(queue).await });
        Ok(Self {
            manager,
            stop,
            maintenance,
            dispatch: AbortOnDropHandle::new(dispatch),
            stop_lifecycle,
            lifecycle: AbortOnDropHandle::new(lifecycle),
            stop_completion,
            completion: AbortOnDropHandle::new(completion),
        })
    }

    /// Close ingress and wake permit waiters before joining any worker.
    /// 等待任何任务退出前先关闭准入并唤醒许可等待者。
    pub fn stop_admission(&self) {
        self.manager.invocation.close();
        self.manager.execution_semaphore.close();
        self.stop.cancel();
    }

    pub async fn shutdown(mut self) -> ExecutionResult<()> {
        self.stop_admission();
        let mut failure = None;
        let joined = (&mut self.dispatch).await.and_then(|r| r);
        record_join(&mut failure, joined);
        while let Some(result) = self.maintenance.join_next().await {
            record_join(&mut failure, result);
        }
        // A native start already admitted under its task lock may still publish an instance.
        // 已在 Task 锁内接纳的原生启动可能尚未发布实例，先等待它完成。
        for task in self.manager.list_tasks() {
            drop(self.manager.replicas.lock(task.id()).await);
        }
        // Retirement may synthesize missing async completions. Drain those last.
        // 摘除实例可能补发异步完成事件，因此最后才排空完成队列。
        for instance in self.manager.list_instances() {
            if let Err(error) = self
                .manager
                .retire_instance(&instance, StopCause::Destroy(None))
                .await
            {
                failure.get_or_insert(error);
            }
        }
        self.stop_lifecycle.cancel();
        record_join(&mut failure, (&mut self.lifecycle).await);
        self.stop_completion.cancel();
        record_join(&mut failure, (&mut self.completion).await);
        failure.map_or(Ok(()), Err)
    }
}

impl Drop for ExecutionWorkers {
    fn drop(&mut self) {
        self.stop_admission();
    }
}

fn record_join(failure: &mut Option<ExecutionError>, result: Result<(), JoinError>) {
    if let Err(error) = result {
        failure.get_or_insert_with(|| ExecutionError::RuntimeError {
            message: error.to_string(),
        });
    }
}

/// Closing the receiver retains buffered events and never interrupts a handler.
/// 关闭接收端时保留缓冲的事件，不中断正在执行的处理器。
pub(super) async fn next_event<T>(
    rx: &mut mpsc::UnboundedReceiver<T>,
    stop: &CancellationToken,
) -> Option<T> {
    tokio::select! {
        biased;
        _ = stop.cancelled(), if !rx.is_closed() => { rx.close(); rx.recv().await }
        event = rx.recv() => event,
    }
}
