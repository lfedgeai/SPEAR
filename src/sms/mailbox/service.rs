//! Mailbox service implementation / Mailbox 服务实现

use std::sync::Arc;

use tokio::sync::Mutex;
use uuid::Uuid;

use crate::proto::sms::{
    GetMailboxMessageRequest, GetMailboxMessageResponse, GetMailboxStateRequest,
    GetMailboxStateResponse, ListMailboxMessagesRequest, ListMailboxMessagesResponse,
    MailMessageSummary, MarkMailboxMessageReadRequest, MarkMailboxMessageReadResponse,
    SendMailboxMessageRequest, SendMailboxMessageResponse,
};
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::mailbox::model::{MailDraft, MailboxKind, MailboxLifecycle, SendDedupeRecord};
use crate::sms::mailbox::repository_kv::KvMailboxRepository;
use crate::sms::services::error::SmsError;
use crate::sms::task_repository::TaskRepository;

/// Mailbox request limits / Mailbox 请求限制
const DEFAULT_LIST_LIMIT: u32 = 20;
const MAX_LIST_LIMIT: u32 = 100;
const MAX_SUBJECT_LEN: usize = 256;
const MAX_BODY_LEN: usize = 64 * 1024;
const AGENT_ORPHAN_RETENTION_MS: u64 = 24 * 60 * 60 * 1000;
const TASK_ORPHAN_RETENTION_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// SMS-backed mailbox domain service.
/// 基于 SMS 的 mailbox 领域服务。
#[derive(Debug)]
pub struct MailboxServiceImpl {
    repo: Arc<KvMailboxRepository>,
    task_repository: Arc<TaskRepository>,
    instance_execution_index: Arc<InstanceExecutionIndex>,
    write_lock: Mutex<()>,
}

impl MailboxServiceImpl {
    /// Create a mailbox service from one repository.
    /// 基于仓储创建 mailbox 服务。
    pub fn new(
        repo: Arc<KvMailboxRepository>,
        task_repository: Arc<TaskRepository>,
        instance_execution_index: Arc<InstanceExecutionIndex>,
    ) -> Self {
        Self {
            repo,
            task_repository,
            instance_execution_index,
            write_lock: Mutex::new(()),
        }
    }

    /// Read aggregate mailbox state.
    /// 读取 mailbox 聚合状态。
    pub async fn get_state(
        &self,
        req: GetMailboxStateRequest,
    ) -> Result<GetMailboxStateResponse, SmsError> {
        let mailbox_id = validate_mailbox_id(&req.mailbox_id)?;
        let state = self.repo.get_state(&mailbox_id).await?;
        let has_new = req.since_seq.is_some_and(|since| state.latest_seq > since);
        Ok(GetMailboxStateResponse {
            has_unread: state.unread_count > 0,
            has_new,
            state: Some(state),
        })
    }

    /// List mailbox message summaries in newest-first order.
    /// 以 newest-first 顺序列出 mailbox 消息摘要。
    pub async fn list_messages(
        &self,
        req: ListMailboxMessagesRequest,
    ) -> Result<ListMailboxMessagesResponse, SmsError> {
        let mailbox_id = validate_mailbox_id(&req.mailbox_id)?;
        let limit = clamp_list_limit(req.limit) as usize;
        let messages = self
            .repo
            .list_messages(&mailbox_id, req.unread_only, req.cursor, limit)
            .await?;
        let next_cursor = messages.last().map(|message| message.seq);
        Ok(ListMailboxMessagesResponse {
            mailbox_id,
            messages: messages.into_iter().map(to_summary).collect(),
            next_cursor,
        })
    }

    /// Read one full mailbox message by id.
    /// 根据消息 ID 读取完整 mailbox 消息。
    pub async fn get_message(
        &self,
        req: GetMailboxMessageRequest,
    ) -> Result<GetMailboxMessageResponse, SmsError> {
        let message_id = validate_message_id(&req.message_id)?;
        let message = self.repo.get_message(&message_id).await?.ok_or_else(|| {
            SmsError::NotFound(format!("mailbox message not found: {message_id}"))
        })?;
        Ok(GetMailboxMessageResponse {
            message: Some(message),
        })
    }

