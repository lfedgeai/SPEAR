//! Native instance lifecycle observations.
//! 原生实例生命周期观测。
use super::*;

impl TaskExecutionManager {
    /// Consume runtime-reported instance lifecycle events from all runtimes.
    /// 消费所有运行时上报的实例生命周期事件。
    pub(super) async fn run_instance_lifecycle_loop(
        &self,
        mut receiver: mpsc::UnboundedReceiver<InstanceLifecycleEvent>,
        stop: tokio_util::sync::CancellationToken,
    ) {
        while let Some(event) = super::workers::next_event(&mut receiver, &stop).await {
            self.handle_instance_lifecycle_event(event).await;
        }
    }

    /// Synthesize a failed execution completion when a runtime dies mid-flight.
    /// 当运行时在执行过程中异常退出时，合成一条失败的 execution 完成事件。
    fn emit_runtime_fatal_completion_if_needed(
        &self,
        instance: &Arc<TaskInstance>,
        reason: &str,
        runtime_metadata: std::collections::HashMap<String, serde_json::Value>,
    ) {
        let Some(execution_id) = instance.current_execution_id() else {
            return;
        };
        let _ = self.completion_sender.send(ExecutionCompletionEvent {
            execution_id,
            execution_status: RuntimeExecutionStatus::Failed,
            completed_at_ms: chrono::Utc::now().timestamp_millis(),
            duration_ms: 0,
            output: Vec::new(),
            error_message: Some(reason.to_string()),
            runtime_metadata,
        });
    }

    /// Apply one runtime lifecycle event to in-memory state and cleanup flows.
    /// 将单条运行时生命周期事件应用到内存状态和清理流程。
    pub(super) async fn handle_instance_lifecycle_event(&self, event: InstanceLifecycleEvent) {
        let instance = event.instance.clone();
        let mut retirement = instance.retirement.lock().await;
        if retirement.is_some() {
            return;
        }
        let instance_id = instance.id().to_string();
        let registered = self.instances.contains_key(&instance_id);

        match event.state {
            // Successful publication supersedes delayed startup acknowledgements.
            // 成功注册已确认启动，不再让迟到的启动通知回退状态。
            InstanceLifecycleState::Starting | InstanceLifecycleState::Ready if registered => {
                return
            }
            InstanceLifecycleState::Starting => {
                instance.set_status(InstanceStatus::Starting);
            }
            InstanceLifecycleState::Ready => {
                instance.set_status(InstanceStatus::Ready);
            }
            InstanceLifecycleState::Stopping => {
                instance.set_status(InstanceStatus::Stopping);
            }
            InstanceLifecycleState::Stopped => {
                instance.set_status(InstanceStatus::Stopped);
            }
            InstanceLifecycleState::FatalExit => {
                let reason = event
                    .reason
                    .clone()
                    .unwrap_or_else(|| "runtime fatal exit".to_string());
                instance.set_status(InstanceStatus::Error(reason.clone()));
                if !registered {
                    *retirement = Some(StopCause::Failure(reason.clone()));
                }
                self.emit_runtime_fatal_completion_if_needed(
                    &instance,
                    &reason,
                    event.runtime_metadata.clone(),
                );
            }
        }

        if registered {
            self.report_instance_lifecycle_state_to_sms(&instance);
        }
        drop(retirement);

        if event.state != InstanceLifecycleState::FatalExit || !registered {
            return;
        }

        let reason = event
            .reason
            .clone()
            .unwrap_or_else(|| "runtime fatal exit".to_string());
        warn!(
            instance_id = %instance_id,
            task_id = %instance.task_id(),
            phase = %event.phase.clone().unwrap_or_default(),
            reason = %reason,
            "runtime reported fatal instance exit; draining instance"
        );
        if let Err(error) = self
            .retire_instance(&instance, StopCause::Failure(reason.clone()))
            .await
        {
            warn!(
                instance_id = %instance_id,
                task_id = %instance.task_id(),
                reason = %reason,
                error = %error,
                "failed to drain instance after fatal runtime exit"
            );
        }
    }
}
