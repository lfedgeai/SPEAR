//! Periodic local maintenance; worker ownership is unchanged.
//! 周期性本地维护；工作任务所有权保持不变。
use super::*;
use tokio_util::sync::CancellationToken;

// Observe shutdown between passes; an active pass keeps its mutation locks.
// 两轮之间检查停机，已开始的维护操作继续持有变更锁。
async fn next_tick(interval: &mut tokio::time::Interval, stop: &CancellationToken) -> bool {
    tokio::select! {
        biased;
        _ = stop.cancelled() => false,
        _ = interval.tick() => true,
    }
}

impl TaskExecutionManager {
    /// Health check loop / 健康检查循环
    pub(super) async fn run_health_check_loop(&self, stop: CancellationToken) {
        let mut interval =
            tokio::time::interval(Duration::from_millis(self.config.health_check_interval_ms));

        while next_tick(&mut interval, &stop).await {
            self.process_health_checks_once().await;
        }
    }

    /// Metrics collection loop / 指标收集循环
    pub(super) async fn run_metrics_collection_loop(&self, stop: CancellationToken) {
        let mut interval = tokio::time::interval(Duration::from_millis(
            self.config.metrics_collection_interval_ms,
        ));

        while next_tick(&mut interval, &stop).await {
            let instances: Vec<Arc<TaskInstance>> =
                self.instances.iter().map(|e| e.value().clone()).collect();

            for instance in instances {
                match instance.status() {
                    InstanceStatus::Ready | InstanceStatus::Running | InstanceStatus::Busy => {}
                    _ => continue,
                }

                if let Some(runtime) = self
                    .runtime_manager
                    .get_runtime(&instance.config.runtime_type)
                {
                    if let Ok(metrics) = runtime.get_metrics(&instance).await {
                        debug!(
                            "Collected metrics for instance {}: {:?}",
                            instance.id(),
                            metrics
                        );
                    }
                }
            }
        }
    }

    pub(super) async fn run_instance_heartbeat_loop(&self, stop: CancellationToken) {
        let mut interval = tokio::time::interval(Duration::from_millis(
            self.config.instance_heartbeat_interval_ms.max(1),
        ));

        while next_tick(&mut interval, &stop).await {
            let ts_ms = chrono::Utc::now().timestamp_millis();
            let instances: Vec<Arc<TaskInstance>> =
                self.instances.iter().map(|e| e.value().clone()).collect();

            for instance in instances {
                match instance.status() {
                    InstanceStatus::Ready | InstanceStatus::Running | InstanceStatus::Busy => {}
                    _ => continue,
                }
                let current_execution_id = instance.current_execution_id().unwrap_or_default();
                self.sms_reporter.report_instance(
                    instance.task_id.clone(),
                    instance.id().to_string(),
                    current_execution_id,
                    ts_ms,
                    observed_instance_status_to_sms(
                        &instance.status(),
                        instance.current_execution_id().is_some(),
                    ) as i32,
                    instance.is_bootstrapped(),
                );
            }
        }
    }

    /// Cleanup loop / 清理循环
    pub(super) async fn run_cleanup_loop(&self, stop: CancellationToken) {
        let mut interval =
            tokio::time::interval(Duration::from_millis(self.config.cleanup_interval_ms));

        while next_tick(&mut interval, &stop).await {
            let now = SystemTime::now();

            // Cleanup idle instances / 清理空闲实例
            let mut instances_to_remove = Vec::new();
            let idle_threshold = Duration::from_millis(self.config.instance_idle_timeout_ms);
            for instance_entry in self.instances.iter() {
                let instance = instance_entry.value();
                if instance.is_idle(idle_threshold) {
                    instances_to_remove.push(instance.clone());
                }
            }

            for instance in instances_to_remove {
                if let Err(e) = self
                    .retire_instance(&instance, StopCause::Idle(idle_threshold))
                    .await
                {
                    warn!("Failed to cleanup idle instance {}: {}", instance.id(), e);
                }
            }

            // Cleanup idle tasks / 清理空闲任务
            let mut tasks_to_remove = Vec::new();
            let is_idle_task = |task: &Task| {
                task.instance_count() == 0
                    && (!task.is_retained_when_idle()
                        || task.time_since_update().as_millis()
                            > self.config.task_idle_timeout_ms as u128)
            };
            for task_entry in self.tasks.iter() {
                let task_id = task_entry.key().clone();
                let task = task_entry.value();
                if is_idle_task(task) {
                    tasks_to_remove.push(task_id);
                }
            }

            for task_id in tasks_to_remove {
                let _guard = self.replicas.lock(&task_id).await;
                if let Some((_, task)) =
                    self.tasks.remove_if(&task_id, |_, task| is_idle_task(task))
                {
                    // Publish INACTIVE before removal / 移除前上报INACTIVE状态
                    self.sms_reporter.update_task_status(
                        task.id(),
                        self.task_status_to_sms(&task),
                        Some("cleanup".to_string()),
                    );
                    if let Some(artifact_entry) = self.artifacts.get(task.artifact_id()) {
                        let artifact = artifact_entry.value();
                        if let Err(e) = artifact.remove_task(task.id()) {
                            warn!(
                                "Failed to remove task {} from artifact {}: {}",
                                task_id,
                                task.artifact_id(),
                                e
                            );
                        }
                    }
                    info!("Cleaned up idle task: {}", task_id);
                }
                self.replicas.release_unused_lock(&task_id);
            }

            // Cleanup idle artifacts / 清理空闲 artifact
            let mut artifacts_to_remove = Vec::new();
            for artifact_entry in self.artifacts.iter() {
                let artifact_id = artifact_entry.key().clone();
                let artifact = artifact_entry.value();
                if artifact.task_count() == 0 {
                    let idle_duration = artifact.time_since_update();
                    if idle_duration.as_millis() > self.config.artifact_idle_timeout_ms as u128 {
                        artifacts_to_remove.push(artifact_id);
                    }
                }
            }

            for artifact_id in artifacts_to_remove {
                if let Some((_, _artifact)) = self.artifacts.remove(&artifact_id) {
                    info!("Cleaned up idle artifact: {}", artifact_id);
                }
            }

            let completed_execution_ttl = Duration::from_millis(self.config.task_idle_timeout_ms);
            self.executions.expire(now, completed_execution_ttl);
        }
    }
}
