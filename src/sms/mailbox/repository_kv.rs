//! KV-backed mailbox repository / 基于 KV 的 mailbox 仓储实现

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::proto::sms::{MailMessage, MailboxState};
use crate::sms::mailbox::model::{MailDraft, MailboxKind, MailboxLifecycle, SendDedupeRecord};
use crate::sms::services::error::SmsError;
use crate::storage::kv::{serialization, KvStore};

/// Key namespace helpers for mailbox persistence.
/// mailbox 持久化键空间辅助函数。
mod keys {
    /// Mailbox state prefix / mailbox 状态前缀
    pub const MAILBOX_STATE_PREFIX: &str = "mailbox:state:";
    /// Mailbox message prefix / mailbox 消息前缀
    pub const MAILBOX_MESSAGE_PREFIX: &str = "mailbox:message:";
    /// Message reference prefix / 消息反查前缀
    pub const MAILBOX_MESSAGE_REF_PREFIX: &str = "mailbox:message_ref:";
    /// Send idempotency prefix / 发送幂等前缀
    pub const MAILBOX_SEND_DEDUPE_PREFIX: &str = "mailbox:send_dedupe:";
    /// Mailbox lifecycle prefix / mailbox 生命周期前缀
    pub const MAILBOX_LIFECYCLE_PREFIX: &str = "mailbox:lifecycle:";

    /// Build one mailbox state key / 构建 mailbox 状态键
    pub fn mailbox_state(mailbox_id: &str) -> String {
        format!("{MAILBOX_STATE_PREFIX}{mailbox_id}")
    }

    /// Build the message prefix for one mailbox / 构建单个 mailbox 的消息前缀
    pub fn mailbox_message_prefix(mailbox_id: &str) -> String {
        format!("{MAILBOX_MESSAGE_PREFIX}{mailbox_id}:")
    }

    /// Build one mailbox message key / 构建 mailbox 消息键
    pub fn mailbox_message(mailbox_id: &str, seq: u64) -> String {
        format!("{}{seq:020}", mailbox_message_prefix(mailbox_id))
    }

    /// Build one message-ref key / 构建消息反查键
    pub fn mailbox_message_ref(message_id: &str) -> String {
        format!("{MAILBOX_MESSAGE_REF_PREFIX}{message_id}")
    }

    /// Build one send-dedupe key / 构建发送幂等键
    pub fn mailbox_send_dedupe(sender_id: &str, mailbox_id: &str, idempotency_key: &str) -> String {
        format!("{MAILBOX_SEND_DEDUPE_PREFIX}{sender_id}:{mailbox_id}:{idempotency_key}")
    }

