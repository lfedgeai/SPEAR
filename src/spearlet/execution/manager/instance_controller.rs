//! Admission and retirement of registered runtime instances.
//! 已注册运行时实例的执行接纳与摘除。
use super::local_instance_status_to_sms;
use super::{
    ExecutionCompletionEvent, ExecutionError, ExecutionResult, InstanceStatus,
    RuntimeExecutionStatus, StopCause, TaskExecutionManager, TaskInstance,
};
use std::{sync::Arc, time::SystemTime};
use tracing::warn;

impl TaskExecutionManager {
    pub(super) async fn bind_running_instance(
        &self,
        instance: &TaskInstance,
        execution_id: &str,
    ) -> ExecutionResult<()> {
        let retirement = instance.retirement.lock().await;
        if retirement.is_some() {
            return Err(ExecutionError::InstanceDestroyed {
                message: instance.id().into(),
            });
        }
        let status = instance.status();
        if status != InstanceStatus::Running {
            return Err(ExecutionError::RuntimeError {
                message: format!(
                    "Instance {} is not runnable for execution start (status: {:?})",
                    instance.id(),
                    status
                ),
            });
        }
        self.pending_completions.begin(execution_id);
        if let Err(error) = self.executions.start(execution_id, Some(instance.id())) {
            self.pending_completions.discard(execution_id);
            return Err(error);
        }
        instance.set_current_execution_id(Some(execution_id.into()));
        Ok(())
    }

