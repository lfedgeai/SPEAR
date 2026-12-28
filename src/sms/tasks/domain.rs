//! Task domain context / Task 领域上下文
//!
//! This module groups the task-related registry, persisted records, and derived
//! operational-state collaborators so `SmsServiceImpl` does not expose
//! loosely-related task fields at its top level.
//! 这个模块把 task 相关的内存登记表、持久化记录以及派生运行态协作者收拢在一起，
//! 避免 `SmsServiceImpl` 在顶层直接暴露松散耦合的 task 字段。

use std::sync::Arc;

use tokio::sync::RwLock;

use super::{placement::TaskPlacement, RegisterTask, TaskLifecycle, TaskQueries};
use crate::sms::admin_credentials::AdminCredentialsState;
use crate::sms::blob_store::SharedBlobStore;
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::mailbox::service::MailboxServiceImpl;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::sms::projects::ProjectRepository;
use crate::sms::services::error::SmsError;
use crate::sms::task_operational_state::TaskOperationalStateService;
use crate::sms::task_operational_state::{
    KvTaskOperationalStateRepository, TaskOperationalStateValidator,
};
use crate::sms::task_repository::TaskRepository;
use crate::sms::tasks::TaskRegistry as TaskRegistryImpl;

/// Task domain collaborators grouped by concern / 按关注点聚合的 task 领域协作者
#[derive(Debug, Clone)]
pub(crate) struct TaskDomainContext {
    pub(crate) mutation_tracker: super::TaskMutationTracker,
    /// In-memory task registry used by hot paths and background loops /
    /// 热路径与后台循环使用的内存 task 登记表
    pub(super) registry: Arc<RwLock<TaskRegistryImpl>>,
    /// Repository for current Task records, endpoint indexes, and deletion cleanup markers.
    /// 保存 Task 当前记录、endpoint 索引与删除清理标记的仓储。
    pub(super) task_repository: Arc<TaskRepository>,
    /// Durable repository for derived operational state /
    /// 派生运行态的持久化仓储
    pub(super) operational_state_repository: Arc<KvTaskOperationalStateRepository>,
    /// Durable repository for object consumer relationships /
    /// 对象消费者关系的持久化仓储
    pub(super) object_consumer_repository: Arc<ObjectConsumerRepository>,
    /// Validator that derives operational state from task dependencies /
    /// 根据 task 依赖推导运行态的校验器
    pub(super) operational_state_validator: TaskOperationalStateValidator,
}

impl TaskDomainContext {
    // Keep task admission and observation commit on the same side of deletion.
    // 任务准入检查与观测提交共用注册表读锁，不能跨过删除边界。
    pub(crate) async fn observe_member(
        &self,
        index: &InstanceExecutionIndex,
        sequence: u64,
        snapshot: crate::proto::sms::Instance,
    ) -> Result<(bool, i64), SmsError> {
        let _guard = self.registry.read().await;
        let Some(task) = self.task_repository.get_task(&snapshot.task_id).await? else {
            return Ok((false, 0));
        };
        index
            .observe(
                sequence,
                chrono::Utc::now().timestamp_millis(),
                task.status != crate::proto::sms::TaskStatus::Deleting as i32,
                snapshot,
            )
            .await
    }
    /// Expose use cases, not the shared locks or repositories.
    /// 对外暴露用例，不暴露共享锁或仓储。
    pub(crate) fn queries(&self) -> TaskQueries {
        TaskQueries::new(
            self.task_repository.clone(),
            self.operational_state_repository.clone(),
            self.operational_state(),
        )
    }

    pub(crate) fn operational_state(&self) -> TaskOperationalStateService {
        TaskOperationalStateService::new(
            self.operational_state_validator.clone(),
            self.operational_state_repository.clone(),
        )
    }

    pub(crate) fn registration(
        &self,
        projects: Arc<ProjectRepository>,
        placement: TaskPlacement,
    ) -> RegisterTask {
        RegisterTask::new(
            projects,
            self.registry.clone(),
            self.task_repository.clone(),
            self.object_consumer_repository.clone(),
            placement,
            self.mutation_tracker.clone(),
        )
    }

    pub(crate) fn lifecycle(
        &self,
        projects: Arc<ProjectRepository>,
        index: Arc<InstanceExecutionIndex>,
        placement: TaskPlacement,
        mailbox: Arc<MailboxServiceImpl>,
    ) -> TaskLifecycle {
        TaskLifecycle::new(self.clone(), projects, index, placement, mailbox)
    }

    /// Object protection is a separate shared capability, not a Task mutation API.
    /// 对象引用保护是独立共享能力，不是 Task 修改接口。
    pub(crate) fn object_consumers(&self) -> Arc<ObjectConsumerRepository> {
        self.object_consumer_repository.clone()
    }

    /// Validate every project before rebuilding protection or publishing the registry.
    /// 先验证所有项目归属，再重建引用保护与内存登记表。
    pub(crate) async fn restore(&self, projects: &ProjectRepository) -> anyhow::Result<usize> {
        use anyhow::Context;
        let tasks = self
            .task_repository
            .list_tasks()
            .await
            .context("load persisted tasks")?;
        for task in &tasks {
            projects.get(&task.project_id).await.with_context(|| {
                format!(
                    "restore project {} for task {}",
                    task.project_id, task.task_id
                )
            })?;
        }
        let operational_state = self.operational_state();
        for task in &tasks {
            self.object_consumer_repository
                .sync_task_consumers(task)
                .await
                .with_context(|| format!("restore object protection for task {}", task.task_id))?;
            operational_state.refresh(task).await;
        }
        self.registry
            .write()
            .await
            .restore_persisted_tasks(tasks)
            .await
            .context("restore task registry")
    }

    pub(crate) async fn reconcile_running(
        &self,
        index: &InstanceExecutionIndex,
        now_ms: i64,
    ) -> Result<crate::sms::running_execution_reconciler::RunningExecutionReconcileResult, SmsError>
    {
        crate::sms::running_execution_reconciler::reconcile_stale_running_executions(
            index,
            &self.registry,
            &self.task_repository,
            now_ms,
        )
        .await
    }

    pub(crate) async fn cleanup_orphans(
        &self,
        index: Arc<InstanceExecutionIndex>,
    ) -> Result<usize, SmsError> {
        crate::sms::orphan_instance_cleanup::cleanup_orphan_instances(
            self.task_repository.clone(),
            index,
        )
        .await
    }

    /// Build a task domain context from already-initialized collaborators /
    /// 基于已初始化的协作者构建 task 领域上下文
    pub(crate) fn new(
        registry: Arc<RwLock<TaskRegistryImpl>>,
        task_repository: Arc<TaskRepository>,
        operational_state_repository: Arc<KvTaskOperationalStateRepository>,
        object_consumer_repository: Arc<ObjectConsumerRepository>,
        blob_store: SharedBlobStore,
        admin_credentials: Arc<AdminCredentialsState>,
    ) -> Self {
        Self {
            mutation_tracker: Default::default(),
            registry,
            task_repository,
            operational_state_repository,
            object_consumer_repository,
            operational_state_validator: TaskOperationalStateValidator::new(
                blob_store,
                admin_credentials,
            ),
        }
    }
}
