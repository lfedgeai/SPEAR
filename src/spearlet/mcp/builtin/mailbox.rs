//! Builtin mailbox MCP domain / 内建 mailbox MCP 领域

use serde::Deserialize;
use serde_json::{json, Value};

use crate::proto::sms::{
    mailbox_service_client::MailboxServiceClient, GetMailboxMessageRequest, GetMailboxStateRequest,
    ListMailboxMessagesRequest, MarkMailboxMessageReadRequest, SendMailboxMessageRequest,
};
use crate::spearlet::config::SpearletConfig;
use crate::spearlet::mcp::builtin::provider::BuiltinToolContext;
use crate::spearlet::sms_connector::sms_channel_lazy;

/// Builtin mailbox MCP domain.
/// 内建 mailbox MCP 领域。
#[derive(Debug, Clone)]
pub struct MailboxBuiltinDomain {
    config: Option<SpearletConfig>,
}

impl MailboxBuiltinDomain {
    /// Create the mailbox builtin domain from spearlet config.
    /// 基于 spearlet 配置创建 mailbox 内建领域。
    pub fn new(config: Option<SpearletConfig>) -> Self {
        Self { config }
    }

    /// List builtin mailbox tool definitions.
    /// 列出内建 mailbox 工具定义。
    pub fn tools(&self, ctx: &BuiltinToolContext) -> Vec<Value> {
        if ctx
            .instance_id
            .as_ref()
            .map(|value| value.trim().is_empty())
            .unwrap_or(true)
        {
            return Vec::new();
        }
        vec![
            json!({
                "name": "mailbox.get_state",
                "description": "Check whether the current mailbox has unread or new messages. / 检查当前邮箱是否存在未读或新消息。",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "mailbox_id": {"type": "string", "description": "Optional mailbox id. Defaults to the current agent mailbox. / 可选邮箱 ID，默认当前 agent 邮箱。"},
                        "since_seq": {"type": "integer", "minimum": 0, "description": "Optional cursor used to detect newly arrived mail. / 用于检测新到邮件的可选游标。"}
                    }
                }
            }),
            json!({
                "name": "mailbox.list_messages",
                "description": "List mailbox message summaries without fetching full message bodies. / 列出邮箱消息摘要而不拉取完整正文。",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "mailbox_id": {"type": "string"},
                        "unread_only": {"type": "boolean"},
                        "cursor": {"type": "integer", "minimum": 0},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 100}
                    }
                }
            }),
            json!({
                "name": "mailbox.get_message",
                "description": "Read one mailbox message with its full body and metadata. / 读取一条包含完整正文与元数据的邮箱消息。",
                "inputSchema": {
                    "type": "object",
                    "required": ["message_id"],
                    "properties": {
                        "message_id": {"type": "string"}
                    }
                }
            }),
            json!({
                "name": "mailbox.mark_read",
                "description": "Mark one mailbox message as read. This operation is idempotent. / 将一条邮箱消息标记为已读，该操作具备幂等性。",
                "inputSchema": {
                    "type": "object",
                    "required": ["message_id"],
                    "properties": {
                        "message_id": {"type": "string"}
                    }
                }
            }),
            json!({
                "name": "mailbox.send",
                "description": "Send one asynchronous mailbox message to another agent or shared mailbox. / 向另一个 agent 或共享邮箱发送一条异步消息。",
                "inputSchema": {
                    "type": "object",
                    "required": ["to_mailbox_id", "subject", "body"],
                    "properties": {
                        "to_mailbox_id": {"type": "string"},
                        "subject": {"type": "string"},
                        "body": {"type": "string"},
                        "metadata": {
                            "type": "object",
                            "additionalProperties": {"type": "string"}
                        },
                        "idempotency_key": {"type": "string"}
                    }
                }
            }),
        ]
    }

    /// Execute one mailbox builtin tool.
    /// 执行一个 mailbox 内建工具。
    pub async fn call_tool(
        &self,
        ctx: BuiltinToolContext,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<Value, String> {
        let config = self
            .config
            .as_ref()
            .ok_or_else(|| "spearlet config unavailable for builtin mailbox".to_string())?;
        let channel = sms_channel_lazy(config).map_err(|error| error.to_string())?;
        let mut client = MailboxServiceClient::new(channel);

        match tool_name {
            "mailbox.get_state" => {
                let args: GetStateArgs = decode_args(arguments_json)?;
                let mailbox_id = args.mailbox_id.unwrap_or(ctx.default_agent_mailbox_id()?);
                let response = client
                    .get_mailbox_state(GetMailboxStateRequest {
                        mailbox_id: mailbox_id.clone(),
                        since_seq: args.since_seq,
                    })
                    .await
                    .map_err(|error| error.to_string())?
                    .into_inner();
                let state = response
                    .state
                    .ok_or_else(|| "mailbox state missing from response".to_string())?;
                Ok(json!({
                    "mailbox_id": state.mailbox_id,
                    "latest_seq": state.latest_seq,
                    "unread_count": state.unread_count,
                    "has_unread": response.has_unread,
                    "has_new": response.has_new,
                }))
            }
            "mailbox.list_messages" => {
                let args: ListMessagesArgs = decode_args(arguments_json)?;
                let mailbox_id = args.mailbox_id.unwrap_or(ctx.default_agent_mailbox_id()?);
                let response = client
                    .list_mailbox_messages(ListMailboxMessagesRequest {
                        mailbox_id,
                        unread_only: args.unread_only.unwrap_or(false),
                        cursor: args.cursor,
                        limit: args.limit.unwrap_or(20),
                    })
                    .await
                    .map_err(|error| error.to_string())?
                    .into_inner();
                let messages = response
                    .messages
                    .into_iter()
                    .map(|message| {
                        json!({
                            "message_id": message.message_id,
                            "seq": message.seq,
                            "subject": message.subject,
                            "sender_id": message.sender_id,
                            "sender_label": message.sender_label,
                            "created_at_ms": message.created_at_ms,
                            "read_at_ms": message.read_at_ms,
                            "metadata": message.metadata,
                        })
                    })
                    .collect::<Vec<_>>();
                Ok(json!({
                    "mailbox_id": response.mailbox_id,
                    "messages": messages,
                    "next_cursor": response.next_cursor,
                }))
            }
            "mailbox.get_message" => {
                let args: GetMessageArgs = decode_args(arguments_json)?;
                let response = client
                    .get_mailbox_message(GetMailboxMessageRequest {
                        message_id: args.message_id,
                    })
                    .await
                    .map_err(|error| error.to_string())?
                    .into_inner();
                let message = response
                    .message
                    .ok_or_else(|| "mailbox message missing from response".to_string())?;
                Ok(json!({
                    "message": {
                        "message_id": message.message_id,
                        "mailbox_id": message.mailbox_id,
                        "seq": message.seq,
                        "subject": message.subject,
                        "body": message.body,
                        "sender_id": message.sender_id,
                        "sender_label": message.sender_label,
                        "created_at_ms": message.created_at_ms,
                        "read_at_ms": message.read_at_ms,
                        "metadata": message.metadata,
                    }
                }))
            }
            "mailbox.mark_read" => {
                let args: MarkReadArgs = decode_args(arguments_json)?;
                let response = client
                    .mark_mailbox_message_read(MarkMailboxMessageReadRequest {
                        message_id: args.message_id,
                    })
                    .await
                    .map_err(|error| error.to_string())?
                    .into_inner();
                Ok(json!({
                    "ok": response.ok,
                    "message_id": response.message_id,
                    "read_at_ms": response.read_at_ms,
                }))
            }
            "mailbox.send" => {
                let args: SendArgs = decode_args(arguments_json)?;
                let sender_id = ctx.sender_id()?;
                let response = client
                    .send_mailbox_message(SendMailboxMessageRequest {
                        to_mailbox_id: args.to_mailbox_id,
                        subject: args.subject,
                        body: args.body,
                        metadata: args.metadata.unwrap_or_default(),
                        idempotency_key: args.idempotency_key,
                        sender_id,
                        sender_label: ctx.sender_label(),
                    })
                    .await
                    .map_err(|error| error.to_string())?
                    .into_inner();
                Ok(json!({
                    "message_id": response.message_id,
                    "mailbox_id": response.mailbox_id,
                    "seq": response.seq,
                    "created_at_ms": response.created_at_ms,
                }))
            }
            other => Err(format!("unknown mailbox builtin tool: {other}")),
        }
    }
}

fn decode_args<T>(arguments_json: &str) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
{
    let trimmed = arguments_json.trim();
    let payload = if trimmed.is_empty() { "{}" } else { trimmed };
    serde_json::from_str(payload).map_err(|error| format!("invalid mailbox arguments: {error}"))
}

#[derive(Debug, Deserialize)]
struct GetStateArgs {
    mailbox_id: Option<String>,
    since_seq: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct ListMessagesArgs {
    mailbox_id: Option<String>,
    unread_only: Option<bool>,
    cursor: Option<u64>,
    limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct GetMessageArgs {
    message_id: String,
}

#[derive(Debug, Deserialize)]
struct MarkReadArgs {
    message_id: String,
}

#[derive(Debug, Deserialize)]
struct SendArgs {
    to_mailbox_id: String,
    subject: String,
    body: String,
    metadata: Option<std::collections::HashMap<String, String>>,
    idempotency_key: Option<String>,
}
