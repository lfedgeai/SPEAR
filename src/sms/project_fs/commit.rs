//! Explicit close publishes one complete version; cleanup never enters here / 显式 close 发布完整版本，清理绝不走此路径。
use super::{
    model::*,
    service::{info, FsAccessContext, FileInfo, ProjectFileSystem},
    handles::*,
};
use std::sync::atomic::Ordering;
use tokio::time::{timeout, Duration, Instant};
use tonic::Status;

impl ProjectFileSystem {
    pub(crate) async fn close(&self, access: &FsAccessContext, id: &str) -> Result<FileInfo, Status> {
        let handle = self.handles.get(access, id)?;
        let mut state = handle.state.lock().await;
        if state.expires <= Instant::now() {
            return Err(Status::cancelled("File handle expired"));
        }
        if let HandleBody::Closed(result) = &state.body {
            return Ok(result.clone());
        }
        self.touch(&handle, &mut state)?;
        if matches!(state.body, HandleBody::Read) {
            let result = state.opened_info.clone();
            self.finish(&handle, &mut state, result.clone());
            return Ok(result);
        }
        self.authorize(access, true).await?;
        let HandleBody::Write {
            buffer,
            uploaded,
            base_revision,
        } = &mut state.body
        else {
            return Err(fs_error("EBADF"));
        };
        let base_revision = *base_revision;
        let bytes = buffer.freeze();
        let size = bytes.len() as u64;
        if !*uploaded {
            tokio::select! {
                _ = handle.cancel.cancelled() => return Err(Status::cancelled("File handle cancelled")),
                result = timeout(Duration::from_secs(self.config.close_timeout_secs),
                    self.content.put(&access.project, id, bytes)) => {
                    result.map_err(|_| Status::deadline_exceeded("Close upload timed out; retry this handle"))??;
                    *uploaded = true;
                }
            }
        }
        let membership = self.projects.membership.clone().read_owned().await;
        let lock = self.lock(&access.project);
        let guard = lock.lock_owned().await;
        self.authorize(access, true).await?;
        if handle.cancel.is_cancelled() {
            return Err(Status::cancelled("File handle cancelled"));
        }
        let current = self.repo.node(&access.project, &state.node.id).await?;
        // Re-read after uncertain KV outcomes instead of replaying append / KV 结果未知时重新读取，不重放 append。
        if let Some(current) = &current {
            if current.last_commit_id == id {
                self.repo.sync().await?;
                let path = self.repo.path(&access.project, current).await?;
                let result = info(&path, Some(current));
                self.finish(&handle, &mut state, result.clone());
                return Ok(result);
            }
        }
        let mut node = state.node.clone();
        match base_revision {
            Some(expected) => {
                let current = current.ok_or_else(|| Status::aborted("File was deleted"))?;
                if current.revision != expected {
                    return Err(Status::aborted("File version conflict"));
                }
                node = current;
                node.bump()?;
            }
            None => {
                if self
                    .repo
                    .child(&access.project, &node.parent_id, &node.name)
                    .await?
                    .is_some()
                {
                    return Err(Status::already_exists("File name was created concurrently"));
                }
                if self.repo.count(&access.project).await? >= self.config.max_nodes {
                    return Err(Status::resource_exhausted("Filesystem node limit exceeded"));
                }
            }
        }
        let Entry::File {
            content_revision,
            content_type,
            ..
        } = &node.entry
        else {
            return Err(fs_error("EISDIR"));
        };
        let revision = if base_revision.is_some() {
            content_revision
                .checked_add(1)
                .ok_or_else(|| Status::out_of_range("Content version exhausted"))?
        } else {
            1
        };
        node.entry = Entry::File {
            content_key: id.into(),
            size,
            content_type: content_type.clone(),
            content_revision: revision,
        };
        node.last_commit_id = id.into();
        let path = self
            .repo
            .path(&access.project, &node)
            .await
            .map_err(|_| Status::aborted("Parent directory was removed or depth exceeded"))?;
        self.repo
            .save(&access.project, &node, (membership, guard))
            .await?;
        let result = info(&path, Some(&node));
        self.finish(&handle, &mut state, result.clone());
        Ok(result)
    }

    fn finish(&self, handle: &Handle, state: &mut HandleState, result: FileInfo) {
        state.body = HandleBody::Closed(result);
        state.expires = Instant::now() + Duration::from_secs(self.config.result_retention_secs);
        handle.active.store(false, Ordering::Release);
    }
}
