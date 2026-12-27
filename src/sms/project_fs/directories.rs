//! Directory mutations atomically publish a node and its indexes.
//! 目录变更原子发布节点及其索引。
use super::{
    model::*,
    service::{info, FsAccessContext, FileInfo, ProjectFileSystem},
};
use tonic::Status;

impl ProjectFileSystem {
    pub(crate) async fn mkdir(&self, access: &FsAccessContext, path: &str) -> Result<FileInfo, Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        let lock = self.lock(&access.project);
        let guard = lock.lock_owned().await;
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
            .save(&access.project, &node, (membership, guard))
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
        let lock = self.lock(&access.project);
        let guard = lock.lock_owned().await;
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
            .save(&access.project, &node, (membership, guard))
            .await?;
        Ok(info(&path, Some(&node)))
    }

    pub(crate) async fn remove_entry(&self, access: &FsAccessContext, path: &str) -> Result<(), Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        let lock = self.lock(&access.project);
        let guard = lock.lock_owned().await;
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
            .remove(&access.project, &node, (membership, guard))
            .await
    }
}
