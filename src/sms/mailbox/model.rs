//! Mailbox domain models / Mailbox 领域模型

use std::collections::HashMap;

/// Draft payload used before one mailbox message receives a sequence number.
/// 在消息被分配 mailbox 序号之前使用的草稿载荷。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailDraft {
    /// Message subject / 消息主题
    pub subject: String,
    /// Message body / 消息正文
    pub body: String,
    /// Derived sender identity / 派生的发送方标识
    pub sender_id: String,
    /// Optional sender label / 可选发送方标签
    pub sender_label: Option<String>,
    /// Extensible message metadata / 可扩展消息元数据
    pub metadata: HashMap<String, String>,
}

/// Stored send-idempotency result.
/// 已持久化的发送幂等结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendDedupeRecord {
    /// Sender identity used for dedupe scope / 用于幂等作用域的发送方标识
    pub sender_id: String,
    /// Receiver mailbox id / 接收方邮箱 ID
    pub mailbox_id: String,
    /// Idempotency key / 幂等键
    pub idempotency_key: String,
    /// Existing message id / 已存在的消息 ID
    pub message_id: String,
    /// Existing mailbox sequence / 已存在的邮箱序号
    pub seq: u64,
    /// Original creation timestamp / 原始创建时间
    pub created_at_ms: u64,
}

/// Logical mailbox category / 逻辑 mailbox 类别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailboxKind {
    /// Agent-scoped mailbox / Agent 级 mailbox
    Agent,
    /// Task-scoped mailbox / Task 级 mailbox
    Task,
    /// Stable system mailbox / 稳定系统 mailbox
    System,
}

impl MailboxKind {
    /// Return the stable storage label for the mailbox kind.
    /// 返回 mailbox 类别用于存储的稳定标签。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Task => "task",
            Self::System => "system",
        }
    }

    /// Parse one stored mailbox kind label.
    /// 解析一个已存储的 mailbox 类别标签。
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "agent" => Some(Self::Agent),
            "task" => Some(Self::Task),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

/// Stored lifecycle metadata for one mailbox.
/// 单个 mailbox 的生命周期元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxLifecycle {
    /// Stable mailbox id / 稳定 mailbox ID
    pub mailbox_id: String,
    /// Logical mailbox category / 逻辑 mailbox 类别
    pub kind: MailboxKind,
    /// Timestamp when the mailbox became orphaned / mailbox 进入 orphaned 状态的时间
    pub orphaned_at_ms: Option<u64>,
}
