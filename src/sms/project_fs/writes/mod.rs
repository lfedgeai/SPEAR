//! Durable controls shared by trusted transports, with no resident file bytes.
//! 可信传输入口共用的持久控制，不驻留文件字节。
use super::{
    lock_plan::Operation,
    model::{components, fs_error, Entry, Node},
    repository::PublicationGuards,
    service::ProjectFileSystem,
    types::FsAccessContext,
    write_session::{deadline, FrozenUpload, WriteMode, WriteSession, WriteState},
};
use tonic::Status;

mod commit;
mod maintenance;
mod uploads;

pub(super) enum WriteChange {
    Prepare(FrozenUpload),
    Renew,
    Abort,
}

impl ProjectFileSystem {
    pub(super) async fn begin_write(
        &self,
        access: &FsAccessContext,
        id: &str,
        path: &str,
        mode: WriteMode,
        expected_content_revision: Option<u64>,
    ) -> Result<WriteSession, Status> {
        if !uuid::Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id) {
            return Err(Status::invalid_argument("Expected canonical write UUID"));
        }
        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        self.authorize(access, true).await?;
        // Validate create syntax before resolving an absent parent.
        // 在解析可能不存在的父目录前校验创建路径。
        if mode == WriteMode::Create {
            if path.ends_with('/') {
                return Err(fs_error("EISDIR"));
            }
            if components(path)?.len() > self.config.max_depth {
                return Err(fs_error("ENAMETOOLONG"));
            }
            if expected_content_revision.is_some() {
                return Err(Status::invalid_argument(
                    "Create has no base content revision",
                ));
            }
        }
        let guards = self
            .coordinate(&access.project, Operation::Begin(path, id, mode))
            .await?;
        self.authorize(access, true).await?;
        if let Some(existing) = self.repo.write_session(&access.project, id).await? {
            check_owner(&existing, access)?;
            if existing.opened_path != path
                || existing.mode != mode
                || existing.expected_content_revision != expected_content_revision
            {
                return Err(Status::already_exists("Write ID parameters differ"));
            }
            existing.check_live(now(), self.repo.write_epoch(&access.project).await?)?;
            return Ok(existing);
        }
        let node = self
            .write_target(access, id, path, mode, expected_content_revision)
            .await?;
        let base_content_revision = match (&mode, &node.entry) {
            (WriteMode::Create, _) => None,
            (
                _,
                Entry::File {
                    content_revision, ..
                },
            ) => Some(*content_revision),
            _ => return Err(fs_error("EISDIR")),
        };
        let time = now();
        let session = WriteSession {
            schema_version: 1,
            id: id.into(),
            access: access.clone(),
            mode,
            opened_path: path.into(),
            expected_content_revision,
            node,
            base_content_revision,
            write_epoch: self.repo.write_epoch(&access.project).await?,
            expires_at_ms: deadline(time, self.config.write_session_idle_secs)?,
            max_expires_at_ms: deadline(time, self.config.write_session_max_secs)?,
            state: WriteState::Open,
        };
        self.repo
            .begin_session(
                &session,
                PublicationGuards {
                    _membership: membership,
                    _domains: guards,
                    _task_access: task_access,
                },
            )
            .await?;
        Ok(session)
    }

    async fn write_target(
        &self,
        access: &FsAccessContext,
        id: &str,
        path: &str,
        mode: WriteMode,
        expected: Option<u64>,
    ) -> Result<Node, Status> {
        if mode == WriteMode::Create {
            let (parent, name) = self.repo.destination(&access.project, path).await?;
            if self
                .repo
                .child(&access.project, &parent, &name)
                .await?
                .is_some()
            {
                return Err(Status::already_exists("File exists"));
            }
            return Ok(Node::new(
                parent,
                name,
                Entry::File {
                    content_key: id.into(),
                    size: 0,
                    content_type: "application/octet-stream".into(),
                    content_revision: 1,
                },
            ));
        }
        let node = self
            .repo
            .resolve(&access.project, path)
            .await?
            .ok_or_else(|| fs_error("EISDIR"))?;
        let Entry::File {
            content_revision,
            size,
            ..
        } = &node.entry
        else {
            return Err(fs_error("EISDIR"));
        };
        if expected.is_some_and(|revision| revision != *content_revision) {
            return Err(Status::aborted("File content version conflict"));
        }
        if mode == WriteMode::Append && *size > self.config.max_write_buffer_bytes as u64 {
            return Err(fs_error("EFBIG"));
        }
        Ok(node)
    }

    /// Lookup/abort match the original owner even after Task removal.
    /// 查询与取消即使在 Task 删除后也按原 owner 匹配。
    pub(super) async fn write_status(
        &self,
        access: &FsAccessContext,
        id: &str,
    ) -> Result<WriteSession, Status> {
        let session = self
            .repo
            .write_session(&access.project, id)
            .await?
            .ok_or_else(|| Status::not_found("Write session not found"))?;
        check_owner(&session, access)?;
        Ok(session)
    }

    /// Append downloads its pinned base, never a newly resolved path/version.
    /// Append 下载已固定的基础内容，绝不重新按路径选择版本。
    pub(super) async fn read_write_base(
        &self,
        access: &FsAccessContext,
        id: &str,
        offset: u64,
        length: u32,
    ) -> Result<bytes::Bytes, Status> {
        if length > 65536 {
            return Err(Status::invalid_argument("Read exceeds transfer limit"));
        }
        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        let guards = self
            .coordinate(&access.project, Operation::Session(id))
            .await?;
        let session = self.write_status(access, id).await?;
        self.authorize(access, true).await?;
        session.check_live(now(), self.repo.write_epoch(&access.project).await?)?;
        if session.mode != WriteMode::Append {
            return Err(Status::failed_precondition("Write has no append base"));
        }
        let Entry::File {
            content_key, size, ..
        } = &session.node.entry
        else {
            return Err(Status::data_loss("Invalid append base"));
        };
        // Transfer protection before releasing locks; abort/expiry may then remove session pins.
        // 释放锁前转交保护；之后取消/过期可以移除会话 pin。
        let _read = self.read_pins.acquire(&access.project, content_key)?;
        drop((guards, task_access, membership));
        self.content
            .read(
                &access.project,
                content_key,
                offset,
                (*size).saturating_sub(offset).min(length as u64),
            )
            .await
    }

    pub(super) async fn change_write(
        &self,
        access: &FsAccessContext,
        id: &str,
        change: WriteChange,
    ) -> Result<WriteSession, Status> {
        let membership = self.projects.membership.clone().read_owned().await;
        let task_access = self.task_access(access).await;
        let guards = self
            .coordinate(&access.project, Operation::Session(id))
            .await?;
        let previous = self.write_status(access, id).await?;
        let time = now();
        // Keep cleanup independent of current grants; only active changes publish.
        // 清理不依赖当前授权；只有活动会话的变更需要发布。
        let session = match change {
            WriteChange::Abort if !previous.state.active() => return Ok(previous),
            WriteChange::Abort => previous.abort(time, self.config.result_retention_secs)?,
            WriteChange::Prepare(upload) => {
                self.authorize(access, true).await?;
                previous.prepare(
                    upload,
                    time,
                    self.repo.write_epoch(&access.project).await?,
                    self.config.max_write_buffer_bytes,
                    self.config.write_session_idle_secs,
                )?
            }
            WriteChange::Renew => {
                self.authorize(access, true).await?;
                previous.renew(
                    time,
                    self.repo.write_epoch(&access.project).await?,
                    self.config.write_session_idle_secs,
                )?
            }
        };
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
        Ok(session)
    }
}

fn check_owner(session: &WriteSession, access: &FsAccessContext) -> Result<(), Status> {
    if &session.access != access {
        return Err(Status::permission_denied("Write session owner mismatch"));
    }
    Ok(())
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