    /// Mark one mailbox message as read in an idempotent way.
    /// 以幂等方式将 mailbox 消息标记为已读。
    pub async fn mark_read(
        &self,
        req: MarkMailboxMessageReadRequest,
    ) -> Result<MarkMailboxMessageReadResponse, SmsError> {
        let message_id = validate_message_id(&req.message_id)?;
        let _guard = self.write_lock.lock().await;
        let read_at_ms = now_ms();
        let message = self
            .repo
            .mark_read(&message_id, read_at_ms)
            .await?
            .ok_or_else(|| {
                SmsError::NotFound(format!("mailbox message not found: {message_id}"))
            })?;
        Ok(MarkMailboxMessageReadResponse {
            ok: true,
            message_id,
            read_at_ms: message.read_at_ms,
        })
    }

    /// Append one new mailbox message and optionally dedupe retries.
    /// 追加一条新 mailbox 消息，并在需要时去重重试请求。
    pub async fn send_message(
        &self,
        req: SendMailboxMessageRequest,
    ) -> Result<SendMailboxMessageResponse, SmsError> {
        let target = parse_mailbox_target(&req.to_mailbox_id)?;
        let sender_id = validate_sender_id(&req.sender_id)?;
        validate_message_payload(&req.subject, &req.body)?;

        let _guard = self.write_lock.lock().await;
        let mut lifecycle = self.validate_send_target(&target).await?;
        if let Some(idempotency_key) = non_empty_option(req.idempotency_key.as_deref()) {
            if let Some(existing) = self
                .repo
                .get_send_dedupe(&sender_id, &target.mailbox_id, &idempotency_key)
                .await?
            {
                return Ok(SendMailboxMessageResponse {
                    message_id: existing.message_id,
                    mailbox_id: existing.mailbox_id,
                    seq: existing.seq,
                    created_at_ms: existing.created_at_ms,
                });
            }
        }
        if lifecycle.orphaned_at_ms.is_some() {
            return Err(SmsError::Conflict(format!(
                "mailbox is orphaned and no longer accepts new messages: {}",
                target.mailbox_id
            )));
        }

        if self.repo.get_lifecycle(&target.mailbox_id).await?.is_none() {
            lifecycle.orphaned_at_ms = None;
            self.repo.put_lifecycle(lifecycle).await?;
        }

        let created_at_ms = now_ms();
        let message_id = format!("msg_{}", Uuid::new_v4().simple());
        let message = self
            .repo
            .append_message(
                &target.mailbox_id,
                MailDraft {
                    subject: req.subject,
                    body: req.body,
                    sender_id: sender_id.clone(),
                    sender_label: non_empty_option(req.sender_label.as_deref()),
                    metadata: req.metadata,
                },
                message_id.clone(),
                created_at_ms,
            )
            .await?;

        if let Some(idempotency_key) = non_empty_option(req.idempotency_key.as_deref()) {
            self.repo
                .put_send_dedupe(SendDedupeRecord {
                    sender_id,
                    mailbox_id: target.mailbox_id.clone(),
                    idempotency_key,
                    message_id: message.message_id.clone(),
                    seq: message.seq,
                    created_at_ms,
                })
                .await?;
        }

        Ok(SendMailboxMessageResponse {
            message_id: message.message_id,
            mailbox_id: target.mailbox_id,
            seq: message.seq,
            created_at_ms,
        })
    }

    /// Mark one mailbox orphaned so future sends are rejected.
    /// 将一个 mailbox 标记为 orphaned，使后续发送被拒绝。
    pub async fn mark_mailbox_orphaned(&self, mailbox_id: &str) -> Result<bool, SmsError> {
        let target = parse_mailbox_target(mailbox_id)?;
        if target.kind == MailboxKind::System {
            return Ok(false);
        }
        let _guard = self.write_lock.lock().await;
        let mut lifecycle = self
            .repo
            .get_lifecycle(&target.mailbox_id)
            .await?
            .unwrap_or(MailboxLifecycle {
                mailbox_id: target.mailbox_id.clone(),
                kind: target.kind,
                orphaned_at_ms: None,
            });
        if lifecycle.orphaned_at_ms.is_some() {
            return Ok(false);
        }
        lifecycle.orphaned_at_ms = Some(now_ms());
        self.repo.put_lifecycle(lifecycle).await?;
        Ok(true)
    }

