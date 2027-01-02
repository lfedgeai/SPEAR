//! Typed transport over the shared SMS coordinator / 共享 SMS 协调器的类型化传输层。
use super::{
    service::ProjectFileSystem,
    types::{FileInfo, FsAccessContext},
};
use crate::proto::sms::{
    fs_identity::Principal, project_file_system_service_server::ProjectFileSystemService, *,
};
use std::sync::Arc;
use tonic::{Request, Response, Status};

#[derive(Clone)]
pub(crate) struct ProjectFsRpc(pub Arc<ProjectFileSystem>);

/// These identities come only from trusted SMS peers / 这些身份仅来自可信 SMS 对端。
pub(super) fn identity(value: Option<FsIdentity>) -> Result<FsIdentity, Status> {
    let value = value.ok_or_else(|| Status::invalid_argument("Missing filesystem identity"))?;
    let principal = match &value.principal {
        Some(Principal::ProjectId(id) | Principal::TaskId(id)) => id,
        None => return Err(Status::invalid_argument("Missing filesystem principal")),
    };
    if principal.is_empty() || value.owner.is_empty() || value.owner.len() > 256 {
        return Err(Status::invalid_argument("Invalid filesystem identity"));
    }
    Ok(value)
}

fn owns(identity: &FsIdentity, access: &FsAccessContext) -> bool {
    identity.owner == access.owner
        && match &identity.principal {
            Some(Principal::ProjectId(id)) => access.task.is_none() && access.project == *id,
            Some(Principal::TaskId(id)) => access.task.as_ref() == Some(id),
            None => false,
        }
}

impl ProjectFsRpc {
    pub(super) async fn resolve_access_context(
        &self,
        value: Option<FsIdentity>,
    ) -> Result<FsAccessContext, Status> {
        let value = identity(value)?;
        match value.principal.unwrap() {
            Principal::ProjectId(id) => self.0.resolve_access_context(&id, "", &value.owner).await,
            Principal::TaskId(id) => self.0.resolve_access_context("", &id, &value.owner).await,
        }
    }

    async fn handle(
        &self,
        value: Option<FsHandleRequest>,
    ) -> Result<(FsAccessContext, String), Status> {
        let value = value.ok_or_else(|| Status::invalid_argument("Missing filesystem handle"))?;
        if value.handle_id.is_empty() {
            return Err(Status::invalid_argument("Missing filesystem handle ID"));
        }
        Ok((
            self.resolve_access_context(value.identity).await?,
            value.handle_id,
        ))
    }

