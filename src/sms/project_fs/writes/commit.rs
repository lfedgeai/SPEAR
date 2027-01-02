//! Verify outside locks, then atomically publish the content and historical outcome.
//! 锁外验证上传，再原子发布内容与历史结果。
use crate::sms::project_fs::{
    lock_plan::Operation,
    model::{Entry, Node},
    repository::PublicationGuards,
    service::ProjectFileSystem,
    types::info,
    types::{FileInfo, FsAccessContext},
    write_session::{deadline, FrozenUpload, WriteMode, WriteSession, WriteState},
};
use tonic::{Code, Status};

impl ProjectFileSystem {
    pub(in crate::sms::project_fs) async fn commit_write(
        &self,
        access: &FsAccessContext,
        id: &str,
    ) -> Result<FileInfo, Status> {
        let observed = self.write_status(access, id).await?;
        if let Some(result) = outcome(&observed) {
            return result;
        }
        self.authorize(access, true).await?;
        observed.check_live(now(), self.repo.write_epoch(&access.project).await?)?;
        let WriteState::Prepared { upload } = &observed.state else {
            return Err(Status::failed_precondition("Write is not prepared"));
        };
        // HEAD owns no membership, Task, Session, Node or Content guards.
        // HEAD 不持有 membership、Task、Session、Node 或 Content 守卫。
        self.verify_upload(&observed, upload).await?;

        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        let guards = self
            .coordinate(&access.project, Operation::Publish(id))
            .await?;
        let previous = self.write_status(access, id).await?;
        if let Some(result) = outcome(&previous) {
            return result;
        }
        self.authorize(access, true).await?;
        previous.check_live(now(), self.repo.write_epoch(&access.project).await?)?;
        if previous.state != observed.state {
            return Err(Status::failed_precondition("Prepared upload changed"));
        }
        let mut session = previous.clone();
        session.expires_at_ms = deadline(now(), self.config.result_retention_secs)?;
        let target = self.publication_target(&previous, upload).await;
        let (node, path) = match target {
            Ok(target) => target,
            Err(error)
                if matches!(
                    error.code(),
                    Code::Aborted | Code::AlreadyExists | Code::NotFound | Code::FailedPrecondition
                ) =>
            {
                session.state = WriteState::Conflict;
                self.repo
                    .update_session(
                        &previous,
                        &session,
                        PublicationGuards {
                            _membership: membership,
                            _domains: guards,
                            _task_access: task_access,
                        },
                    )
                    .await?;
                return Err(conflict());
            }
            Err(error) => return Err(error),
        };
        session.state = WriteState::Committed {
            node: node.clone(),
            path: path.clone(),
        };
        self.repo
            .commit_session(
                &previous,
                &session,
                &node,
                PublicationGuards {
                    _membership: membership,
                    _domains: guards,
                    _task_access: task_access,
                },
            )
            .await?;
        Ok(info(&path, Some(&node)))
    }

    async fn publication_target(
        &self,
        session: &WriteSession,
        upload: &FrozenUpload,
    ) -> Result<(Node, String), Status> {
        let project = &session.access.project;
        let mut node = if session.mode == WriteMode::Create {
            if self
                .repo
                .child(project, &session.node.parent_id, &session.node.name)
                .await?
                .is_some()
            {
                return Err(conflict());
            }
            session.node.clone()
        } else {
            let mut current = self
                .repo
                .node(project, &session.node.id)
                .await?
                .ok_or_else(conflict)?;
            let Entry::File {
                content_revision, ..
            } = current.entry
            else {
                return Err(conflict());
            };
            if Some(content_revision) != session.base_content_revision {
                return Err(conflict());
            }
            current.bump()?;
            current
        };
        let content_revision = session
            .base_content_revision
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| Status::out_of_range("Content revision exhausted"))?;
        node.entry = Entry::File {
            content_key: session.id.clone(),
            size: upload.size,
            content_type: upload.content_type.clone(),
            content_revision,
        };
        node.last_commit_id = session.id.clone();
        let path = self.repo.path(project, &node).await.map_err(|error| {
            if error.code() == Code::DataLoss {
                conflict()
            } else {
                error
            }
        })?;
        Ok((node, path))
    }
}

fn outcome(session: &WriteSession) -> Option<Result<FileInfo, Status>> {
    match &session.state {
        WriteState::Committed { node, path } => Some(Ok(info(path, Some(node)))),
        WriteState::Conflict => Some(Err(conflict())),
        WriteState::Aborted | WriteState::Expired => {
            Some(Err(Status::failed_precondition("Write is terminal")))
        }
        _ => None,
    }
}

fn conflict() -> Status {
    Status::aborted("File content or target version conflict")
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