    /// Garbage-collect orphaned mailboxes after their retention expires.
    /// 在 orphaned mailbox 的保留期结束后执行垃圾回收。
    pub async fn collect_garbage(&self, current_time_ms: u64) -> Result<usize, SmsError> {
        let _guard = self.write_lock.lock().await;
        let lifecycles = self.repo.list_lifecycles().await?;
        let mut deleted = 0usize;
        for lifecycle in lifecycles {
            let Some(orphaned_at_ms) = lifecycle.orphaned_at_ms else {
                continue;
            };
            let Some(retention_ms) = retention_for_kind(lifecycle.kind) else {
                continue;
            };
            if current_time_ms < orphaned_at_ms.saturating_add(retention_ms) {
                continue;
            }
            self.repo.delete_mailbox(&lifecycle.mailbox_id).await?;
            deleted = deleted.saturating_add(1);
        }
        Ok(deleted)
    }

    async fn validate_send_target(
        &self,
        target: &MailboxTarget,
    ) -> Result<MailboxLifecycle, SmsError> {
        match target.kind {
            MailboxKind::Agent => {
                if self
                    .instance_execution_index
                    .get_instance(&target.target_key)
                    .await?
                    .is_none()
                {
                    return Err(SmsError::NotFound(format!(
                        "target agent instance not found: {}",
                        target.target_key
                    )));
                }
            }
            MailboxKind::Task => {
                if self
                    .task_repository
                    .get_task(&target.target_key)
                    .await?
                    .is_none()
                {
                    return Err(SmsError::NotFound(format!(
                        "target task not found: {}",
                        target.target_key
                    )));
                }
            }
            MailboxKind::System => {}
        }
        Ok(self
            .repo
            .get_lifecycle(&target.mailbox_id)
            .await?
            .unwrap_or(MailboxLifecycle {
                mailbox_id: target.mailbox_id.clone(),
                kind: target.kind,
                orphaned_at_ms: None,
            }))
    }
}

fn clamp_list_limit(limit: u32) -> u32 {
    match limit {
        0 => DEFAULT_LIST_LIMIT,
        value => value.min(MAX_LIST_LIMIT),
    }
}

