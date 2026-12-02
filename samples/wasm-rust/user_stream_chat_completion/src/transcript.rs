//! In-memory transcript for the Rust user-stream chat completion sample.
//! Rust 版 user-stream chat completion 示例的内存会话记录模块。

use std::collections::VecDeque;

use spear_wasm::{ChatRequestContext, SpearError};

#[derive(Debug, Clone, PartialEq, Eq)]
enum TranscriptRole {
    User,
    Assistant,
}

impl TranscriptRole {
    fn as_chat_role(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TranscriptMessage {
    role: TranscriptRole,
    content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RequestMessage {
    role: &'static str,
    content: String,
}

/// Bounded conversation history kept inside the sample process
/// 保存在示例进程内的有界对话历史
#[derive(Debug, Clone)]
pub struct ChatTranscript {
    messages: VecDeque<TranscriptMessage>,
    max_messages: usize,
}

impl ChatTranscript {
    pub fn new(max_messages: usize) -> Self {
        Self {
            messages: VecDeque::new(),
            max_messages: max_messages.max(1),
        }
    }

    /// Append the finished user/assistant exchange to transcript memory
    /// 将已完成的 user/assistant 往返追加到会话内存中
    pub fn record_turn(&mut self, user_prompt: &str, assistant_reply: &str) {
        self.push_message(TranscriptRole::User, user_prompt);
        self.push_message(TranscriptRole::Assistant, assistant_reply);
    }

    /// Serialize transcript history followed by the pending user prompt
    /// 将历史消息与当前待发送的 user prompt 一并序列化
    pub fn write_request_messages(
        &self,
        request_ctx: &mut ChatRequestContext,
        prompt: &str,
    ) -> Result<(), SpearError> {
        for message in self.request_messages(prompt) {
            request_ctx.write_message(message.role, &message.content)?;
        }
        Ok(())
    }

    fn request_messages(&self, prompt: &str) -> Vec<RequestMessage> {
        let mut messages = self
            .messages
            .iter()
            .map(|message| RequestMessage {
                role: message.role.as_chat_role(),
                content: message.content.clone(),
            })
            .collect::<Vec<_>>();

        if let Some(content) = normalized_message(prompt) {
            messages.push(RequestMessage {
                role: TranscriptRole::User.as_chat_role(),
                content,
            });
        }
        messages
    }

    fn push_message(&mut self, role: TranscriptRole, content: &str) {
        let Some(content) = normalized_message(content) else {
            return;
        };
        self.messages.push_back(TranscriptMessage { role, content });
        while self.messages.len() > self.max_messages {
            let _ = self.messages.pop_front();
        }
    }
}

fn normalized_message(content: &str) -> Option<String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_turn_keeps_recent_messages_within_limit() {
        let mut transcript = ChatTranscript::new(3);
        transcript.record_turn("one", "reply one");
        transcript.record_turn("two", "reply two");

        assert_eq!(
            transcript.request_messages("three"),
            vec![
                RequestMessage {
                    role: "assistant",
                    content: "reply one".to_string(),
                },
                RequestMessage {
                    role: "user",
                    content: "two".to_string(),
                },
                RequestMessage {
                    role: "assistant",
                    content: "reply two".to_string(),
                },
                RequestMessage {
                    role: "user",
                    content: "three".to_string(),
                },
            ]
        );
    }

    #[test]
    fn request_messages_ignores_blank_content() {
        let mut transcript = ChatTranscript::new(4);
        transcript.record_turn("  hello  ", " ");

        assert_eq!(
            transcript.request_messages("  next  "),
            vec![
                RequestMessage {
                    role: "user",
                    content: "hello".to_string(),
                },
                RequestMessage {
                    role: "user",
                    content: "next".to_string(),
                },
            ]
        );
    }
}
