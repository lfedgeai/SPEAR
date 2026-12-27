//! Task-scoped replica targets and reconciliation.
//! 按 Task 管理副本目标和对账。
use super::*;
use tokio::sync::OwnedMutexGuard;

#[derive(Default)]
pub(super) struct ReplicaController {
    pub(super) desired: DashMap<TaskId, u32>,
    locks: DashMap<TaskId, Arc<Mutex<()>>>,
}

impl ReplicaController {
    pub(super) async fn lock(&self, task_id: &str) -> OwnedMutexGuard<()> {
        let lock = self.locks.entry(task_id.into()).or_default().clone();
        lock.lock_owned().await
    }

    pub(super) fn forget(&self, task_id: &str) {
        self.desired.remove(task_id);
        self.release_unused_lock(task_id);
    }

    pub(super) fn release_unused_lock(&self, task_id: &str) {
        // Keep the same lock while another caller is waiting.
        // 有调用方正在等待时保留同一把锁。
        self.locks
            .remove_if(task_id, |_, lock| Arc::strong_count(lock) == 2);
    }
}

impl TaskExecutionManager {
    pub async fn reconcile_node_task_assignments(
        &self,
        desired_by_task: &std::collections::HashMap<String, u32>,
    ) -> ExecutionResult<()> {
        // A failed materialization can leave a target without a local task.
        // 物化失败可能留下没有本地 Task 的目标，因此完整快照必须同时核对两者。
        let missing: std::collections::HashSet<_> = self
            .tasks
            .iter()
            .filter(|row| !desired_by_task.contains_key(row.key()))
            .map(|row| row.key().clone())
            .chain(
                self.replicas
                    .desired
                    .iter()
                    .filter(|row| *row.value() != 0 && !desired_by_task.contains_key(row.key()))
                    .map(|row| row.key().clone()),
            )
            .collect();
        for task_id in missing {
            self.reconcile_task_replica_assignment(&task_id, 0).await?;
        }
        for (task_id, desired) in desired_by_task {
            self.reconcile_task_replica_assignment(task_id, *desired)
                .await?;
        }
        Ok(())
    }

    pub async fn reconcile_task_replica_assignment(
        &self,
        task_id: &str,
        desired_instances: u32,
    ) -> ExecutionResult<()> {
        let guard = self.replicas.lock(task_id).await;
        self.replicas
            .desired
            .insert(task_id.into(), desired_instances);
        self.apply_replica_target(task_id, desired_instances, guard)
            .await
    }

    async fn apply_replica_target(
        &self,
        task_id: &str,
        desired: u32,
        guard: OwnedMutexGuard<()>,
    ) -> ExecutionResult<()> {
        let task = self.get_task_by_id(task_id);
        if task.as_ref().map_or(desired == 0, |t| {
            t.is_stopping_or_stopped() || t.instance_count() == desired as usize
        }) {
            return Ok(());
        }
        // Once native mutation starts, dropping the caller must not abandon a partial registration.
        // 原生变更开始后，即使调用方退出，也不能遗留注册到一半的实例。
        let manager = self.clone();
        let id = task_id.to_owned();
        tokio::spawn(async move {
            let _guard = guard;
            let task = match task {
                Some(t) => t,
                None => manager.fetch_and_materialize_local_task_by_id(&id).await?,
            };
            manager.resize_locked(&task, desired as usize).await
        })
        .await
        .map_err(|e| ExecutionError::RuntimeError {
            message: e.to_string(),
        })?
    }

    async fn resize_locked(&self, task: &Arc<Task>, desired: usize) -> ExecutionResult<()> {
        let actual = task.instance_count();
        if actual <= desired {
            for _ in actual..desired {
                self.start_instance_locked(task).await?;
            }
            return Ok(());
        }
        let mut instances = task.list_instances();
        let instances_to_remove = instances.len().saturating_sub(desired);
        instances.sort_by(|a, b| {
            a.current_execution_id()
                .is_some()
                .cmp(&b.current_execution_id().is_some())
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
        for instance in instances.into_iter().take(instances_to_remove) {
            self.retire_instance(&instance, StopCause::Destroy(None))
                .await?;
        }
        Ok(())
    }

    pub async fn ensure_task_meets_desired_replicas(&self, task_id: &str) -> ExecutionResult<()> {
        if !self.replicas.desired.contains_key(task_id) {
            return Ok(());
        }
        let guard = self.replicas.lock(task_id).await;
        let Some(task) = self.get_task_by_id(task_id) else {
            return Ok(());
        };
        let Some(desired_instances) = self.replicas.desired.get(task_id).map(|v| *v) else {
            return Ok(());
        };
        if task.instance_count() >= desired_instances as usize {
            return Ok(());
        }
        self.apply_replica_target(task_id, desired_instances, guard)
            .await
    }

    pub(super) async fn reconcile_underprovisioned_tasks_once(&self) {
        let task_ids: Vec<_> = self
            .replicas
            .desired
            .iter()
            .map(|entry| entry.key().clone())
            .collect();
        for task_id in task_ids {
            if let Err(error) = self.ensure_task_meets_desired_replicas(&task_id).await {
                warn!(
                    task_id = %task_id,
                    error = %error,
                    "Failed to reconcile underprovisioned task replicas"
                );
            }
        }
    }
}