    /// Build one lifecycle key / 构建生命周期键
    pub fn mailbox_lifecycle(mailbox_id: &str) -> String {
        format!("{MAILBOX_LIFECYCLE_PREFIX}{mailbox_id}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMailboxState {
    mailbox_id: String,
    latest_seq: u64,
    unread_count: u64,
    updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMailMessage {
    message_id: String,
    mailbox_id: String,
    seq: u64,
    subject: String,
    body: String,
    sender_id: String,
    sender_label: Option<String>,
    created_at_ms: u64,
    read_at_ms: Option<u64>,
    metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMessageRef {
    message_id: String,
    mailbox_id: String,
    seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredSendDedupeRecord {
    sender_id: String,
    mailbox_id: String,
    idempotency_key: String,
    message_id: String,
    seq: u64,
    created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMailboxLifecycle {
    mailbox_id: String,
    kind: String,
    orphaned_at_ms: Option<u64>,
}

impl From<StoredMailboxState> for MailboxState {
    fn from(value: StoredMailboxState) -> Self {
        Self {
            mailbox_id: value.mailbox_id,
            latest_seq: value.latest_seq,
            unread_count: value.unread_count,
            updated_at_ms: value.updated_at_ms,
        }
    }
}

impl From<MailboxState> for StoredMailboxState {
    fn from(value: MailboxState) -> Self {
        Self {
            mailbox_id: value.mailbox_id,
            latest_seq: value.latest_seq,
            unread_count: value.unread_count,
            updated_at_ms: value.updated_at_ms,
        }
    }
}

impl From<StoredMailMessage> for MailMessage {
    fn from(value: StoredMailMessage) -> Self {
        Self {
            message_id: value.message_id,
            mailbox_id: value.mailbox_id,
            seq: value.seq,
            subject: value.subject,
            body: value.body,
            sender_id: value.sender_id,
            sender_label: value.sender_label,
            created_at_ms: value.created_at_ms,
            read_at_ms: value.read_at_ms,
            metadata: value.metadata,
        }
    }
}

impl From<MailMessage> for StoredMailMessage {
    fn from(value: MailMessage) -> Self {
        Self {
            message_id: value.message_id,
            mailbox_id: value.mailbox_id,
            seq: value.seq,
            subject: value.subject,
            body: value.body,
            sender_id: value.sender_id,
            sender_label: value.sender_label,
            created_at_ms: value.created_at_ms,
            read_at_ms: value.read_at_ms,
            metadata: value.metadata,
        }
    }
}

impl From<StoredSendDedupeRecord> for SendDedupeRecord {
    fn from(value: StoredSendDedupeRecord) -> Self {
        Self {
            sender_id: value.sender_id,
            mailbox_id: value.mailbox_id,
            idempotency_key: value.idempotency_key,
            message_id: value.message_id,
            seq: value.seq,
            created_at_ms: value.created_at_ms,
        }
    }
}

impl From<SendDedupeRecord> for StoredSendDedupeRecord {
    fn from(value: SendDedupeRecord) -> Self {
        Self {
            sender_id: value.sender_id,
            mailbox_id: value.mailbox_id,
            idempotency_key: value.idempotency_key,
            message_id: value.message_id,
            seq: value.seq,
            created_at_ms: value.created_at_ms,
        }
    }
}

impl TryFrom<StoredMailboxLifecycle> for MailboxLifecycle {
    type Error = SmsError;

    fn try_from(value: StoredMailboxLifecycle) -> Result<Self, Self::Error> {
        let kind = MailboxKind::from_str(&value.kind).ok_or_else(|| {
            SmsError::Serialization(format!("unknown mailbox kind: {}", value.kind))
        })?;
        Ok(Self {
            mailbox_id: value.mailbox_id,
            kind,
            orphaned_at_ms: value.orphaned_at_ms,
        })
    }
}

impl From<MailboxLifecycle> for StoredMailboxLifecycle {
    fn from(value: MailboxLifecycle) -> Self {
        Self {
            mailbox_id: value.mailbox_id,
            kind: value.kind.as_str().to_string(),
            orphaned_at_ms: value.orphaned_at_ms,
        }
    }
}

/// KV-backed repository for mailbox records.
/// mailbox 记录的 KV 仓储实现。
#[derive(Debug, Clone)]
pub struct KvMailboxRepository {
    kv: Arc<dyn KvStore>,
}

impl KvMailboxRepository {
    /// Create a repository from a KV store.
    /// 基于 KV 存储创建仓储。
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self { kv }
    }

    /// Return the current aggregate state or one empty default state for new mailboxes.
    /// 返回当前聚合状态；若 mailbox 不存在则返回空状态。
    pub async fn get_state(&self, mailbox_id: &str) -> Result<MailboxState, SmsError> {
        match self.kv.get(&keys::mailbox_state(mailbox_id)).await? {
            Some(bytes) => {
                let stored: StoredMailboxState = serialization::deserialize(&bytes)?;
                Ok(stored.into())
            }
            None => Ok(MailboxState {
                mailbox_id: mailbox_id.to_string(),
                latest_seq: 0,
                unread_count: 0,
                updated_at_ms: 0,
            }),
        }
    }

    /// List mailbox messages using newest-first order.
    /// 使用 newest-first 顺序列出 mailbox 消息。
    pub async fn list_messages(
        &self,
        mailbox_id: &str,
        unread_only: bool,
        cursor: Option<u64>,
        limit: usize,
    ) -> Result<Vec<MailMessage>, SmsError> {
        let prefix = keys::mailbox_message_prefix(mailbox_id);
        let pairs = self.kv.scan_prefix(&prefix).await?;
        let mut messages = Vec::new();
        for pair in pairs {
            let stored: StoredMailMessage = serialization::deserialize(&pair.value)?;
            if unread_only && stored.read_at_ms.is_some() {
                continue;
            }
            if cursor.is_some_and(|value| stored.seq >= value) {
                continue;
            }
            messages.push(MailMessage::from(stored));
        }
        messages.sort_by(|a, b| b.seq.cmp(&a.seq));
        messages.truncate(limit.max(1));
        Ok(messages)
    }

    /// Resolve one message by id.
    /// 通过消息 ID 解析消息。
    pub async fn get_message(&self, message_id: &str) -> Result<Option<MailMessage>, SmsError> {
        let Some(bytes) = self.kv.get(&keys::mailbox_message_ref(message_id)).await? else {
            return Ok(None);
        };
        let message_ref: StoredMessageRef = serialization::deserialize(&bytes)?;
        self.get_message_by_location(&message_ref.mailbox_id, message_ref.seq)
            .await
            .map_err(SmsError::from)
    }

    /// Append one message and update aggregate state.
    /// 追加一条消息并更新聚合状态。
    pub async fn append_message(
        &self,
        mailbox_id: &str,
        draft: MailDraft,
        message_id: String,
        created_at_ms: u64,
    ) -> Result<MailMessage, SmsError> {
        let mut state = self.get_state(mailbox_id).await?;
        let seq = state.latest_seq.saturating_add(1);
        let message = MailMessage {
            message_id: message_id.clone(),
            mailbox_id: mailbox_id.to_string(),
            seq,
            subject: draft.subject,
            body: draft.body,
            sender_id: draft.sender_id,
            sender_label: draft.sender_label,
            created_at_ms,
            read_at_ms: None,
            metadata: draft.metadata,
        };
        state.latest_seq = seq;
        state.unread_count = state.unread_count.saturating_add(1);
        state.updated_at_ms = created_at_ms;

        let state_bytes = serialization::serialize(&StoredMailboxState::from(state))?;
        let message_bytes = serialization::serialize(&StoredMailMessage::from(message.clone()))?;
        let message_ref_bytes = serialization::serialize(&StoredMessageRef {
            message_id: message_id.clone(),
            mailbox_id: mailbox_id.to_string(),
            seq,
        })?;

        self.kv
            .put(&keys::mailbox_state(mailbox_id), &state_bytes)
            .await?;
        self.kv
            .put(&keys::mailbox_message(mailbox_id, seq), &message_bytes)
            .await?;
        self.kv
            .put(&keys::mailbox_message_ref(&message_id), &message_ref_bytes)
            .await?;
        Ok(message)
    }

    /// Mark one message as read and update aggregate unread state if needed.
    /// 将消息标记为已读，并在需要时更新聚合未读状态。
    pub async fn mark_read(
        &self,
        message_id: &str,
        read_at_ms: u64,
    ) -> Result<Option<MailMessage>, SmsError> {
        let Some(bytes) = self.kv.get(&keys::mailbox_message_ref(message_id)).await? else {
            return Ok(None);
        };
        let message_ref: StoredMessageRef = serialization::deserialize(&bytes)?;
        let Some(mut message) = self
            .get_message_by_location(&message_ref.mailbox_id, message_ref.seq)
            .await?
        else {
            return Ok(None);
        };
        if message.read_at_ms.is_none() {
            message.read_at_ms = Some(read_at_ms);
            let message_bytes =
                serialization::serialize(&StoredMailMessage::from(message.clone()))?;
            self.kv
                .put(
                    &keys::mailbox_message(&message_ref.mailbox_id, message_ref.seq),
                    &message_bytes,
                )
                .await?;

            let mut state = self.get_state(&message_ref.mailbox_id).await?;
            state.unread_count = state.unread_count.saturating_sub(1);
            state.updated_at_ms = read_at_ms;
            let state_bytes = serialization::serialize(&StoredMailboxState::from(state))?;
            self.kv
                .put(&keys::mailbox_state(&message_ref.mailbox_id), &state_bytes)
                .await?;
        }
        Ok(Some(message))
    }

    /// Return one stored send-dedupe record if present.
    /// 若存在则返回一条发送幂等记录。
    pub async fn get_send_dedupe(
        &self,
        sender_id: &str,
        mailbox_id: &str,
        idempotency_key: &str,
    ) -> Result<Option<SendDedupeRecord>, SmsError> {
        let Some(bytes) = self
            .kv
            .get(&keys::mailbox_send_dedupe(
                sender_id,
                mailbox_id,
                idempotency_key,
            ))
            .await?
        else {
            return Ok(None);
        };
        let stored: StoredSendDedupeRecord = serialization::deserialize(&bytes)?;
        Ok(Some(stored.into()))
    }

    /// Persist one send-dedupe record.
    /// 持久化一条发送幂等记录。
    pub async fn put_send_dedupe(&self, record: SendDedupeRecord) -> Result<(), SmsError> {
        let bytes = serialization::serialize(&StoredSendDedupeRecord::from(record.clone()))?;
        self.kv
            .put(
                &keys::mailbox_send_dedupe(
                    &record.sender_id,
                    &record.mailbox_id,
                    &record.idempotency_key,
                ),
                &bytes,
            )
            .await
            .map_err(SmsError::from)
    }

    /// Return one stored mailbox lifecycle record when present.
    /// 若存在则返回一条已存储的 mailbox 生命周期记录。
    pub async fn get_lifecycle(
        &self,
        mailbox_id: &str,
    ) -> Result<Option<MailboxLifecycle>, SmsError> {
        let Some(bytes) = self.kv.get(&keys::mailbox_lifecycle(mailbox_id)).await? else {
            return Ok(None);
        };
        let stored: StoredMailboxLifecycle = serialization::deserialize(&bytes)?;
        Ok(Some(MailboxLifecycle::try_from(stored)?))
    }

    /// Persist one mailbox lifecycle record.
    /// 持久化一条 mailbox 生命周期记录。
    pub async fn put_lifecycle(&self, lifecycle: MailboxLifecycle) -> Result<(), SmsError> {
        let bytes = serialization::serialize(&StoredMailboxLifecycle::from(lifecycle.clone()))?;
        self.kv
            .put(&keys::mailbox_lifecycle(&lifecycle.mailbox_id), &bytes)
            .await
            .map_err(SmsError::from)
    }

    /// List all stored mailbox lifecycle records.
    /// 列出所有已存储的 mailbox 生命周期记录。
    pub async fn list_lifecycles(&self) -> Result<Vec<MailboxLifecycle>, SmsError> {
        let pairs = self.kv.scan_prefix(keys::MAILBOX_LIFECYCLE_PREFIX).await?;
        let mut lifecycles = Vec::with_capacity(pairs.len());
        for pair in pairs {
            let stored: StoredMailboxLifecycle = serialization::deserialize(&pair.value)?;
            lifecycles.push(MailboxLifecycle::try_from(stored)?);
        }
        Ok(lifecycles)
    }

    /// Delete one mailbox and every derived record.
    /// 删除一个 mailbox 及其所有派生记录。
    pub async fn delete_mailbox(&self, mailbox_id: &str) -> Result<(), SmsError> {
        let message_prefix = keys::mailbox_message_prefix(mailbox_id);
        let messages = self.kv.scan_prefix(&message_prefix).await?;
        for pair in messages {
            let stored: StoredMailMessage = serialization::deserialize(&pair.value)?;
            self.kv.delete(&pair.key).await?;
            self.kv
                .delete(&keys::mailbox_message_ref(&stored.message_id))
                .await?;
        }

        let dedupe_pairs = self
            .kv
            .scan_prefix(keys::MAILBOX_SEND_DEDUPE_PREFIX)
            .await?;
        for pair in dedupe_pairs {
            let stored: StoredSendDedupeRecord = serialization::deserialize(&pair.value)?;
            if stored.mailbox_id == mailbox_id {
                self.kv.delete(&pair.key).await?;
            }
        }

        self.kv.delete(&keys::mailbox_state(mailbox_id)).await?;
        self.kv.delete(&keys::mailbox_lifecycle(mailbox_id)).await?;
        Ok(())
    }

    async fn get_message_by_location(
        &self,
        mailbox_id: &str,
        seq: u64,
    ) -> Result<Option<MailMessage>, SmsError> {
        let Some(bytes) = self.kv.get(&keys::mailbox_message(mailbox_id, seq)).await? else {
            return Ok(None);
        };
        let stored: StoredMailMessage = serialization::deserialize(&bytes)?;
        Ok(Some(stored.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sms::mailbox::model::{MailboxKind, MailboxLifecycle};
    use crate::storage::MemoryKvStore;

    fn test_draft(subject: &str) -> MailDraft {
        MailDraft {
            subject: subject.to_string(),
            body: format!("{subject} body"),
            sender_id: "agent/source".to_string(),
            sender_label: Some("planner".to_string()),
            metadata: HashMap::from([("task_id".to_string(), "task-1".to_string())]),
        }
    }

    #[tokio::test]
    async fn test_mailbox_repository_round_trip_and_mark_read() {
        let repo = KvMailboxRepository::new(Arc::new(MemoryKvStore::new()));
        let created = repo
            .append_message(
                "agent/target",
                test_draft("handoff"),
                "msg-1".to_string(),
                100,
            )
            .await
            .unwrap();

        let state = repo.get_state("agent/target").await.unwrap();
        assert_eq!(state.latest_seq, 1);
        assert_eq!(state.unread_count, 1);

        let fetched = repo.get_message("msg-1").await.unwrap().unwrap();
        assert_eq!(fetched, created);

        let updated = repo.mark_read("msg-1", 200).await.unwrap().unwrap();
        assert_eq!(updated.read_at_ms, Some(200));

        let state = repo.get_state("agent/target").await.unwrap();
        assert_eq!(state.unread_count, 0);

        let repeated = repo.mark_read("msg-1", 300).await.unwrap().unwrap();
        assert_eq!(repeated.read_at_ms, Some(200));
        let state = repo.get_state("agent/target").await.unwrap();
        assert_eq!(state.unread_count, 0);
    }

    #[tokio::test]
    async fn test_mailbox_repository_lists_newest_first_with_cursor() {
        let repo = KvMailboxRepository::new(Arc::new(MemoryKvStore::new()));
        repo.append_message(
            "agent/target",
            test_draft("first"),
            "msg-1".to_string(),
            100,
        )
        .await
        .unwrap();
        repo.append_message(
            "agent/target",
            test_draft("second"),
            "msg-2".to_string(),
            200,
        )
        .await
        .unwrap();

        let all = repo
            .list_messages("agent/target", false, None, 10)
            .await
            .unwrap();
        assert_eq!(all.iter().map(|m| m.seq).collect::<Vec<_>>(), vec![2, 1]);

        let paged = repo
            .list_messages("agent/target", false, Some(2), 10)
            .await
            .unwrap();
        assert_eq!(paged.iter().map(|m| m.seq).collect::<Vec<_>>(), vec![1]);
    }

    #[tokio::test]
    async fn test_mailbox_repository_persists_send_dedupe() {
        let repo = KvMailboxRepository::new(Arc::new(MemoryKvStore::new()));
        let record = SendDedupeRecord {
            sender_id: "agent/source".to_string(),
            mailbox_id: "agent/target".to_string(),
            idempotency_key: "key-1".to_string(),
            message_id: "msg-1".to_string(),
            seq: 1,
            created_at_ms: 100,
        };
        repo.put_send_dedupe(record.clone()).await.unwrap();

        let stored = repo
            .get_send_dedupe("agent/source", "agent/target", "key-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored, record);
    }

    #[tokio::test]
    async fn test_mailbox_repository_persists_lifecycle_and_deletes_mailbox() {
        let repo = KvMailboxRepository::new(Arc::new(MemoryKvStore::new()));
        repo.put_lifecycle(MailboxLifecycle {
            mailbox_id: "agent/target".to_string(),
            kind: MailboxKind::Agent,
            orphaned_at_ms: Some(100),
        })
        .await
        .unwrap();
        repo.append_message(
            "agent/target",
            test_draft("handoff"),
            "msg-1".to_string(),
            200,
        )
        .await
        .unwrap();
        repo.put_send_dedupe(SendDedupeRecord {
            sender_id: "agent/source".to_string(),
            mailbox_id: "agent/target".to_string(),
            idempotency_key: "key-1".to_string(),
            message_id: "msg-1".to_string(),
            seq: 1,
            created_at_ms: 200,
        })
        .await
        .unwrap();

        let lifecycle = repo.get_lifecycle("agent/target").await.unwrap().unwrap();
        assert_eq!(lifecycle.kind, MailboxKind::Agent);
        assert_eq!(repo.list_lifecycles().await.unwrap().len(), 1);

        repo.delete_mailbox("agent/target").await.unwrap();
        assert!(repo.get_message("msg-1").await.unwrap().is_none());
        assert!(repo.get_lifecycle("agent/target").await.unwrap().is_none());
        assert!(repo
            .get_send_dedupe("agent/source", "agent/target", "key-1")
            .await
            .unwrap()
            .is_none());
    }
}
