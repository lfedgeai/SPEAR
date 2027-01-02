//! Sessions and their bounded query indexes publish in one durable batch.
//! 会话与有界查询索引在一个持久化批次内发布。
use super::*;
use crate::sms::project_fs::{types::FsAccessContext, write_session::WriteSession};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

pub(super) fn session_key(project: &str, id: &str) -> String {
    format!("project:fs:write_session:{project}:{id}")
}

pub(super) fn expiry_key(session: &WriteSession) -> String {
    format!(
        "project:fs:write_expiry:{:020}:{}:{}",
        session.expires_at_ms, session.access.project, session.id
    )
}

pub(super) fn owner_prefix(access: &FsAccessContext) -> String {
    // Encode the complete principal/owner tuple, so separators cannot alias identities.
    // 编码完整 principal/owner 元组，避免分隔符导致身份混淆。
    let identity = serde_json::to_vec(&(&access.owner, &access.task)).expect("string tuple");
    format!(
        "project:fs:write_owner:{}:{}:",
        access.project,
        URL_SAFE_NO_PAD.encode(identity)
    )
}

fn owner_key(session: &WriteSession) -> String {
    format!("{}{}", owner_prefix(&session.access), session.id)
}

fn active_key(session: &WriteSession) -> String {
    format!(
        "project:fs:write_active:{}:{}",
        session.access.project, session.id
    )
}

pub(super) fn pin_key(session: &WriteSession, content: &str) -> String {
    format!(
        "project:fs:content_pin:{}:{content}:{}",
        session.access.project, session.id
    )
}

impl ProjectFsRepository {
    pub(in crate::sms::project_fs) async fn write_session(
        &self,
        project: &str,
        id: &str,
    ) -> Result<Option<WriteSession>, Status> {
        let key = session_key(project, id);
        self.value(&key)
            .await?
            .map(|bytes| self.decode_session(&key, &bytes))
            .transpose()
    }

    pub(in crate::sms::project_fs) async fn begin_session(
        &self,
        session: &WriteSession,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let project = &session.access.project;
        if self.write_session(project, &session.id).await?.is_some()
            || self.content_state(project, &session.id).await?.is_some()
        {
            return Err(Status::already_exists(
                "Write identity has already been used",
            ));
        }
        // Retained results reserve capacity too; never evict unexpired history.
        // 保留结果同样占用容量，绝不驱逐尚未过期的历史。
        let prefix = session_key(project, "");
        let mut cursor = None;
        let mut count = 0;
        loop {
            let page = self.page(&prefix, cursor.as_deref(), PAGE_SIZE).await?;
            count += page.len();
            if count >= self.config.max_write_sessions {
                return Err(Status::resource_exhausted(
                    "Write session record limit exceeded",
                ));
            }
            if page.is_empty() {
                break;
            }
            cursor = page.last().map(|pair| pair.key.clone());
        }
        self.publish_session(None, session, guards).await
    }

    pub(in crate::sms::project_fs) async fn update_session(
        &self,
        previous: &WriteSession,
        session: &WriteSession,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        self.publish_session(Some(previous), session, guards).await
    }

    async fn publish_session(
        &self,
        previous: Option<&WriteSession>,
        session: &WriteSession,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let mutations = self.session_mutations(previous, session).await?;
        self.publish(mutations, guards).await
    }

    /// Build session/index changes without publishing, for atomic content commit.
    /// 只构造会话与索引变更而不发布，以便与内容提交组成原子批次。
    async fn session_mutations(
        &self,
        previous: Option<&WriteSession>,
        session: &WriteSession,
    ) -> Result<Vec<KvMutation>, Status> {
        let key = session_key(&session.access.project, &session.id);
        let bytes = serde_json::to_vec(session)
            .map_err(|_| Status::internal("Cannot encode write session"))?;
        self.decode_session(&key, &bytes)?;
        let mut mutations = Vec::new();
        if let Some(old) = previous {
            remove_indexes(old, &mut mutations);
        }
        mutations.push(KvMutation::Put(key, bytes));
        mutations.push(KvMutation::Put(expiry_key(session), Vec::new()));
        if session.state.active() {
            mutations.push(KvMutation::Put(owner_key(session), Vec::new()));
            mutations.push(KvMutation::Put(active_key(session), Vec::new()));
            for content in session.pinned_content() {
                self.activate_content(&session.access.project, content, &mut mutations)
                    .await?;
                mutations.push(KvMutation::Put(pin_key(session, content), Vec::new()));
            }
        }
        Ok(mutations)
    }

