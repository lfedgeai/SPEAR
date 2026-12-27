//! Durable deletion intent followed by best-effort eager completion.
//! 持久化删除意图，随后尽力执行主动收尾。
use super::*;

impl TaskLifecycle {
    pub(crate) async fn request_deletion(
        &self,
        task_id: String,
        reason: String,
        force: bool,
    ) -> Result<DeletionOutcome, SmsError> {
        validate_task_id(&task_id)?;
        let application = self.clone();
        // Once launched, the worker owns writes and compensation despite caller cancellation.
        // worker 启动后拥有写入和补偿，调用方取消不会中断它。
        self.tasks
            .mutation_tracker
            .spawn(async move { application.request_inner(task_id, reason, force).await })?
            .await
            .map_err(worker_error)?
    }

    async fn request_inner(
        &self,
        task_id: String,
        reason: String,
        force: bool,
    ) -> Result<DeletionOutcome, SmsError> {
        let membership = self.projects.membership.clone().read_owned().await;
        let mut registry = self.tasks.registry.clone().write_owned().await;
        let Some(mut task) = self.tasks.task_repository.get_task(&task_id).await? else {
            drop(registry);
            drop(membership);
            if !self.complete_inner(&task_id).await?.is_complete() {
                return Err(SmsError::ServiceUnavailable(
                    "Task deletion cleanup is pending".into(),
                ));
            }
            return Ok(DeletionOutcome::AlreadyDeleted);
        };
        let repeated = task.status == TaskStatus::Deleting as i32;
        if !repeated {
            let previous = task.clone();
            task.status = TaskStatus::Deleting as i32;
            task.desired_replicas = 0;
            task.deletion_requested_at = chrono::Utc::now().timestamp();
            task.deletion_reason = reason;
            if force {
                task.metadata.insert("delete_force".into(), "true".into());
            }
            self.persist_change(&mut registry, &previous, &task).await?;
        }
        drop(registry);
        drop(membership);
        // Deleting always desires no instances; no dependency validation is necessary.
        // 删除中始终不需要实例，不必再次校验依赖。
        self.placement
            .remove(&task_id, chrono::Utc::now().timestamp_millis())
            .await;
        let completion = match self.complete_inner(&task_id).await {
            Ok(result) if result.is_complete() => return Ok(DeletionOutcome::Deleted),
            Ok(result) => Some(result),
            Err(error) => {
                tracing::warn!(task_id, %error, "Task eager deletion completion failed");
                None
            }
        };
        Ok(DeletionOutcome::Pending {
            task: Box::new(task),
            repeated,
            completion,
        })
    }
}
