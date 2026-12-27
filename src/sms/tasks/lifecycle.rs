//! Task deletion and observed updates share one serialized application boundary.
//! Task 删除和观测更新共享一个串行化的应用边界。
use std::collections::HashMap;
use std::sync::Arc;

use super::placement::TaskPlacement;
use crate::proto::sms::{Task, TaskStatus};
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::mailbox::service::MailboxServiceImpl;
use crate::sms::projects::ProjectRepository;
use crate::sms::services::error::SmsError;
use crate::sms::tasks::TaskDomainContext;
use crate::sms::tasks::TaskRegistry;

mod finalize;
mod request;
mod updates;

/// Typed outcomes keep protocol messages in the adapter.
/// 类型化结果使协议文案留在适配层。
#[derive(Debug)]
pub(crate) enum DeletionCompletion {
    Deleted,
    AlreadyDeleted,
    Pending(usize),
    NotDeleting,
}

impl DeletionCompletion {
    pub(crate) fn is_complete(&self) -> bool {
        matches!(self, Self::Deleted | Self::AlreadyDeleted)
    }
}

#[derive(Debug)]
pub(crate) enum DeletionOutcome {
    AlreadyDeleted,
    Deleted,
    Pending {
        task: Box<Task>,
        repeated: bool,
        completion: Option<DeletionCompletion>,
    },
}

/// Only observed fields may be changed; identity and deletion intent are not inputs.
/// 只允许更新观测字段；身份和删除意图不作为输入。
pub(crate) enum TaskObservation {
    Status {
        status: i32,
        updated_at: i64,
    },
    Result {
        uri: String,
        status: String,
        completed_at: i64,
        metadata: HashMap<String, String>,
    },
}

/// Clone handles, not state; no dependency on SMS or a transport server.
/// 只克隆句柄，不复制状态；不依赖 SMS 或协议服务器。
#[derive(Clone)]
pub(crate) struct TaskLifecycle {
    tasks: TaskDomainContext,
    projects: Arc<ProjectRepository>,
    index: Arc<InstanceExecutionIndex>,
    placement: TaskPlacement,
    mailbox: Arc<MailboxServiceImpl>,
}

impl TaskLifecycle {
    pub(crate) fn new(
        tasks: TaskDomainContext,
        projects: Arc<ProjectRepository>,
        index: Arc<InstanceExecutionIndex>,
        placement: TaskPlacement,
        mailbox: Arc<MailboxServiceImpl>,
    ) -> Self {
        Self {
            tasks,
            projects,
            index,
            placement,
            mailbox,
        }
    }

    /// Serialize against registration, deletion and observed updates.
    /// 与注册、删除以及观测更新串行化。
    async fn restore(&self, registry: &mut TaskRegistry, task: &Task) -> Result<(), SmsError> {
        // Protection precedes any restored durable reference, including uncertain writes.
        // 恢复持久引用前先恢复保护，包括结果不确定的写入。
        self.tasks
            .object_consumer_repository
            .sync_task_consumers(task)
            .await?;
        self.tasks.task_repository.upsert_task(task).await?;
        registry.register_task(task.clone()).await
    }

    async fn persist_change(
        &self,
        registry: &mut TaskRegistry,
        previous: &Task,
        next: &Task,
    ) -> Result<(), SmsError> {
        let result = async {
            self.tasks
                .object_consumer_repository
                .sync_task_consumers(next)
                .await?;
            self.tasks.task_repository.upsert_task(next).await?;
            registry.register_task(next.clone()).await
        }
        .await;
        if let Err(error) = result {
            self.restore(registry, previous).await.map_err(|rollback| {
                SmsError::Database(format!(
                    "Task update failed: {error}; compensation failed: {rollback}"
                ))
            })?;
            return Err(error);
        }
        Ok(())
    }
}

fn validate_task_id(task_id: &str) -> Result<(), SmsError> {
    if task_id.is_empty() {
        return Err(SmsError::InvalidRequest("task_id is required".into()));
    }
    Ok(())
}

fn worker_error(error: tokio::task::JoinError) -> SmsError {
    SmsError::Database(format!("Task lifecycle worker failed: {error}"))
}

#[cfg(test)]
mod tests;
