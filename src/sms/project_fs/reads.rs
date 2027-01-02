//! Read snapshots, active protection and retained close results have separate lifetimes.
//! 读快照、活动保护与关闭结果保留拥有各自的生命周期。
use super::{
    handles::*,
    lock_plan::Operation,
    model::*,
    service::ProjectFileSystem,
    types::{info, FileInfo, FsAccessContext, OpenFile},
};
use bytes::Bytes;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use tonic::Status;

impl ProjectFileSystem {
    pub(crate) async fn open(
        &self,
        access: &FsAccessContext,
        path: &str,
        mode: &str,
        expected_revision: Option<u64>,
    ) -> Result<OpenFile, Status> {
        if mode != "read" {
            return Err(Status::invalid_argument(
                "Open only supports read snapshots",
            ));
        }
        let _membership = self.projects.membership.read().await;
        let _task_access = self.task_access(access).await;
        self.authorize(access, false).await?;
        let _guards = self
            .coordinate(&access.project, Operation::Read(path))
            .await?;
        self.authorize(access, false).await?;
        let id = uuid::Uuid::new_v4().to_string();
        let node = self
            .repo
            .resolve(&access.project, path)
            .await?
            .ok_or_else(|| fs_error("EISDIR"))?;
        let Entry::File { content_key, .. } = &node.entry else {
            return Err(fs_error("EISDIR"));
        };
        if expected_revision.is_some_and(|revision| revision != node.revision) {
            return Err(Status::aborted("File version conflict"));
        }
        let entry = info(path, Some(&node));
        self.handles.insert(Handle {
            id: id.clone(),
            access: access.clone(),
            original_content: content_key.clone(),
            cancel: CancellationToken::new(),
            active: AtomicBool::new(true),
            state: tokio::sync::Mutex::new(HandleState {
                node,
                opened_info: entry.clone(),
                body: HandleBody::Read,
                expires: Instant::now() + Duration::from_secs(self.config.handle_idle_secs),
            }),
        })?;
        Ok(OpenFile {
            handle_id: id,
            offset: 0,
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
        let _task_access = self.task_access(access).await;
        let _guards = self
            .coordinate(&access.project, Operation::Node(&state.node.id))
            .await?;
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
        handle.cancel.cancel();
        let mut state = handle.state.lock().await;
        if !matches!(state.body, HandleBody::Closed(_)) {
            state.body = HandleBody::Aborted;
        }
        handle.active.store(false, Ordering::Release);
        self.handles.remove(id);
        Ok(())
    }

    /// Close releases the active pin but retains the original snapshot result.
    /// 关闭释放活动保护，但保留打开时的快照结果。
    pub(crate) async fn close_read(
        &self,
        access: &FsAccessContext,
        id: &str,
    ) -> Result<FileInfo, Status> {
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
            state.body = HandleBody::Closed(result.clone());
            state.expires = Instant::now() + Duration::from_secs(self.config.result_retention_secs);
            handle.active.store(false, Ordering::Release);
            return Ok(result);
        }
        Err(fs_error("EBADF"))
    }

    /// Expiry cannot reclaim a snapshot while an operation owns its state.
    /// 操作持有状态期间，过期扫描不能回收读快照。
    pub(crate) async fn expire_handles(&self) {
        for handle in self.handles.all() {
            // Never reverse the state -> domain guard order of in-flight reads.
            // 不得反转在途读取的 状态 -> 领域守卫 锁顺序。
            let Ok(mut state) = handle.state.try_lock() else {
                continue;
            };
            if state.expires <= Instant::now() || handle.cancel.is_cancelled() {
                handle.cancel.cancel();
                state.body = HandleBody::Aborted;
                handle.active.store(false, Ordering::Release);
                self.handles.remove(&handle.id);
            }
        }
    }
}
