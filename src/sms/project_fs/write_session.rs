//! Durable control-plane state contains no file bytes or upload credentials.
//! 持久化控制面状态不包含文件字节或上传凭证。
use super::{
    model::{Entry, Node},
    types::FsAccessContext,
};
use serde::{Deserialize, Serialize};
use tonic::Status;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WriteMode {
    Create,
    Replace,
    Append,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FrozenUpload {
    pub size: u64,
    pub sha256: [u8; 32],
    pub content_type: String,
}

impl FrozenUpload {
    pub(super) fn validate(&self, limit: usize) -> Result<(), Status> {
        if self.size > limit as u64 {
            return Err(Status::resource_exhausted("File exceeds upload limit"));
        }
        if self.content_type.is_empty()
            || self.content_type.len() > 256
            || http::HeaderValue::from_str(&self.content_type).is_err()
        {
            return Err(Status::invalid_argument("Invalid upload content type"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum WriteState {
    Open,
    Prepared { upload: FrozenUpload },
    // Keep the publication snapshot independent of the current node.
    // 发布快照独立于当前节点保存，后续覆盖或删除不改变历史结果。
    Committed { node: Node, path: String },
    Conflict,
    Aborted,
    Expired,
}

impl WriteState {
    pub(super) fn active(&self) -> bool {
        matches!(self, Self::Open | Self::Prepared { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WriteSession {
    pub schema_version: u32,
    pub id: String,
    pub access: FsAccessContext,
    pub mode: WriteMode,
    pub opened_path: String,
    pub expected_content_revision: Option<u64>,
    pub node: Node,
    pub base_content_revision: Option<u64>,
    pub write_epoch: u64,
    pub expires_at_ms: i64,
    pub max_expires_at_ms: i64,
    pub state: WriteState,
}

impl WriteSession {
    /// Freeze a complete upload specification and extend only its live lease.
    /// 冻结完整上传规格，仅延长仍有效的租约。
    pub(super) fn prepare(
        &self,
        upload: FrozenUpload,
        now: i64,
        epoch: u64,
        max_upload_bytes: usize,
        idle_secs: u64,
    ) -> Result<Self, Status> {
        self.check_live(now, epoch)?;
        upload.validate(max_upload_bytes)?;
        if self.mode == WriteMode::Append {
            if let Entry::File { size, .. } = self.node.entry {
                if upload.size < size {
                    return Err(Status::invalid_argument(
                        "Append upload is shorter than its base",
                    ));
                }
            }
        }
        match &self.state {
            WriteState::Open => {}
            WriteState::Prepared { upload: frozen } if frozen == &upload => {}
            _ => return Err(Status::failed_precondition("Prepared upload is immutable")),
        }
        let expires_at_ms = self.renewed_deadline(now, idle_secs)?;
        let mut next = self.clone();
        next.state = WriteState::Prepared { upload };
        next.expires_at_ms = expires_at_ms;
        Ok(next)
    }

    /// Renewal preserves the frozen state and never shortens the current lease.
    /// 续租保留冻结状态，且不缩短当前租约。
    pub(super) fn renew(&self, now: i64, epoch: u64, idle_secs: u64) -> Result<Self, Status> {
        self.check_live(now, epoch)?;
        let expires_at_ms = self.renewed_deadline(now, idle_secs)?;
        let mut next = self.clone();
        next.expires_at_ms = expires_at_ms;
        Ok(next)
    }

    /// Cleanup does not require a live lease or epoch; terminal history is immutable.
    /// 清理不要求有效租约或 epoch；终态历史不可变。
    pub(super) fn abort(&self, now: i64, retention_secs: u64) -> Result<Self, Status> {
        if !self.state.active() {
            return Ok(self.clone());
        }
        let expires_at_ms = deadline(now, retention_secs)?;
        let mut next = self.clone();
        next.state = WriteState::Aborted;
        next.expires_at_ms = expires_at_ms;
        Ok(next)
    }

    fn renewed_deadline(&self, now: i64, idle_secs: u64) -> Result<i64, Status> {
        Ok(self
            .expires_at_ms
            .max(deadline(now, idle_secs)?.min(self.max_expires_at_ms)))
    }

    /// The upload identity is the write ID; append additionally pins its old content.
    /// 上传身份就是 write ID；append 额外固定旧内容。
    pub(super) fn pinned_content(&self) -> impl Iterator<Item = &str> {
        let base = if self.mode == WriteMode::Append {
            match &self.node.entry {
                super::model::Entry::File { content_key, .. } => Some(content_key.as_str()),
                _ => None,
            }
        } else {
            None
        };
        std::iter::once(self.id.as_str()).chain(base)
    }

    pub(super) fn check_live(&self, now: i64, epoch: u64) -> Result<(), Status> {
        if !self.state.active() || now >= self.expires_at_ms {
            return Err(Status::failed_precondition(
                "Write session is terminal or expired",
            ));
        }
        if self.access.task.is_some() && epoch != self.write_epoch {
            return Err(Status::permission_denied("Write permission epoch changed"));
        }
        Ok(())
    }
}

/// Checked SMS wall-clock deadlines persist across restart; never wrap or resurrect.
/// 经检查的 SMS 墙钟期限跨重启保存，不回绕也不复活会话。
pub(super) fn deadline(now: i64, seconds: u64) -> Result<i64, Status> {
    let millis = seconds
        .checked_mul(1000)
        .and_then(|v| i64::try_from(v).ok());
    millis
        .and_then(|v| now.checked_add(v))
        .filter(|v| now >= 0 && *v > now)
        .ok_or_else(|| Status::out_of_range("Write session deadline exhausted"))
}

#[cfg(test)]
#[path = "write_session_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "write_session_format_tests.rs"]
mod format_tests;
