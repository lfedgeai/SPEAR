//! Trusted write-control transport; saved principals remain usable for cleanup.
//! 可信写控制传输；清理仍可使用会话保存的身份。
use super::{
    rpc::{identity, ProjectFsRpc},
    types::info,
    types::FsAccessContext,
    write_session::{FrozenUpload, WriteMode, WriteSession, WriteState},
    writes::WriteChange,
};
use crate::proto::sms::{fs_identity::Principal, *};
use tonic::Status;

impl ProjectFsRpc {
    pub(super) async fn begin_control(
        &self,
        req: FsBeginWriteRequest,
    ) -> Result<FsWriteSession, Status> {
        let access = self.resolve_access_context(req.identity).await?;
        let mode = match FsOpenMode::try_from(req.mode) {
            Ok(FsOpenMode::Create) => WriteMode::Create,
            Ok(FsOpenMode::Replace) => WriteMode::Replace,
            Ok(FsOpenMode::Append) => WriteMode::Append,
            _ => return Err(Status::invalid_argument("Invalid write mode")),
        };
        self.0.authorize(&access, true).await?;
        self.0.require_direct_uploads()?;
        Ok(view(
            self.0
                .begin_write(
                    &access,
                    &req.write_id,
                    &req.path,
                    mode,
                    req.expected_content_revision,
                )
                .await?,
        ))
    }

    pub(super) fn saved_access(
        &self,
        identity_value: Option<FsIdentity>,
        project: &str,
    ) -> Result<FsAccessContext, Status> {
        let identity = identity(identity_value)?;
        if !uuid::Uuid::parse_str(project).is_ok_and(|id| id.to_string() == project) {
            return Err(Status::invalid_argument("Invalid write project"));
        }
        let task = match identity.principal.unwrap() {
            Principal::ProjectId(id) if id == project => None,
            Principal::TaskId(id) => Some(id),
            _ => return Err(Status::permission_denied("Write project mismatch")),
        };
        Ok(FsAccessContext {
            project: project.into(),
            owner: identity.owner,
            task,
        })
    }

    pub(super) fn write_handle(
        &self,
        req: Option<FsWriteHandle>,
    ) -> Result<(FsAccessContext, String), Status> {
        let req = req.ok_or_else(|| Status::invalid_argument("Missing write handle"))?;
        if !uuid::Uuid::parse_str(&req.write_id).is_ok_and(|id| id.to_string() == req.write_id) {
            return Err(Status::invalid_argument("Invalid write ID"));
        }
        Ok((
            self.saved_access(req.identity, &req.project_id)?,
            req.write_id,
        ))
    }

    pub(super) async fn prepare_control(
        &self,
        req: FsPrepareUploadRequest,
    ) -> Result<FsPrepareUploadResponse, Status> {
        let (access, id) = self.write_handle(req.handle)?;
        let upload = FrozenUpload {
            size: req.size,
            sha256: req
                .sha256
                .try_into()
                .map_err(|_| Status::invalid_argument("SHA-256 must contain 32 bytes"))?,
            content_type: req.content_type,
        };
        #[cfg(feature = "sms-rustfs")]
        {
            let (session, ticket) = self.0.prepare_upload(&access, &id, upload).await?;
            Ok(FsPrepareUploadResponse {
                session: Some(view(session)),
                ticket: Some(FsUploadTicket {
                    url: ticket.url,
                    headers: ticket.headers.into_iter().collect(),
                    expires_in_secs: ticket.expires_in_secs,
                }),
            })
        }
        #[cfg(not(feature = "sms-rustfs"))]
        {
            let _ = (access, id, upload);
            self.0.require_direct_uploads()?;
            Err(Status::failed_precondition("Direct uploads unavailable"))
        }
    }

    pub(super) async fn change_control(
        &self,
        req: FsWriteHandle,
        change: WriteChange,
    ) -> Result<FsWriteSession, Status> {
        let (access, id) = self.write_handle(Some(req))?;
        Ok(view(self.0.change_write(&access, &id, change).await?))
    }

    pub(super) async fn status_control(
        &self,
        req: FsWriteHandle,
    ) -> Result<FsWriteSession, Status> {
        let (access, id) = self.write_handle(Some(req))?;
        Ok(view(self.0.write_status(&access, &id).await?))
    }
}

fn view(session: WriteSession) -> FsWriteSession {
    let (state, entry) = match &session.state {
        WriteState::Committed { node, path } => (FsWriteState::Committed, info(path, Some(node))),
        state => (
            match state {
                WriteState::Open => FsWriteState::Open,
                WriteState::Prepared { .. } => FsWriteState::Prepared,
                WriteState::Conflict => FsWriteState::Conflict,
                WriteState::Aborted => FsWriteState::Aborted,
                WriteState::Expired => FsWriteState::Expired,
                WriteState::Committed { .. } => unreachable!(),
            },
            info(&session.opened_path, Some(&session.node)),
        ),
    };
    FsWriteSession {
        write_id: session.id,
        project_id: session.access.project,
        state: state as i32,
        entry: Some(entry.into()),
        expires_at_ms: session.expires_at_ms,
        max_expires_at_ms: session.max_expires_at_ms,
    }
}
