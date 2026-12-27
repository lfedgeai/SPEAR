//! Create, start and publish a runtime instance.
//! 创建、启动并发布运行时实例。
use super::*;
use crate::spearlet::execution::{
    instance::{ArtifactSnapshot, InstanceConfig},
    runtime::Runtime,
};

impl TaskExecutionManager {
    /// Ensure the task can still create a new instance. / 确保该 task 仍允许创建新实例。
    fn ensure_instance_capacity(&self, task: &Arc<Task>) -> ExecutionResult<()> {
        if task.instance_count() >= self.config.max_instances_per_task {
            return Err(ExecutionError::ResourceExhausted {
                message: format!(
                    "Maximum instances per task limit reached: {}",
                    self.config.max_instances_per_task
                ),
            });
        }
        Ok(())
    }

    /// Resolve the runtime implementation for a task. / 为 task 解析对应的 runtime 实现。
    fn resolve_runtime_for_task(&self, task: &Arc<Task>) -> ExecutionResult<&dyn Runtime> {
        self.runtime_manager
            .get_runtime(&task.spec.runtime_type)
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: format!("Runtime not found for type: {:?}", task.spec.runtime_type),
            })
    }

    /// Build instance config and inject artifact snapshot when available. / 构建实例配置，并在可用时注入 artifact 快照。
    fn prepare_instance_config(&self, task: &Arc<Task>) -> InstanceConfig {
        let mut instance_config = task.create_instance_config();
        if let Some(artifact_entry) = self.artifacts.get(task.artifact_id()) {
            let artifact = artifact_entry.value();
            instance_config.artifact = Some(ArtifactSnapshot {
                location: artifact.spec.location.clone(),
                checksum_sha256: artifact.spec.checksum_sha256.clone(),
            });
            debug!(
                task_id = %task.id(),
                artifact_id = %task.artifact_id(),
                location = %artifact.spec.location.clone().unwrap_or_default(),
                checksum = %artifact.spec.checksum_sha256.clone().unwrap_or_default(),
                "Injected artifact snapshot into instance config"
            );
        } else {
            debug!(
                task_id = %task.id(),
                artifact_id = %task.artifact_id(),
                "Artifact not found in manager when preparing instance; snapshot injection skipped"
            );
        }
        instance_config
    }

    /// A native handle exists but never became a usable replica. / 已有原生句柄，但未成为可用副本。
    async fn discard_unregistered(
        runtime: &dyn Runtime,
        instance: &Arc<TaskInstance>,
        error: &ExecutionError,
    ) {
        instance.set_status(InstanceStatus::Error(error.to_string()));
        if let Err(stop_error) = runtime.stop_instance(instance).await {
            warn!(
                instance_id = %instance.id(),
                task_id = %instance.task_id(),
                error = %stop_error,
                "failed to stop instance after startup failure"
            );
        }
        if let Err(cleanup_error) = runtime.cleanup_instance(instance).await {
            warn!(
                instance_id = %instance.id(),
                task_id = %instance.task_id(),
                error = %cleanup_error,
                "failed to cleanup instance after startup failure"
            );
        }
    }

    /// Register a started instance into manager, task, scheduler, and metrics. / 将已启动实例注册到 manager、task、scheduler 与指标中。
    async fn register_started_instance(
        &self,
        task: &Arc<Task>,
        instance: &Arc<TaskInstance>,
    ) -> ExecutionResult<()> {
        // Serialize publication with early fatal events and retirement, not with other tasks.
        // 注册与早到的致命事件及摘除按实例串行，不阻塞其他 Task。
        let retirement = instance.retirement.lock().await;
        if retirement.is_some()
            || matches!(
                instance.status(),
                InstanceStatus::Stopped | InstanceStatus::Stopping | InstanceStatus::Error(_)
            )
        {
            return Err(ExecutionError::InstanceDestroyed {
                message: format!("instance {} stopped before registration", instance.id()),
            });
        }
        task.add_instance(instance.clone())?;
        instance.set_status(InstanceStatus::Running);
        instance.set_health_status(HealthStatus::Healthy);
        self.instances
            .insert(instance.id().to_string(), instance.clone());
        if let Err(error) = self.scheduler.add_instance(instance.clone()).await {
            self.instances.remove(instance.id());
            task.remove_instance(instance.id())?;
            return Err(error);
        }

        self.sms_reporter.update_task_status(
            task.id(),
            self.task_status_to_sms(task),
            Some("instance initialized".to_string()),
        );

        {
            let mut stats = self.statistics.write();
            stats.active_instances = self.instances.len() as u64;
        }

        self.report_instance_lifecycle_state_to_sms(instance);
        Ok(())
    }

    pub async fn create_instance_for_task(
        &self,
        task: &Arc<Task>,
    ) -> ExecutionResult<Arc<TaskInstance>> {
        let guard = self.replicas.lock(task.id()).await;
        let manager = self.clone();
        let task = task.clone();
        tokio::spawn(async move {
            let _guard = guard;
            manager.start_instance_locked(&task).await
        })
        .await
        .map_err(|e| ExecutionError::RuntimeError {
            message: e.to_string(),
        })?
    }

    pub(super) async fn start_instance_locked(
        &self,
        task: &Arc<Task>,
    ) -> ExecutionResult<Arc<TaskInstance>> {
        if task.is_stopping_or_stopped()
            || !self
                .get_task_by_id(task.id())
                .is_some_and(|current| Arc::ptr_eq(&current, task))
        {
            return Err(ExecutionError::InstanceDestroyed {
                message: format!("task {} is being deleted", task.id()),
            });
        }
        // Checked under the task's replica lock; shutdown waits for starts past this point.
        // 在 Task 的副本锁内检查；停机会等待已越过此处的启动操作。
        if self.execution_semaphore.is_closed() {
            return Err(ExecutionError::RuntimeError {
                message: "Cannot start an instance during execution shutdown".into(),
            });
        }
        self.ensure_instance_capacity(task)?;
        let runtime = self.resolve_runtime_for_task(task)?;
        let instance_config = self.prepare_instance_config(task);
        let timeout_ms = self.config.instance_creation_timeout_ms;
        let instance = timeout(
            Duration::from_millis(timeout_ms),
            runtime.create_instance(&instance_config),
        )
        .await
        .map_err(|_| ExecutionError::ExecutionTimeout { timeout_ms })??;
        let result = match runtime.start_instance(&instance).await {
            Ok(()) => self.register_started_instance(task, &instance).await,
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            Self::discard_unregistered(runtime, &instance, &error).await;
            return Err(error);
        }

        info!("Created new instance: {}", instance.id());
        Ok(instance)
    }
}