    pub(in crate::sms::project_fs) async fn commit_session(
        &self,
        previous: &WriteSession,
        session: &WriteSession,
        node: &Node,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let project = &session.access.project;
        if self.content_state(project, &session.id).await? != Some(ContentState::Active)
            || self.value(&pin_key(previous, &session.id)).await? != Some(Vec::new())
        {
            return Err(Status::aborted("Upload protection is unavailable"));
        }
        let mut mutations = if session.base_content_revision.is_none() {
            self.create_mutations(project, node).await?
        } else {
            self.replace_mutations(project, node).await?
        };
        mutations.extend(self.session_mutations(Some(previous), session).await?);
        // Node, reference, result and pin release share one synchronous WriteBatch.
        // 节点、引用、结果与 pin 释放共用一个同步 WriteBatch。
        self.publish(mutations, guards).await
    }

    pub(in crate::sms::project_fs) async fn forget_session(
        &self,
        session: &WriteSession,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        if session.state.active() {
            return Err(Status::failed_precondition(
                "Cannot forget active write session",
            ));
        }
        let mut mutations = vec![KvMutation::Delete(session_key(
            &session.access.project,
            &session.id,
        ))];
        remove_indexes(session, &mut mutations);
        self.publish(mutations, guards).await
    }

    pub(in crate::sms::project_fs) async fn has_active_writes(
        &self,
        project: &str,
    ) -> Result<bool, Status> {
        Ok(!self
            .page(&format!("project:fs:write_active:{project}:"), None, 1)
            .await?
            .is_empty())
    }

    pub(in crate::sms::project_fs) async fn owner_writes(
        &self,
        access: &FsAccessContext,
    ) -> Result<Vec<String>, Status> {
        let prefix = owner_prefix(access);
        Ok(self
            .page(&prefix, None, PAGE_SIZE)
            .await?
            .into_iter()
            .map(|pair| pair.key[prefix.len()..].to_owned())
            .collect())
    }

    pub(in crate::sms::project_fs) async fn due_writes(
        &self,
        now: i64,
    ) -> Result<Vec<WriteSession>, Status> {
        let mut sessions = Vec::new();
        for pair in self
            .page("project:fs:write_expiry:", None, PAGE_SIZE)
            .await?
        {
            let parts: Vec<_> = pair.key.split(':').collect();
            let [_, _, _, time, project, id] = parts.as_slice() else {
                return Err(Status::data_loss("Invalid write expiry index"));
            };
            let time = time
                .parse::<i64>()
                .map_err(|_| Status::data_loss("Invalid write expiry"))?;
            if time > now {
                break;
            }
            let session = self
                .write_session(project, id)
                .await?
                .ok_or_else(|| Status::data_loss("Dangling write expiry index"))?;
            // Concurrent renewal may move this index after the page was read.
            // 分页读取后，并发续租可能已经移动了索引。
            if expiry_key(&session) == pair.key {
                sessions.push(session);
            }
        }
        Ok(sessions)
    }
}

fn remove_indexes(session: &WriteSession, mutations: &mut Vec<KvMutation>) {
    mutations.push(KvMutation::Delete(expiry_key(session)));
    if session.state.active() {
        mutations.push(KvMutation::Delete(owner_key(session)));
        mutations.push(KvMutation::Delete(active_key(session)));
        for content in session.pinned_content() {
            mutations.push(KvMutation::Delete(pin_key(session, content)));
        }
    }
}
