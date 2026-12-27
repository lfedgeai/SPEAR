//! Handle reads and writes share identity, quota and cancellation / 句柄读写共用身份、配额和取消。
use super::{
    model::*,
    service::{info, FsAccessContext, FileInfo, ProjectFileSystem},
    handles::*,
};
use bytes::Bytes;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use tonic::Status;

#[derive(Debug, Serialize)]
pub(crate) struct OpenFile {
    pub handle_id: String,
    pub offset: u64,
    pub entry: FileInfo,
}

impl ProjectFileSystem {
    pub(crate) async fn open(
        &self,
        access: &FsAccessContext,
        path: &str,
        mode: &str,
        expected_revision: Option<u64>,
    ) -> Result<OpenFile, Status> {
        if !matches!(mode, "read" | "create" | "replace" | "append") {
            return Err(Status::invalid_argument("Unknown filesystem open mode"));
        }
        let _membership = self.projects.membership.read().await;
        let lock = self.lock(&access.project);
        let _guard = lock.lock().await;
        self.authorize(access, mode != "read").await?;
        let id = uuid::Uuid::new_v4().to_string();
        let node = if mode == "create" {
            if path.ends_with('/') {
                return Err(fs_error("EISDIR"));
            }
            if components(path)?.len() > self.config.max_depth {
                return Err(fs_error("ENAMETOOLONG"));
            }
            let (parent, name) = self.repo.destination(&access.project, path).await?;
            if self
                .repo
                .child(&access.project, &parent, &name)
                .await?
                .is_some()
            {
                return Err(Status::already_exists("File exists"));
            }
            if self.repo.count(&access.project).await? >= self.config.max_nodes {
                return Err(Status::resource_exhausted("Filesystem node limit exceeded"));
            }
            Node::new(
                parent,
                name,
                Entry::File {
                    content_key: id.clone(),
                    size: 0,
                    content_type: "application/octet-stream".into(),
                    content_revision: 1,
                },
            )
        } else {
            let node = self
                .repo
                .resolve(&access.project, path)
                .await?
                .ok_or_else(|| fs_error("EISDIR"))?;
            if node.is_directory() {
                return Err(fs_error("EISDIR"));
            }
            if expected_revision.is_some_and(|revision| revision != node.revision) {
                return Err(Status::aborted("File version conflict"));
            }
            node
        };
        let Entry::File {
            content_key, size, ..
        } = &node.entry
        else {
            unreachable!()
        };
        let original_content = if mode == "create" {
            String::new()
        } else {
            content_key.clone()
        };
        let offset = if mode == "append" { *size } else { 0 };
        let body = if mode == "read" {
            HandleBody::Read
        } else {
            let mut buffer = Buffer::new(self.handles.budget.clone());
            if mode == "append" {
                let length = usize::try_from(*size).map_err(|_| fs_error("EFBIG"))?;
                buffer.reserve(length, self.config.max_write_buffer_bytes)?;
                buffer
                    .bytes
                    .try_reserve_exact(length)
                    .map_err(|_| Status::resource_exhausted("Cannot allocate append buffer"))?;
                // Bound temporary reads instead of duplicating the whole file / 限制临时读取，避免整文件复制。
                while buffer.bytes.len() < length {
                    let offset = buffer.bytes.len();
                    let count = (length - offset).min(65536);
                    let data = self
                        .content
                        .read(&access.project, content_key, offset as u64, count as u64)
                        .await?;
                    if data.len() != count {
                        return Err(Status::data_loss("File content size mismatch"));
                    }
                    buffer.bytes.extend_from_slice(&data);
                }
            }
            HandleBody::Write {
                buffer,
                uploaded: false,
                base_revision: if mode == "create" {
                    None
                } else {
                    Some(node.revision)
                },
            }
        };
        let entry = info(path, Some(&node));
        self.handles.insert(Handle {
            id: id.clone(),
            access: access.clone(),
            original_content,
            writable: mode != "read",
            cancel: CancellationToken::new(),
            active: AtomicBool::new(true),
            state: tokio::sync::Mutex::new(HandleState {
                node,
                opened_info: entry.clone(),
                body,
                expires: Instant::now() + Duration::from_secs(self.config.handle_idle_secs),
            }),
        })?;
        Ok(OpenFile {
            handle_id: id,
            offset,
            entry,
        })
    }

    pub(crate) async fn read(
        &self,
        access: &FsAccessContext,
        handle_id: &str,
        offset: u64,
        length: u32,
    ) -> Result<Bytes, Status> {
        if length > 65536 {
            return Err(Status::invalid_argument("Read limit is 65536 bytes"));
        }
        let handle = self.handles.get(access, handle_id)?;
        let mut state = handle.state.lock().await;
        self.touch(&handle, &mut state)?;
        if !matches!(state.body, HandleBody::Read) {
            return Err(fs_error("EBADF"));
        }
        let _membership = self.projects.membership.read().await;
        let lock = self.lock(&access.project);
        let _guard = lock.lock().await;
        self.authorize(access, false).await?;
        if !self
            .repo
            .node(&access.project, &state.node.id)
            .await?
            .is_some()
        {
            return Err(Status::permission_denied("File has been deleted"));
        }
        let Entry::File {
            content_key, size, ..
        } = &state.node.entry
        else {
            return Err(fs_error("EISDIR"));
        };
        let count = size.saturating_sub(offset).min(length as u64);
        // The snapshot is pinned by this active handle until the read finishes / 活动句柄固定版本，直到读取完成。
        tokio::select! {
            _ = handle.cancel.cancelled() => Err(Status::cancelled("File handle cancelled")),
            data = self.content.read(&access.project, content_key, offset, count) => data,
        }
    }

    pub(crate) async fn write(
        &self,
        access: &FsAccessContext,
        handle_id: &str,
        offset: u64,
        data: &[u8],
    ) -> Result<u64, Status> {
        if data.len() > 65536 {
            return Err(Status::invalid_argument("Write limit is 65536 bytes"));
        }
        let handle = self.handles.get(access, handle_id)?;
        let mut state = handle.state.lock().await;
        self.touch(&handle, &mut state)?;
        let _membership = self.projects.membership.read().await;
        let lock = self.lock(&access.project);
        let _guard = lock.lock().await;
        self.authorize(access, true).await?;
        let HandleBody::Write { buffer, .. } = &mut state.body else {
            return Err(fs_error("EBADF"));
        };
        let offset = usize::try_from(offset).map_err(|_| fs_error("EFBIG"))?;
        Ok(buffer.write(offset, data, self.config.max_write_buffer_bytes)? as u64)
    }

    pub(super) fn touch(&self, handle: &Handle, state: &mut HandleState) -> Result<(), Status> {
        if handle.cancel.is_cancelled() || state.expires <= Instant::now() {
            return Err(Status::cancelled("File handle expired or cancelled"));
        }
        state.expires = Instant::now() + Duration::from_secs(self.config.handle_idle_secs);
        Ok(())
    }

    /// Abort has no publication side effect and remains usable after permission revocation / 撤权后仍可取消，且绝不发布内容。
    pub(crate) async fn abort(&self, access: &FsAccessContext, id: &str) -> Result<(), Status> {
        let handle = self.handles.get(access, id)?;
        {
            let lock = self.lock(&access.project);
            let _guard = lock.lock().await;
            handle.cancel.cancel();
        }
        let mut state = handle.state.lock().await;
        if !matches!(state.body, HandleBody::Closed(_)) {
            state.body = HandleBody::Aborted;
        }
        handle.active.store(false, Ordering::Release);
        self.handles.remove(id);
        Ok(())
    }
}
