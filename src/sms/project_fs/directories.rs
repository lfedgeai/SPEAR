//! Namespace queries and mutations share complete domain-lock planning.
//! 命名空间查询与变更共用完整领域锁规划。
use super::{
    lock_plan::Operation,
    model::*,
    repository::PublicationGuards,
    service::ProjectFileSystem,
    types::{info, DirectoryPage, FileInfo, FsAccessContext},
};
use tonic::Status;

impl ProjectFileSystem {
    pub(crate) async fn stat(
        &self,
        access: &FsAccessContext,
        path: &str,
    ) -> Result<FileInfo, Status> {
        let _membership = self.projects.membership.read().await;
        let _task_access = self.task_access(access).await;
        self.authorize(access, false).await?;
        let _guards = self
            .coordinate(&access.project, Operation::Read(path))
            .await?;
        self.authorize(access, false).await?;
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
        let _task_access = self.task_access(access).await;
        self.authorize(access, false).await?;
        // A bounded page freezes only its directory subtree, not the Project.
        // 有界分页仅短暂固定当前目录子树，不锁整个 Project。
        let _guards = self
            .coordinate(&access.project, Operation::List(path))
            .await?;
        self.authorize(access, false).await?;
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

    pub(crate) async fn mkdir(
        &self,
        access: &FsAccessContext,
        path: &str,
    ) -> Result<FileInfo, Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        self.authorize(access, true).await?;
        let guard = self
            .coordinate(&access.project, Operation::Create(path))
            .await?;
        self.authorize(access, true).await?;
        let (parent, name) = self.repo.destination(&access.project, path).await?;
        if self
            .repo
            .child(&access.project, &parent, &name)
            .await?
            .is_some()
        {
            return Err(Status::already_exists("Filesystem entry exists"));
        }
        if self.repo.count(&access.project).await? >= self.config.max_nodes {
            return Err(Status::resource_exhausted("Filesystem node limit exceeded"));
        }
        let node = Node::new(parent, name, Entry::Directory);
        let path = self
            .repo
            .path(&access.project, &node)
            .await
            .map_err(|_| fs_error("ENAMETOOLONG"))?;
        self.repo
            .create_node(
                &access.project,
                &node,
                PublicationGuards {
                    _membership: membership,
                    _domains: guard,
                    _task_access: task_access,
                },
            )
            .await?;
        Ok(info(&path, Some(&node)))
    }

    pub(crate) async fn move_entry(
        &self,
        access: &FsAccessContext,
        path: &str,
        destination: &str,
    ) -> Result<FileInfo, Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        self.authorize(access, true).await?;
        let guard = self
            .coordinate(&access.project, Operation::Move(path, destination))
            .await?;
        self.authorize(access, true).await?;
        let mut node = self
            .repo
            .resolve(&access.project, path)
            .await?
            .ok_or_else(|| fs_error("EBUSY"))?;
        if !node.is_directory() && destination.ends_with('/') {
            return Err(fs_error("ENOTDIR"));
        }
        let (parent, name) = self.repo.destination(&access.project, destination).await?;
        if node.parent_id == parent && node.name == name {
            return Ok(info(path.trim_end_matches('/'), Some(&node)));
        }
        if self
            .repo
            .child(&access.project, &parent, &name)
            .await?
            .is_some()
        {
            return Err(Status::already_exists("Destination exists"));
        }
        node.parent_id = parent;
        node.name = name;
        node.bump()?;
        self.repo
            .validate_move(&access.project, &node)
            .await
            .map_err(|_| {
                Status::invalid_argument("Move would create a cycle or exceed directory depth")
            })?;
        let path = self.repo.path(&access.project, &node).await?;
        self.repo
            .move_node(
                &access.project,
                &node,
                PublicationGuards {
                    _membership: membership,
                    _domains: guard,
                    _task_access: task_access,
                },
            )
            .await?;
        Ok(info(&path, Some(&node)))
    }

    pub(crate) async fn remove_entry(
        &self,
        access: &FsAccessContext,
        path: &str,
    ) -> Result<(), Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        self.authorize(access, true).await?;
        let guard = self
            .coordinate(&access.project, Operation::Remove(path))
            .await?;
        self.authorize(access, true).await?;
        let node = self
            .repo
            .resolve(&access.project, path)
            .await?
            .ok_or_else(|| fs_error("EBUSY"))?;
        if !self
            .repo
            .children(&access.project, &node.id, "", 1)
            .await?
            .is_empty()
        {
            return Err(fs_error("ENOTEMPTY"));
        }
        // Byte reclamation follows metadata removal and protects pinned readers / 字节回收晚于元数据移除，并保护固定版本的读者。
        self.repo
            .remove(
                &access.project,
                &node,
                PublicationGuards {
                    _membership: membership,
                    _domains: guard,
                    _task_access: task_access,
                },
            )
            .await
    }
}
