//! Shared domain entry point for admin and trusted Task adapters / 管理端与可信 Task 适配器共用领域入口。
use super::{
    config::ProjectFsConfig,
    content::ContentStore,
    domain_locks::{DomainLocks, Resource},
    handles::HandleRegistry,
    model::fs_error,
    read_pins::ReadPins,
    repository::*,
    types::FsAccessContext,
};
use crate::sms::{projects::ProjectRepository, task_repository::TaskRepository};
use crate::storage::kv::KvStore;
use std::sync::Arc;
use tonic::Status;

pub(crate) struct ProjectFileSystem {
    pub(super) config: ProjectFsConfig,
    pub(super) repo: ProjectFsRepository,
    pub(super) content: ContentStore,
    pub(super) projects: Arc<ProjectRepository>,
    tasks: Arc<TaskRepository>,
    pub(super) domain_locks: DomainLocks,
    pub(super) handles: HandleRegistry,
    pub(super) read_pins: ReadPins,
    #[cfg(feature = "sms-rustfs")]
    pub(super) uploads: Option<Arc<crate::storage::content::upload::S3UploadStore>>,
}

impl ProjectFileSystem {
    pub(crate) async fn new(
        config: ProjectFsConfig,
        kv: Arc<dyn KvStore>,
        projects: Arc<ProjectRepository>,
        tasks: Arc<TaskRepository>,
    ) -> Result<Arc<Self>, Status> {
        config.validate()?;
        let content = ContentStore::new(&config.storage).await?;
        #[cfg(feature = "sms-rustfs")]
        let uploads = super::upload_backend::configured(&config).await?;
        let service = Arc::new(Self {
            repo: ProjectFsRepository::new(kv, config.clone()),
            content,
            projects,
            tasks,
            domain_locks: DomainLocks::default(),
            handles: HandleRegistry::new(config.clone()),
            read_pins: ReadPins::new(config.max_handles),
            #[cfg(feature = "sms-rustfs")]
            uploads,
            config,
        });
        // Validate the indexed namespace in bounded pages before serving or GC.
        // 服务与 GC 启动前分页校验索引命名空间。
        if service.repo.requires_activation().await? {
            service.content.ensure_empty().await?;
        }
        service.repo.initialize().await?;
        Ok(service)
    }

    /// Task ownership is always resolved from SMS, not supplied by a guest / Task 归属始终从 SMS 解析，不接受 guest 指定。
    pub(crate) async fn resolve_access_context(
        &self,
        project: &str,
        task: &str,
        owner: &str,
    ) -> Result<FsAccessContext, Status> {
        if owner.is_empty() || owner.len() > 256 || (!project.is_empty() == !task.is_empty()) {
            return Err(Status::invalid_argument(
                "Specify exactly one filesystem identity and an owner",
            ));
        }
        let access = if task.is_empty() {
            FsAccessContext {
                project: project.into(),
                owner: owner.into(),
                task: None,
            }
        } else {
            let snapshot = self
                .tasks
                .get_task(task)
                .await
                .map_err(Status::from)?
                .ok_or_else(|| Status::not_found("Task not found"))?;
            FsAccessContext {
                project: snapshot.project_id,
                owner: owner.into(),
                task: Some(task.into()),
            }
        };
        self.authorize(&access, false).await?;
        Ok(access)
    }

    pub(super) async fn authorize(
        &self,
        access: &FsAccessContext,
        write: bool,
    ) -> Result<(), Status> {
        // Enforce migration at the shared authority, including direct RPC callers.
        // 在共享权威入口执行迁移保护，也覆盖直接 RPC 调用方。
        if !self.projects.files(&access.project).await?.files.is_empty() {
            return Err(Status::failed_precondition(
                "Revoke legacy Object grants before using the Project filesystem",
            ));
        }
        if let Some(task) = &access.task {
            let snapshot = self
                .tasks
                .get_task(task)
                .await
                .map_err(Status::from)?
                .ok_or_else(|| Status::permission_denied("Task no longer exists"))?;
            if snapshot.project_id != access.project
                || snapshot.status == crate::proto::sms::TaskStatus::Deleting as i32
            {
                return Err(Status::permission_denied(
                    "Task cannot access this filesystem",
                ));
            }
            if write && !self.repo.writable(&access.project).await? {
                return Err(fs_error("EROFS"));
            }
        }
        Ok(())
    }

    /// Order: membership, Task lease, filesystem guards, then authorization.
    /// 顺序：membership、Task 租约、文件系统守卫，最后检查授权。
    pub(super) async fn task_access(
        &self,
        access: &FsAccessContext,
    ) -> Option<crate::sms::task_repository::TaskAccessLease> {
        match &access.task {
            Some(task) => Some(self.tasks.access_lease(task).await),
            None => None,
        }
    }

    pub(crate) async fn settings(
        &self,
        access: &FsAccessContext,
        writable: Option<bool>,
    ) -> Result<bool, Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        let guard = self
            .resource_guard(&access.project, Resource::Policy, writable.is_some())
            .await;
        self.authorize(access, false).await?;
        if let Some(value) = writable {
            if access.task.is_some() {
                return Err(Status::permission_denied(
                    "Only administrators can change filesystem access",
                ));
            }
            // Durable epochs invalidate Task writers without any SMS byte buffers.
            // 持久 epoch 使 Task 写会话失效，无需 SMS 字节缓冲。
            self.repo
                .set_writable(
                    &access.project,
                    value,
                    PublicationGuards {
                        _membership: membership,
                        _domains: guard,
                        _task_access: task_access,
                    },
                )
                .await?;
            return Ok(value);
        }
        self.repo.writable(&access.project).await
    }

    /// The membership write lock is held by Project deletion / Project 删除方已持有归属写锁。
    pub(crate) async fn ensure_empty(&self, project: &str) -> Result<(), Status> {
        if self.repo.count(project).await? != 0
            || self.handles.has_project(project)
            || self.repo.has_active_writes(project).await?
        {
            return Err(Status::failed_precondition(
                "Project filesystem is not empty or has active handles",
            ));
        }
        Ok(())
    }
}
