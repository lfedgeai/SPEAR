//! Registration owns mandatory writes, compensation, and post-commit placement.
//! 注册用例负责必要写入、对应补偿和提交后分配。

use std::sync::Arc;
use tokio::sync::RwLock;

use super::TaskRegistry;
use super::{placement::TaskPlacement, NewTask};
use crate::proto::sms::Task;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::sms::projects::ProjectRepository;
use crate::sms::services::error::SmsError;
use crate::sms::task_repository::TaskRepository;

/// Business failures are mapped to responses only by the transport adapter.
/// 业务失败仅由协议适配器映射为响应。
#[derive(Debug, thiserror::Error)]
pub(crate) enum RegistrationError {
    #[error("{0}")]
    Project(#[source] SmsError),
    #[error("Failed to register task: {0}")]
    Rejected(#[source] SmsError),
    #[error("Failed to persist object consumer records: {0}")]
    Consumers(#[source] SmsError),
    #[error("Failed to persist task snapshot: {0}")]
    Snapshot(#[source] SmsError),
    #[error("{cause}; registry rollback failed: {rollback}")]
    Compensation {
        cause: Box<RegistrationError>,
        rollback: SmsError,
    },
    #[error("Task registration worker failed: {0}")]
    Worker(#[source] tokio::task::JoinError),
}

/// Explicit write and placement collaborators share existing stores and locks.
/// 显式的写入与分配协作者复用现有仓储和锁，不创建第二份状态。
#[derive(Clone)]
pub(crate) struct RegisterTask {
    writes: RegistrationWrites,
    placement: TaskPlacement,
}

impl RegisterTask {
    pub(crate) fn new(
        projects: Arc<ProjectRepository>,
        registry: Arc<RwLock<TaskRegistry>>,
        task_repository: Arc<TaskRepository>,
        consumers: Arc<ObjectConsumerRepository>,
        placement: TaskPlacement,
        mutation_tracker: super::TaskMutationTracker,
    ) -> Self {
        Self {
            writes: RegistrationWrites::new(
                projects,
                registry,
                task_repository,
                consumers,
                mutation_tracker,
            ),
            placement,
        }
    }

    pub(crate) async fn execute(&self, input: NewTask) -> Result<Task, RegistrationError> {
        let task = self.writes.execute(input).await?;
        // Derived failures never roll back an acknowledged authoritative commit.
        // 派生刷新失败不能回滚已经完成的权威提交。
        if let Err(error) = self.placement.reconcile(&task).await {
            tracing::warn!(task_id = %task.task_id, error = %error,
                "RegisterTask: reconcile task assignments failed");
        }
        Ok(task)
    }
}

/// Mandatory writes keep their cancellation-safe ownership independently of refreshes.
/// 必要写入独立持有取消安全的所有权，不与派生刷新混在一起。
#[derive(Clone)]
struct RegistrationWrites {
    mutation_tracker: super::TaskMutationTracker,
    projects: Arc<ProjectRepository>,
    registry: Arc<RwLock<TaskRegistry>>,
    task_repository: Arc<TaskRepository>,
    consumers: Arc<ObjectConsumerRepository>,
}

impl RegistrationWrites {
    fn new(
        projects: Arc<ProjectRepository>,
        registry: Arc<RwLock<TaskRegistry>>,
        task_repository: Arc<TaskRepository>,
        consumers: Arc<ObjectConsumerRepository>,
        mutation_tracker: super::TaskMutationTracker,
    ) -> Self {
        Self {
            mutation_tracker,
            projects,
            registry,
            task_repository,
            consumers,
        }
    }

    async fn execute(&self, input: NewTask) -> Result<Task, RegistrationError> {
        let task = input.into_task().map_err(RegistrationError::Rejected)?;
        // Lock order matches Project deletion and existing Task writers.
        // 锁顺序与 Project 删除及已有 Task 写入口一致。
        let membership = self.projects.membership.clone().read_owned().await;
        self.projects
            .get(&task.project_id)
            .await
            .map_err(RegistrationError::Project)?;
        let mut registry = self.registry.clone().write_owned().await;
        let task_repository = self.task_repository.clone();
        let consumers = self.consumers.clone();

        // Keep both guards until real I/O and compensation finish, even if the RPC is dropped.
        // 即使 RPC 被取消，也持有两个锁直到真实 I/O 和补偿结束。
        self.mutation_tracker
            .spawn(async move {
                let _membership = membership;
                if task_repository
                    .cleanup_pending(&task.task_id)
                    .await
                    .map_err(RegistrationError::Snapshot)?
                {
                    return Err(RegistrationError::Rejected(SmsError::Conflict(
                        "task deletion cleanup is pending".into(),
                    )));
                }
                registry
                    .register_task(task.clone())
                    .await
                    .map_err(RegistrationError::Rejected)?;
                let result = async {
                    consumers
                        .sync_task_consumers(&task)
                        .await
                        .map_err(RegistrationError::Consumers)?;
                    task_repository
                        .upsert_task(&task)
                        .await
                        .map_err(RegistrationError::Snapshot)
                }
                .await;
                if let Err(cause) = result {
                    // A failed snapshot write may have reached storage. Retain object protection.
                    // 失败的快照写入可能已到达存储，保留对象引用保护。
                    if let Err(rollback) = registry.remove_task(&task.task_id).await {
                        return Err(RegistrationError::Compensation {
                            cause: Box::new(cause),
                            rollback,
                        });
                    }
                    return Err(cause);
                }
                Ok(task)
            })
            .map_err(RegistrationError::Rejected)?
            .await
            .map_err(RegistrationError::Worker)?
    }
}

#[cfg(test)]
mod tests;