    /// Cleanup uses saved ownership even after Task deletion; it never reauthorizes writes.
    /// 清理在 Task 删除后仍使用已保存的归属，不会重新授权写入。
    async fn cleanup(&self, value: FsIdentity, id: Option<&str>) -> Result<(), Status> {
        let value = identity(Some(value))?;
        if id == Some("") {
            return Err(Status::invalid_argument("Missing filesystem handle ID"));
        }
        for handle in self.0.handles.all() {
            if owns(&value, &handle.access) && id.is_none_or(|id| handle.id == id) {
                // Concurrent cleanup is idempotent / 并发清理保持幂等。
                match self.0.abort(&handle.access, &handle.id).await {
                    Err(e) if e.code() != tonic::Code::NotFound => return Err(e),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

impl From<FileInfo> for FsEntry {
    fn from(value: FileInfo) -> Self {
        Self {
            id: value.id,
            path: value.path,
            kind: if value.kind == "directory" {
                FsEntryKind::Directory as i32
            } else {
                FsEntryKind::File as i32
            },
            size: value.size,
            revision: value.revision,
            content_revision: value.content_revision,
            content_type: value.content_type,
        }
    }
}

#[tonic::async_trait]
impl ProjectFileSystemService for ProjectFsRpc {
    async fn settings(
        &self,
        request: Request<FsSettingsRequest>,
    ) -> Result<Response<FsSettings>, Status> {
        let req = request.into_inner();
        let access = self.resolve_access_context(req.identity).await?;
        Ok(Response::new(FsSettings {
            agent_writable: self.0.settings(&access, req.agent_writable).await?,
            max_write_buffer_bytes: self.0.config.max_write_buffer_bytes as u64,
            max_transfer_bytes: 65536,
            close_timeout_secs: self.0.config.close_timeout_secs,
        }))
    }

    async fn list(
        &self,
        request: Request<FsListRequest>,
    ) -> Result<Response<FsListResponse>, Status> {
        let req = request.into_inner();
        let access = self.resolve_access_context(req.identity).await?;
        let page = self
            .0
            .list(&access, &req.path, &req.after_name, req.limit as usize)
            .await?;
        Ok(Response::new(FsListResponse {
            entries: page.entries.into_iter().map(Into::into).collect(),
            next_name: page.next_name,
        }))
    }

    async fn stat(&self, request: Request<FsPathRequest>) -> Result<Response<FsEntry>, Status> {
        let req = request.into_inner();
        let access = self.resolve_access_context(req.identity).await?;
        Ok(Response::new(self.0.stat(&access, &req.path).await?.into()))
    }

    async fn mkdir(&self, request: Request<FsPathRequest>) -> Result<Response<FsEntry>, Status> {
        let req = request.into_inner();
        let access = self.resolve_access_context(req.identity).await?;
        Ok(Response::new(
            self.0.mkdir(&access, &req.path).await?.into(),
        ))
    }

    async fn r#move(&self, request: Request<FsMoveRequest>) -> Result<Response<FsEntry>, Status> {
        let req = request.into_inner();
        let access = self.resolve_access_context(req.identity).await?;
        Ok(Response::new(
            self.0
                .move_entry(&access, &req.path, &req.destination)
                .await?
                .into(),
        ))
    }

    async fn remove(
        &self,
        request: Request<FsPathRequest>,
    ) -> Result<Response<FsOperationResult>, Status> {
        let req = request.into_inner();
        let access = self.resolve_access_context(req.identity).await?;
        self.0.remove_entry(&access, &req.path).await?;
        Ok(Response::new(FsOperationResult { success: true }))
    }

    async fn open(
        &self,
        request: Request<FsOpenRequest>,
    ) -> Result<Response<FsOpenResponse>, Status> {
        let req = request.into_inner();
        let mode = match FsOpenMode::try_from(req.mode) {
            Ok(FsOpenMode::Read) => "read",
            _ => return Err(Status::invalid_argument("Invalid filesystem open mode")),
        };
        let access = self.resolve_access_context(req.identity).await?;
        let opened = self
            .0
            .open(&access, &req.path, mode, req.expected_revision)
            .await?;
        Ok(Response::new(FsOpenResponse {
            handle_id: opened.handle_id,
            offset: opened.offset,
            entry: Some(opened.entry.into()),
            close_timeout_secs: self.0.config.close_timeout_secs,
        }))
    }

    async fn read(
        &self,
        request: Request<FsReadRequest>,
    ) -> Result<Response<FsReadResponse>, Status> {
        let req = request.into_inner();
        let (access, id) = self.handle(req.handle).await?;
        Ok(Response::new(FsReadResponse {
            data: self
                .0
                .read(&access, &id, req.offset, req.length)
                .await?
                .to_vec(),
        }))
    }

    async fn close_read(
        &self,
        request: Request<FsHandleRequest>,
    ) -> Result<Response<FsEntry>, Status> {
        let (access, id) = self.handle(Some(request.into_inner())).await?;
        Ok(Response::new(self.0.close_read(&access, &id).await?.into()))
    }

    async fn abort(
        &self,
        request: Request<FsHandleRequest>,
    ) -> Result<Response<FsOperationResult>, Status> {
        let req = request.into_inner();
        self.cleanup(identity(req.identity)?, Some(&req.handle_id))
            .await?;
        Ok(Response::new(FsOperationResult { success: true }))
    }

    async fn abort_owner(
        &self,
        request: Request<FsIdentity>,
    ) -> Result<Response<FsOperationResult>, Status> {
        self.cleanup(request.into_inner(), None).await?;
        Ok(Response::new(FsOperationResult { success: true }))
    }

    async fn begin_write(
        &self,
        request: Request<FsBeginWriteRequest>,
    ) -> Result<Response<FsWriteSession>, Status> {
        self.begin_control(request.into_inner())
            .await
            .map(Response::new)
    }

    async fn prepare_upload(
        &self,
        request: Request<FsPrepareUploadRequest>,
    ) -> Result<Response<FsPrepareUploadResponse>, Status> {
        self.prepare_control(request.into_inner())
            .await
            .map(Response::new)
    }

    async fn renew_write(
        &self,
        request: Request<FsWriteHandle>,
    ) -> Result<Response<FsWriteSession>, Status> {
        self.change_control(request.into_inner(), super::writes::WriteChange::Renew)
            .await
            .map(Response::new)
    }

    async fn abort_write(
        &self,
        request: Request<FsWriteHandle>,
    ) -> Result<Response<FsWriteSession>, Status> {
        self.change_control(request.into_inner(), super::writes::WriteChange::Abort)
            .await
            .map(Response::new)
    }

    async fn get_write_status(
        &self,
        request: Request<FsWriteHandle>,
    ) -> Result<Response<FsWriteSession>, Status> {
        self.status_control(request.into_inner())
            .await
            .map(Response::new)
    }

    async fn commit_write(
        &self,
        request: Request<FsWriteHandle>,
    ) -> Result<Response<FsEntry>, Status> {
        let (access, id) = self.write_handle(Some(request.into_inner()))?;
        Ok(Response::new(
            self.0.commit_write(&access, &id).await?.into(),
        ))
    }

    async fn abort_write_owner(
        &self,
        request: Request<FsWriteOwnerRequest>,
    ) -> Result<Response<FsOperationResult>, Status> {
        let req = request.into_inner();
        let access = self.saved_access(req.identity, &req.project_id)?;
        self.0.abort_write_owner(&access).await?;
        Ok(Response::new(FsOperationResult { success: true }))
    }

    async fn read_write_base(
        &self,
        request: Request<FsReadWriteBaseRequest>,
    ) -> Result<Response<FsReadResponse>, Status> {
        let req = request.into_inner();
        let (access, id) = self.write_handle(req.handle)?;
        Ok(Response::new(FsReadResponse {
            data: self
                .0
                .read_write_base(&access, &id, req.offset, req.length)
                .await?
                .to_vec(),
        }))
    }
}
