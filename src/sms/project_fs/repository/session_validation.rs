//! Restart validates both authoritative sessions and reverse protection indexes.
//! 重启同时校验权威会话与反向保护索引。
use super::{protections::ContentState, sessions::*, *};
use crate::sms::project_fs::write_session::{WriteMode, WriteSession, WriteState};

impl ProjectFsRepository {
    pub(super) fn decode_session(&self, key: &str, bytes: &[u8]) -> Result<WriteSession, Status> {
        if bytes.len() > 16 * 1024 {
            return Err(Status::data_loss("Write session exceeds metadata limit"));
        }
        let session: WriteSession = serde_json::from_slice(bytes)
            .map_err(|_| Status::data_loss("Invalid write session"))?;
        let invalid = || Status::data_loss("Invalid write session identity");
        if session.schema_version != 1
            || !canonical_uuid(&session.id)
            || !canonical_uuid(&session.access.project)
            || session.access.owner.is_empty()
            || session.access.owner.len() > 256
            || session
                .access
                .task
                .as_ref()
                .is_some_and(|id| id.is_empty() || id.len() > 256)
            || key != session_key(&session.access.project, &session.id)
            || components(&session.opened_path).is_err()
            || session.expires_at_ms <= 0
            || session.max_expires_at_ms <= 0
            || (session.state.active() && session.expires_at_ms > session.max_expires_at_ms)
        {
            return Err(invalid());
        }
        let node_bytes = serde_json::to_vec(&session.node).map_err(|_| invalid())?;
        decode_node(
            &node_key(&session.access.project, &session.node.id),
            &session.access.project,
            &node_bytes,
        )?;
        let Entry::File {
            content_key,
            content_revision,
            size,
            ..
        } = &session.node.entry
        else {
            return Err(invalid());
        };
        if match session.mode {
            WriteMode::Create => {
                session.base_content_revision.is_some() || content_key != &session.id
            }
            _ => {
                session.base_content_revision != Some(*content_revision)
                    || content_key == &session.id
            }
        } {
            return Err(invalid());
        }
        if let WriteState::Prepared { upload } = &session.state {
            upload
                .validate(self.config.max_write_buffer_bytes)
                .map_err(|_| invalid())?;
            if session.mode == WriteMode::Append && upload.size < *size {
                return Err(invalid());
            }
        }
        if let WriteState::Committed { node, path } = &session.state {
            let bytes = serde_json::to_vec(node).map_err(|_| invalid())?;
            decode_node(
                &node_key(&session.access.project, &node.id),
                &session.access.project,
                &bytes,
            )?;
            let Entry::File {
                content_key,
                content_revision,
                size,
                content_type,
            } = &node.entry
            else {
                return Err(invalid());
            };
            if node.id != session.node.id
                || content_key != &session.id
                || node.last_commit_id != session.id
                || Some(*content_revision)
                    != session.base_content_revision.unwrap_or(0).checked_add(1)
                || *size > self.config.max_write_buffer_bytes as u64
                || content_type.is_empty()
                || content_type.len() > 256
                || http::HeaderValue::from_str(content_type).is_err()
                || components(path).is_err()
                || path == "/"
                || path.ends_with('/')
            {
                return Err(invalid());
            }
        }
        Ok(session)
    }

    pub(super) async fn validate_session_metadata(&self, pair: &KvPair) -> Result<(), Status> {
        let parts: Vec<_> = pair.key.split(':').collect();
        let invalid = || Status::data_loss("Invalid write session index");
        match parts.as_slice() {
            ["project", "fs", "write_session", project, id] => {
                let session = self.write_session(project, id).await?.ok_or_else(invalid)?;
                self.expect_empty_index(&expiry_key(&session)).await?;
                if session.state.active() {
                    self.expect_empty_index(&format!("{}{}", owner_prefix(&session.access), id))
                        .await?;
                    self.expect_empty_index(&format!("project:fs:write_active:{project}:{id}"))
                        .await?;
                    for content in session.pinned_content() {
                        self.expect_empty_index(&pin_key(&session, content)).await?;
                        if self.content_state(project, content).await? != Some(ContentState::Active)
                        {
                            return Err(invalid());
                        }
                    }
                }
            }
            ["project", "fs", "content_state", project, content] => {
                if !canonical_uuid(project) || !canonical_uuid(content) {
                    return Err(invalid());
                }
                if self.content_state(project, content).await? == Some(ContentState::Deleting)
                    && (self.has_pins(project, content).await?
                        || self.has_content(project, content).await?)
                {
                    return Err(invalid());
                }
            }
            ["project", "fs", "write_epoch", project] => {
                self.write_epoch(project).await?;
            }
            ["project", "fs", "write_expiry", _, project, id]
            | ["project", "fs", "write_owner", project, _, id]
            | ["project", "fs", "content_pin", project, _, id]
            | ["project", "fs", "write_active", project, id] => {
                let session = self.write_session(project, id).await?.ok_or_else(invalid)?;
                let matches = match parts[2] {
                    "write_expiry" => pair.key == expiry_key(&session),
                    "write_owner" => {
                        session.state.active()
                            && pair.key == format!("{}{}", owner_prefix(&session.access), id)
                    }
                    "write_active" => session.state.active(),
                    _ => {
                        session.state.active()
                            && session
                                .pinned_content()
                                .any(|content| pin_key(&session, content) == pair.key)
                    }
                };
                if !matches || !pair.value.is_empty() {
                    return Err(invalid());
                }
            }
            _ => return Err(Status::data_loss("Unknown ProjectFS metadata key")),
        }
        Ok(())
    }

    async fn expect_empty_index(&self, key: &str) -> Result<(), Status> {
        if self.value(key).await? != Some(Vec::new()) {
            return Err(Status::data_loss("Missing write session index"));
        }
        Ok(())
    }
}