fn validate_mailbox_id(mailbox_id: &str) -> Result<String, SmsError> {
    let trimmed = mailbox_id.trim();
    if trimmed.is_empty() {
        return Err(SmsError::InvalidRequest(
            "mailbox_id is required".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MailboxTarget {
    mailbox_id: String,
    kind: MailboxKind,
    target_key: String,
}

fn parse_mailbox_target(mailbox_id: &str) -> Result<MailboxTarget, SmsError> {
    let mailbox_id = validate_mailbox_id(mailbox_id)?;
    let (prefix, raw_target) = mailbox_id.split_once('/').ok_or_else(|| {
        SmsError::InvalidRequest(
            "mailbox_id must use one supported prefix such as agent/, task/ or system/".to_string(),
        )
    })?;
    let target_key = raw_target.trim();
    if target_key.is_empty() {
        return Err(SmsError::InvalidRequest(
            "mailbox target key is required".to_string(),
        ));
    }
    let kind = match prefix {
        "agent" => MailboxKind::Agent,
        "task" => MailboxKind::Task,
        "system" => MailboxKind::System,
        _ => {
            return Err(SmsError::InvalidRequest(format!(
                "unsupported mailbox prefix: {prefix}"
            )));
        }
    };
    let target_key = target_key.to_string();
    Ok(MailboxTarget {
        mailbox_id,
        kind,
        target_key,
    })
}

fn validate_message_id(message_id: &str) -> Result<String, SmsError> {
    let trimmed = message_id.trim();
    if trimmed.is_empty() {
        return Err(SmsError::InvalidRequest(
            "message_id is required".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_sender_id(sender_id: &str) -> Result<String, SmsError> {
    let trimmed = sender_id.trim();
    if trimmed.is_empty() {
        return Err(SmsError::InvalidRequest(
            "sender_id is required".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_message_payload(subject: &str, body: &str) -> Result<(), SmsError> {
    if subject.trim().is_empty() {
        return Err(SmsError::InvalidRequest("subject is required".to_string()));
    }
    if subject.len() > MAX_SUBJECT_LEN {
        return Err(SmsError::InvalidRequest(format!(
            "subject exceeds max length: {MAX_SUBJECT_LEN}"
        )));
    }
    if body.trim().is_empty() {
        return Err(SmsError::InvalidRequest("body is required".to_string()));
    }
    if body.len() > MAX_BODY_LEN {
        return Err(SmsError::InvalidRequest(format!(
            "body exceeds max length: {MAX_BODY_LEN}"
        )));
    }
    Ok(())
}

fn non_empty_option(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn to_summary(message: crate::proto::sms::MailMessage) -> MailMessageSummary {
    MailMessageSummary {
        message_id: message.message_id,
        seq: message.seq,
        subject: message.subject,
        sender_id: message.sender_id,
        sender_label: message.sender_label,
        created_at_ms: message.created_at_ms,
        read_at_ms: message.read_at_ms,
        metadata: message.metadata,
    }
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

fn retention_for_kind(kind: MailboxKind) -> Option<u64> {
    match kind {
        MailboxKind::Agent => Some(AGENT_ORPHAN_RETENTION_MS),
        MailboxKind::Task => Some(TASK_ORPHAN_RETENTION_MS),
        MailboxKind::System => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{Instance, Task, TaskPriority, TaskSchedulingStrategy, TaskStatus};
    use crate::sms::instance_execution_index::InstanceExecutionIndex;
    use crate::sms::task_repository::TaskRepository;
    use crate::storage::MemoryKvStore;

    /// Snapshot encoding depends on identifier length, not spare String capacity.
    /// 快照编码依赖标识符长度，不依赖 String 预留容量。
    #[cfg(feature = "rocksdb")]
    #[tokio::test]
    async fn mailbox_snapshot_allocation_ignores_identifier_capacity() {
        let mut measurements = Vec::new();
        for (variant, capacity) in [("control", 6), ("stress", 256)] {
            let service = test_service().await;
            let mut task = service
                .task_repository
                .get_task("task-1")
                .await
                .unwrap()
                .unwrap();
            task.task_id = String::with_capacity(capacity);
            task.task_id.push_str("task-1");
            let demand = task.task_id.len();
            let sizing = task.task_id.capacity();
            service.task_repository.upsert_task(&task).await.unwrap();
            let (result, observed) = crate::storage::kv::allocation_tests::measure(
                service.task_repository.upsert_task(&task),
            )
            .await;
            println!(
                "\nUT_ALLOCATION {}",
                serde_json::json!({
                    "id": "allocation-638", "variant": variant,
                    "test": "mailbox_snapshot_allocation_ignores_identifier_capacity",
                    "demand": demand, "sizing": sizing, "metric": "bytes",
                    "observed": observed, "status": "completed"
                })
            );
            result.unwrap();
            assert_eq!(
                service.task_repository.get_task("task-1").await.unwrap(),
                Some(task)
            );
            measurements.push(observed);
        }
        assert!(measurements[0] > 0);
        assert_eq!(measurements[0], measurements[1]);
    }

    async fn test_service() -> MailboxServiceImpl {
        let task_repository = Arc::new(TaskRepository::new(Arc::new(MemoryKvStore::new())));
        let task = Task {
            project_id: "00000000-0000-4000-8000-000000000001".to_string(),
            task_id: "task-1".to_string(),
            name: "task-1".to_string(),
            description: String::new(),
            status: TaskStatus::Registered as i32,
            priority: TaskPriority::Normal as i32,
            endpoint: String::new(),
            version: String::new(),
            capabilities: Vec::new(),
            registered_at: 0,
            last_heartbeat: 0,
            metadata: Default::default(),
            config: Default::default(),
            executable: None,
            result_uris: Vec::new(),
            last_result_uri: String::new(),
            last_result_status: String::new(),
            last_completed_at: 0,
            last_result_metadata: Default::default(),
            deletion_requested_at: 0,
            deletion_reason: String::new(),
            desired_replicas: 1,
            scheduling_strategy: TaskSchedulingStrategy::Spread as i32,
        };
        task_repository.upsert_task(&task).await.unwrap();
        let instance_execution_index = Arc::new(InstanceExecutionIndex::new(
            Arc::new(MemoryKvStore::new()),
            16,
            60_000,
        ));
        instance_execution_index
            .upsert_instance_record(Instance {
                instance_id: "target".to_string(),
                task_id: "task-1".to_string(),
                node_uuid: "node-1".to_string(),
                status: 0,
                created_at_ms: 1,
                updated_at_ms: 1,
                last_seen_ms: 1,
                current_execution_id: String::new(),
                metadata: Default::default(),
                bootstrapped: false,
            })
            .await
            .unwrap();
        MailboxServiceImpl::new(
            Arc::new(KvMailboxRepository::new(Arc::new(MemoryKvStore::new()))),
            task_repository,
            instance_execution_index,
        )
    }

    #[tokio::test]
    async fn test_mailbox_service_send_and_read_flow() {
        let service = test_service().await;
        let sent = service
            .send_message(SendMailboxMessageRequest {
                to_mailbox_id: "agent/target".to_string(),
                subject: "handoff".to_string(),
                body: "continue from step 2".to_string(),
                metadata: Default::default(),
                idempotency_key: Some("dedupe-1".to_string()),
                sender_id: "agent/source".to_string(),
                sender_label: Some("planner".to_string()),
            })
            .await
            .unwrap();
        assert_eq!(sent.seq, 1);

        let state = service
            .get_state(GetMailboxStateRequest {
                mailbox_id: "agent/target".to_string(),
                since_seq: Some(0),
            })
            .await
            .unwrap();
        assert!(state.has_new);
        assert!(state.has_unread);

        let listed = service
            .list_messages(ListMailboxMessagesRequest {
                mailbox_id: "agent/target".to_string(),
                unread_only: true,
                cursor: None,
                limit: 20,
            })
            .await
            .unwrap();
        assert_eq!(listed.messages.len(), 1);
        assert_eq!(listed.messages[0].message_id, sent.message_id);

        let read = service
            .mark_read(MarkMailboxMessageReadRequest {
                message_id: sent.message_id.clone(),
            })
            .await
            .unwrap();
        assert!(read.ok);
        assert!(read.read_at_ms.is_some());

        let repeated = service
            .send_message(SendMailboxMessageRequest {
                to_mailbox_id: "agent/target".to_string(),
                subject: "handoff".to_string(),
                body: "continue from step 2".to_string(),
                metadata: Default::default(),
                idempotency_key: Some("dedupe-1".to_string()),
                sender_id: "agent/source".to_string(),
                sender_label: Some("planner".to_string()),
            })
            .await
            .unwrap();
        assert_eq!(repeated.message_id, sent.message_id);
    }

    #[tokio::test]
    async fn test_mailbox_service_rejects_missing_targets_and_orphaned_mailboxes() {
        let service = test_service().await;
        let missing_agent = service
            .send_message(SendMailboxMessageRequest {
                to_mailbox_id: "agent/missing".to_string(),
                subject: "handoff".to_string(),
                body: "continue".to_string(),
                metadata: Default::default(),
                idempotency_key: None,
                sender_id: "agent/source".to_string(),
                sender_label: None,
            })
            .await
            .unwrap_err();
        assert!(matches!(missing_agent, SmsError::NotFound(_)));

        let missing_task = service
            .send_message(SendMailboxMessageRequest {
                to_mailbox_id: "task/missing".to_string(),
                subject: "handoff".to_string(),
                body: "continue".to_string(),
                metadata: Default::default(),
                idempotency_key: None,
                sender_id: "agent/source".to_string(),
                sender_label: None,
            })
            .await
            .unwrap_err();
        assert!(matches!(missing_task, SmsError::NotFound(_)));

        service.mark_mailbox_orphaned("agent/target").await.unwrap();
        let orphaned = service
            .send_message(SendMailboxMessageRequest {
                to_mailbox_id: "agent/target".to_string(),
                subject: "handoff".to_string(),
                body: "continue".to_string(),
                metadata: Default::default(),
                idempotency_key: None,
                sender_id: "agent/source".to_string(),
                sender_label: None,
            })
            .await
            .unwrap_err();
        assert!(matches!(orphaned, SmsError::Conflict(_)));
    }

    #[tokio::test]
    async fn test_mailbox_service_collects_expired_orphaned_mailboxes() {
        let service = test_service().await;
        service
            .send_message(SendMailboxMessageRequest {
                to_mailbox_id: "task/task-1".to_string(),
                subject: "handoff".to_string(),
                body: "continue".to_string(),
                metadata: Default::default(),
                idempotency_key: None,
                sender_id: "agent/source".to_string(),
                sender_label: None,
            })
            .await
            .unwrap();
        service.mark_mailbox_orphaned("task/task-1").await.unwrap();
        let lifecycle = service
            .repo
            .get_lifecycle("task/task-1")
            .await
            .unwrap()
            .unwrap();
        let deleted = service
            .collect_garbage(lifecycle.orphaned_at_ms.unwrap() + TASK_ORPHAN_RETENTION_MS + 1)
            .await
            .unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(
            service
                .get_state(GetMailboxStateRequest {
                    mailbox_id: "task/task-1".to_string(),
                    since_seq: None,
                })
                .await
                .unwrap()
                .state
                .unwrap()
                .latest_seq,
            0
        );
    }
}