    pub(super) async fn retire_instance(
        &self,
        instance: &Arc<TaskInstance>,
        cause: StopCause,
    ) -> ExecutionResult<()> {
        let id = instance.id();
        let mut retirement = instance.retirement.lock().await;
        if !self.instances.contains_key(id) {
            // A concurrent retirement already stopped and removed this instance.
            // 并发摘除已经停止并移除了此实例。
            return Ok(());
        }
        let active = self.executions.active_ids(id);
        if retirement.is_none() {
            if let StopCause::Idle(threshold) = &cause {
                if !active.is_empty() || !instance.is_idle(*threshold) {
                    return Ok(());
                }
            }
        }
        let (outcome, reason) = match retirement.get_or_insert(cause) {
            StopCause::Idle(_) => (RuntimeExecutionStatus::Cancelled, None),
            StopCause::Destroy(reason) => (RuntimeExecutionStatus::Cancelled, reason.clone()),
            StopCause::Failure(reason) => (RuntimeExecutionStatus::Failed, Some(reason.clone())),
        };
        instance.set_status(InstanceStatus::Stopping);
        super::super::host_api::termination::register_instance_destruction_request(
            id,
            -libc::ECANCELED,
            reason.clone(),
        );
        self.report_instance_lifecycle_state_to_sms(instance);
        if outcome == RuntimeExecutionStatus::Cancelled {
            for execution_id in &active {
                self.apply_execution_termination_request(
                    execution_id,
                    Some(reason.as_ref().map_or_else(
                        || "instance destroyed".into(),
                        |r| format!("instance destroyed: {r}"),
                    )),
                )?;
            }
        }
        let runtime = self
            .runtime_manager
            .get_runtime(&instance.config.runtime_type)
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: format!(
                    "Runtime not found for type: {:?}",
                    instance.config.runtime_type
                ),
            })?;
        runtime.stop_instance(instance).await?;
        instance.set_status(InstanceStatus::Stopped);
        // Native stop succeeded. Finish even if the runtime never sends its callback.
        // 原生停止已成功，即使运行时不再回调，也要让执行收尾。
        for execution_id in active {
            self.executions.unbind(id, &execution_id);
            let _ = self.completion_sender.send(ExecutionCompletionEvent {
                execution_id,
                execution_status: outcome,
                completed_at_ms: chrono::Utc::now().timestamp_millis(),
                duration_ms: 0,
                output: Vec::new(),
                error_message: reason.clone(),
                runtime_metadata: Default::default(),
            });
        }
        self.unregister_stopped_instance(instance).await?;
        drop(retirement);
        // The SMS cleanup is best effort and does not own the local admission lock.
        // SMS 清理是尽力而为的操作，不占用本地接纳锁。
        if let Err(error) = self
            .sms_reporter
            .delete_instance_via_sms(instance.task_id(), id)
            .await
        {
            tracing::warn!(instance_id=%id,task_id=%instance.task_id(),%error,"failed to delete instance record from SMS");
        }
        tracing::info!(instance_id=%id,"Stopped instance");
        Ok(())
    }
    /// Remove an instance only after its native runtime has stopped. / 仅在原生运行时停止后注销实例。
    async fn unregister_stopped_instance(
        &self,
        instance: &Arc<TaskInstance>,
    ) -> ExecutionResult<()> {
        let ts_ms = chrono::Utc::now().timestamp_millis();
        let current_execution_id = instance.current_execution_id().unwrap_or_default();
        self.sms_reporter.report_instance(
            instance.task_id().to_string(),
            instance.id().to_string(),
            current_execution_id,
            ts_ms,
            local_instance_status_to_sms(&instance.status()) as i32,
            instance.is_bootstrapped(),
        );

        crate::spearlet::execution::host_api::termination::clear_instance_destruction_request(
            instance.id(),
        );

        self.instances.remove(instance.id());
        self.scheduler.remove_instance(&instance.id).await?;

        let task_id = instance.task_id();
        if let Some(task_entry) = self.tasks.get(task_id) {
            let task = task_entry.value();
            if let Err(e) = task.remove_instance(instance.id()) {
                warn!(
                    "Failed to remove instance {} from task {}: {}",
                    instance.id(),
                    task_id,
                    e
                );
            }
            if task.instance_count() == 0 {
                self.sms_reporter.update_task_status(
                    task_id,
                    self.task_status_to_sms(task),
                    Some("no instances".to_string()),
                );
            }
        }

        // Update statistics / 更新统计信息
        {
            let mut stats = self.statistics.write();
            stats.active_instances = self.instances.len() as u64;
        }

        Ok(())
    }

    pub(super) async fn process_health_checks_once(&self) {
        for instance in self.list_instances() {
            let retry = instance.retirement.lock().await.clone();
            if let Some(cause) = retry {
                if let Err(error) = self.retire_instance(&instance, cause).await {
                    warn!(instance_id=%instance.id(),%error,"instance retirement retry failed");
                }
                continue;
            }
            if let Some(runtime) = self
                .runtime_manager
                .get_runtime(&instance.config.runtime_type)
            {
                match runtime.health_check(&instance).await {
                    Ok(true) => {
                        instance.update_metrics(|m| {
                            m.health_check_successes = m.health_check_successes.saturating_add(1);
                            m.health_check_failures = 0;
                            m.last_health_check_time = Some(SystemTime::now());
                        });
                    }
                    Ok(false) | Err(_) => {
                        let retirement = instance.retirement.lock().await;
                        if retirement.is_some() {
                            continue;
                        }
                        instance.set_status(InstanceStatus::Unhealthy);
                        instance.update_metrics(|m| {
                            m.health_check_failures = m.health_check_failures.saturating_add(1);
                            m.last_health_check_time = Some(SystemTime::now());
                        });

                        let threshold = self
                            .tasks
                            .get(instance.task_id())
                            .map(|t| t.value().spec.health_check.failure_threshold)
                            .unwrap_or(1);
                        drop(retirement);
                        if instance.get_metrics().health_check_failures >= threshold {
                            if let Err(error) = self
                                .retire_instance(
                                    &instance,
                                    StopCause::Failure("instance health check failed".into()),
                                )
                                .await
                            {
                                warn!(instance_id=%instance.id(),%error,"failed to retire unhealthy instance");
                            }
                        }
                    }
                }
            }
        }
        self.reconcile_underprovisioned_tasks_once().await;
    }
}
