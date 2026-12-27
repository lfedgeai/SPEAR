//! Shared domain entry point for admin and trusted Task adapters / 管理端与可信 Task 适配器共用领域入口。
use super::{
    config::ProjectFsConfig, content::ContentStore, model::*, repository::*,
    handles::HandleRegistry,
};
use crate::sms::{projects::ProjectRepository, task_repository::TaskRepository};
use crate::storage::kv::KvStore;
use dashmap::DashMap;
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::Mutex;
use tonic::Status;

/// Resolved caller identity for project access and handle ownership, not a lasting grant.
/// 用于 Project 访问及句柄归属匹配的调用方身份，不是长期授权。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FsAccessContext {
    pub project: String,
    pub owner: String,
    pub task: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct FileInfo {
    pub id: String,
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub revision: u64,
    pub content_revision: u64,
    pub content_type: String,
}

#[derive(Serialize)]
pub(crate) struct DirectoryPage {
    pub entries: Vec<FileInfo>,
    pub next_name: String,
}

pub(crate) struct ProjectFileSystem {
    pub(super) config: ProjectFsConfig,
    pub(super) repo: ProjectFsRepository,
    pub(super) content: ContentStore,
    pub(super) projects: Arc<ProjectRepository>,
    tasks: Arc<TaskRepository>,
    locks: DashMap<String, Arc<Mutex<()>>>,
    pub(super) handles: HandleRegistry,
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
        let service = Arc::new(Self {
            repo: ProjectFsRepository::new(kv, config.clone()),
            content,
            projects,
            tasks,
            locks: DashMap::new(),
            handles: HandleRegistry::new(config.clone()),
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

    pub(super) async fn authorize(&self, access: &FsAccessContext, write: bool) -> Result<(), Status> {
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

    pub(super) fn lock(&self, project: &str) -> Arc<Mutex<()>> {
        self.locks
            .entry(project.into())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// Remove only locks with no caller or waiter holding an Arc / 仅移除没有调用者或等待者持有 Arc 的锁。
    pub(super) fn prune_locks(&self) {
        self.locks.retain(|_, lock| Arc::strong_count(lock) > 1);
    }

    pub(crate) async fn settings(
        &self,
        access: &FsAccessContext,
        writable: Option<bool>,
    ) -> Result<bool, Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        self.authorize(access, false).await?;
        let lock = self.lock(&access.project);
        let guard = lock.lock_owned().await;
        if let Some(value) = writable {
            if access.task.is_some() {
                return Err(Status::permission_denied(
                    "Only administrators can change filesystem access",
                ));
            }
            if !value {
                // Cancel before publishing; cancellation of the request cannot resurrect writers.
                // 发布前取消写句柄；请求取消不能使写句柄复活。
                for handle in self.handles.all() {
                    if handle.access.project == access.project
                        && handle.access.task.is_some()
                        && handle.writable
                    {
                        handle.cancel.cancel();
                    }
                }
            }
            self.repo
                .set_writable(&access.project, value, (membership, guard))
                .await?;
            return Ok(value);
        }
        self.repo.writable(&access.project).await
    }

    pub(crate) async fn stat(&self, access: &FsAccessContext, path: &str) -> Result<FileInfo, Status> {
        let _membership = self.projects.membership.read().await;
        self.authorize(access, false).await?;
        let lock = self.lock(&access.project);
        let _guard = lock.lock().await;
        let node = self.repo.resolve(&access.project, path).await?;
        Ok(info(path.trim_end_matches('/'), node.as_ref()))
    }

    pub(crate) async fn list(
        &self,
        access: &FsAccessContext,
        path: &str,
        after: &str,
        limit: usize,
    ) -> Result<DirectoryPage, Status> {
        if limit > 128 {
            return Err(Status::invalid_argument("Directory page limit exceeds 128"));
        }
        if !after.is_empty() {
            validate_name(after)?;
        }
        let _membership = self.projects.membership.read().await;
        self.authorize(access, false).await?;
        let lock = self.lock(&access.project);
        let _guard = lock.lock().await;
        let parent = self.repo.resolve(&access.project, path).await?;
        if parent.as_ref().is_some_and(|n| !n.is_directory()) {
            return Err(fs_error("ENOTDIR"));
        }
        let id = parent.as_ref().map(|n| n.id.as_str()).unwrap_or("");
        let limit = if limit == 0 { 64 } else { limit };
        let children = self
            .repo
            .children(&access.project, id, after, limit + 1)
            .await?;
        let next_name = if children.len() > limit {
            children[limit - 1].name.clone()
        } else {
            String::new()
        };
        Ok(DirectoryPage {
            entries: children
                .into_iter()
                .take(limit)
                .map(|n| {
                    info(
                        &format!("{}/{}", path.trim_end_matches('/'), n.name),
                        Some(&n),
                    )
                })
                .collect(),
            next_name,
        })
    }

    /// The membership write lock is held by Project deletion / Project 删除方已持有归属写锁。
    pub(crate) async fn ensure_empty(&self, project: &str) -> Result<(), Status> {
        if self.repo.count(project).await? != 0 || self.handles.has_project(project) {
            return Err(Status::failed_precondition(
                "Project filesystem is not empty or has active handles",
            ));
        }
        Ok(())
    }
}

pub(super) fn info(path: &str, node: Option<&Node>) -> FileInfo {
    match node {
        None => FileInfo {
            id: String::new(),
            path: "/".into(),
            kind: "directory",
            size: 0,
            revision: 0,
            content_revision: 0,
            content_type: String::new(),
        },
        Some(node) => {
            let (kind, size, content_type, content_revision) = match &node.entry {
                Entry::Directory => ("directory", 0, String::new(), 0),
                Entry::File {
                    size,
                    content_type,
                    content_revision,
                    ..
                } => ("file", *size, content_type.clone(), *content_revision),
            };
            FileInfo {
                id: node.id.clone(),
                path: path.into(),
                kind,
                size,
                revision: node.revision,
                content_revision,
                content_type,
            }
        }
    }
}
