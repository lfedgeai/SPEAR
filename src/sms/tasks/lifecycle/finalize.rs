//! Finalize only deletion intent; never resurrect a durably deleted task.
//! 只收尾有删除意图的任务；不复活已持久删除的任务。
use super::*;
use crate::sms::running_execution_reconciler::reconcile_running_executions_for_task;

impl TaskLifecycle {
    pub(crate) async fn complete_deletion(
        &self,
        task_id: String,
    ) -> Result<DeletionCompletion, SmsError> {
        validate_task_id(&task_id)?;
        let application = self.clone();
        self.tasks
            .mutation_tracker
            .spawn(async move { application.complete_inner(&task_id).await })?
            .await
            .map_err(worker_error)?
    }

    pub(super) async fn complete_inner(
        &self,
        task_id: &str,
    ) -> Result<DeletionCompletion, SmsError> {
        let membership = self.projects.membership.clone().read_owned().await;
        let mut registry = self.tasks.registry.clone().write_owned().await;
        let previous = self.tasks.task_repository.get_task(task_id).await?;
        if previous
            .as_ref()
            .is_some_and(|task| task.status != TaskStatus::Deleting as i32)
        {
            return Ok(DeletionCompletion::NotDeleting);
        }
        let now = chrono::Utc::now().timestamp_millis();
        if previous.is_some() {
            let fresh = self
                .index
                .task_members(task_id)
                .await?
                .iter()
                .filter(|i| {
                    i.last_seen_ms > 0
                        && now.saturating_sub(i.last_seen_ms) <= self.index.stale_after_ms()
                })
                .count();
            if fresh != 0 {
                return Ok(DeletionCompletion::Pending(fresh));
            }
        }
        if let Err(error) = self
            .tasks
            .task_repository
            .delete_task_durable(task_id)
            .await
        {
            // Consumers are still active, so restoring a partially removed snapshot is safe.
            // consumer 仍活跃，因此可以安全恢复部分删除的快照。
            if let Some(task) = &previous {
                self.restore(&mut registry, task)
                    .await
                    .map_err(|rollback| {
                        SmsError::Database(format!(
                            "Task deletion failed: {error}; compensation failed: {rollback}"
                        ))
                    })?;
            }
            return Err(error);
        }
        registry.remove_task(task_id).await?;
        // Once absence is durable, cleanup is forward-only. A retry also handles missing tasks.
        // 确认持久化缺失后只向前清理，重试也会处理已缺失的任务。
        let released = self
            .tasks
            .object_consumer_repository
            .release_task_consumers(task_id)
            .await;
        drop(registry);
        drop(membership);
        let cleanup = self.cleanup(task_id, now).await;
        released?;
        cleanup?;
        self.tasks
            .task_repository
            .finish_deletion_cleanup(task_id)
            .await?;
        Ok(if previous.is_some() {
            DeletionCompletion::Deleted
        } else {
            DeletionCompletion::AlreadyDeleted
        })
    }

    async fn cleanup(&self, task_id: &str, now: i64) -> Result<(), SmsError> {
        for member in self.index.task_members(task_id).await? {
            // Complete mailbox cleanup before forgetting membership so a retry has its ID.
            // 先处理邮箱再摘除成员，保证失败重试时仍能找到实例 ID。
            self.mailbox
                .mark_mailbox_orphaned(&format!("agent/{}", member.instance_id))
                .await?;
            self.index
                .retire(
                    &member.instance_id,
                    task_id,
                    &member.node_uuid,
                    crate::sms::instance_execution_index::RetirementReason::OwnerDeletedUnconfirmed,
                    now,
                )
                .await?;
        }
        // Only durable task absence justifies closing leftover executions.
        // 仅在任务已持久删除后收尾遗留执行。
        reconcile_running_executions_for_task(&self.index, task_id, "task_deleted", now).await?;
        self.placement.remove(task_id, now).await;
        self.tasks
            .operational_state_repository
            .delete_state(task_id)
            .await?;
        self.mailbox
            .mark_mailbox_orphaned(&format!("task/{task_id}"))
            .await?;
        Ok(())
    }
}
