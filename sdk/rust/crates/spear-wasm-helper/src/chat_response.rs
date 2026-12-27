//! Shared chat-completion response view helpers for Rust-first samples.
//! Rust-first 示例共享的 chat completion 响应视图辅助模块。

use serde::Deserialize;
use serde_json::Value;

/// Minimal guest-facing view over one chat-completion response body.
/// 面向 guest 的最小 chat completion 响应视图。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatCompletionResponseView {
    #[serde(rename = "_spear", default)]
    pub spear: Option<SpearDebugView>,
    #[serde(rename = "_backend", default)]
    pub backend: Option<BackendDebugView>,
    #[serde(default)]
    pub choices: Vec<ChatChoiceView>,
    #[serde(default)]
    pub error: Option<ChatErrorView>,
    #[serde(default)]
    pub usage: Option<Value>,
}

/// Debug metadata injected by Spear into guest-visible chat responses.
/// Spear 注入到 guest 可见 chat 响应中的调试元数据。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SpearDebugView {
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// Structured backend metadata injected by backend adapters through the host.
/// backend adapter 通过 host 注入的结构化 backend 元数据。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BackendDebugView {
    #[serde(default)]
    pub backend_name: Option<String>,
    /// Configured vendor identity and protocol; no legacy field aliases.
    /// 配置中的厂商身份与协议，不提供旧字段别名。
    #[serde(default)]
    pub provider_name: Option<String>,
    #[serde(default)]
    pub api_profile: Option<String>,
    /// Effective backend model for this response.
    /// 本次响应实际生效的 backend 模型。
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub extra: Option<Value>,
}

/// Minimal choice view that keeps only fields samples commonly consume.
/// 仅保留 sample 常用字段的最小 choice 视图。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatChoiceView {
    #[serde(default)]
    pub index: Option<u32>,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub message: Option<ChatMessageView>,
}

/// Minimal assistant message view for guest-side display and tool handling.
/// 面向 guest 侧展示与 tool 处理的最小 assistant message 视图。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatMessageView {
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub content: Option<Value>,
    #[serde(default)]
    pub tool_calls: Vec<ChatToolCallView>,
}

/// Minimal tool-call view preserved for future Rust sample reuse.
/// 为后续 Rust sample 复用保留的最小 tool call 视图。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatToolCallView {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(rename = "type", default)]
    pub ty: Option<String>,
    #[serde(default)]
    pub function: Option<ChatToolFunctionView>,
}

/// Minimal function-call payload inside one tool call.
/// 单个 tool call 内部的最小 function 调用载荷。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatToolFunctionView {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arguments: Option<String>,
}

/// Minimal upstream error view for guest-side error display.
/// 供 guest 侧显示错误的最小上游错误视图。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatErrorView {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

impl ChatCompletionResponseView {
    /// Parse one raw chat-completion JSON response into a typed view.
    /// 将一份原始 chat completion JSON 响应解析成类型化视图。
    pub fn from_raw(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }

    /// Return the first assistant message if present.
    /// 返回第一条 assistant message（如果存在）。
    pub fn first_message(&self) -> Option<&ChatMessageView> {
        self.choices.first()?.message.as_ref()
    }

    /// Extract user-visible display text from the first assistant message.
    /// 从第一条 assistant message 中提取面向用户的显示文本。
    pub fn display_text(&self) -> Option<String> {
        let content = self.first_message()?.content.as_ref()?;
        extract_display_text_from_content(content)
    }

    /// Return the first user-visible error message when available.
    /// 返回第一条面向用户可见的错误消息（如果存在）。
    pub fn error_message(&self) -> Option<&str> {
        self.error.as_ref()?.message.as_deref()
    }
}

/// Extract one user-visible display string from raw JSON, falling back to the
/// original JSON string when parsing or extraction fails.
/// 从原始 JSON 中提取一条面向用户的显示字符串；若解析或提取失败，则回退为原始 JSON。
pub fn extract_display_text(raw: &str) -> String {
    ChatCompletionResponseView::from_raw(raw)
        .ok()
        .and_then(|response| response.display_text())
        .unwrap_or_else(|| raw.to_string())
}

/// Extract one visible display string when the response actually contains
/// user-facing assistant text.
/// 仅在响应里确实存在面向用户可见的 assistant 文本时提取一条显示字符串。
pub fn extract_non_empty_display_text(raw: &str) -> Option<String> {
    match ChatCompletionResponseView::from_raw(raw) {
        Ok(response) => response
            .display_text()
            .filter(|text| !text.trim().is_empty()),
        Err(_) => {
            if raw.trim().is_empty() {
                None
            } else {
                Some(raw.to_string())
            }
        }
    }
}

/// Extract one visible string for guest UX, preferring non-empty assistant text
/// and then a structured upstream error message.
/// 为 guest 交互提取一条可见字符串；优先返回非空 assistant 文本，其次返回结构化上游错误。
pub fn extract_non_empty_display_or_error_text(raw: &str) -> Option<String> {
    match ChatCompletionResponseView::from_raw(raw) {
        Ok(response) => response
            .display_text()
            .filter(|text| !text.trim().is_empty())
            .or_else(|| {
                response
                    .error_message()
                    .map(str::trim)
                    .filter(|message| !message.is_empty())
                    .map(|message| format!("error: {message}"))
            }),
        Err(_) => {
            if raw.trim().is_empty() {
                None
            } else {
                Some(raw.to_string())
            }
        }
    }
}

fn extract_display_text_from_content(content: &Value) -> Option<String> {
    match content {
        Value::String(text) => Some(text.clone()),
        // Some OpenAI-compatible backends return structured content parts for
        // the assistant message. / 一些 OpenAI 兼容后端会为 assistant message
        // 返回结构化 content parts。
        Value::Array(parts) => {
            let combined = parts
                .iter()
                .filter_map(extract_text_part)
                .collect::<Vec<_>>()
                .join("");
            if combined.is_empty() {
                None
            } else {
                Some(combined)
            }
        }
        _ => None,
    }
}

fn extract_text_part(value: &Value) -> Option<&str> {
    value
        .get("text")
        .and_then(Value::as_str)
        .or_else(|| value.get("content").and_then(Value::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_identity_keeps_custom_vendor_and_local_profile() {
        // A reused HTTP adapter must not turn vLLM into chat_http or OpenAI.
        // 复用 HTTP adapter 不能把 vLLM 改写为 chat_http 或 OpenAI。
        let raw = r#"{"_backend":{"provider_name":"my-company-gateway","api_profile":"vllm"},"choices":[]}"#;
        let backend = ChatCompletionResponseView::from_raw(raw)
            .unwrap()
            .backend
            .unwrap();
        assert_eq!(backend.provider_name.as_deref(), Some("my-company-gateway"));
        assert_eq!(backend.api_profile.as_deref(), Some("vllm"));

        let old = r#"{"_backend":{"provider":"openai","adapter_kind":"chat_http"}}"#;
        let backend = ChatCompletionResponseView::from_raw(old)
            .unwrap()
            .backend
            .unwrap();
        assert!(backend.provider_name.is_none());
        assert!(backend.api_profile.is_none());
    }

    #[test]
    fn display_text_prefers_assistant_message_content() {
        let raw = r#"{"_spear":{"backend":"backend-1","model":"deepseek-v4-pro"},"_backend":{"backend_name":"backend-1","provider_name":"deepseek","api_profile":"chat_http","model":"deepseek-v4-pro"},"choices":[{"message":{"content":"Hi! How can I help you today?","tool_calls":[]}}],"usage":{"total_tokens":109}}"#;
        let response = ChatCompletionResponseView::from_raw(raw).expect("parse response");
        assert_eq!(
            response
                .spear
                .as_ref()
                .and_then(|value| value.backend.as_deref()),
            Some("backend-1")
        );
        assert_eq!(
            response
                .backend
                .as_ref()
                .and_then(|value| value.provider_name.as_deref()),
            Some("deepseek")
        );
        assert_eq!(
            response
                .backend
                .as_ref()
                .and_then(|value| value.api_profile.as_deref()),
            Some("chat_http")
        );
        assert_eq!(
            response.display_text().as_deref(),
            Some("Hi! How can I help you today?")
        );
    }

    #[test]
    fn extract_non_empty_display_text_rejects_blank_assistant_content() {
        let raw = r#"{"choices":[{"message":{"content":"   ","tool_calls":[]}}]}"#;
        assert_eq!(extract_non_empty_display_text(raw), None);
    }

    #[test]
    fn extract_non_empty_display_text_keeps_non_json_plaintext() {
        assert_eq!(
            extract_non_empty_display_text("plain text reply").as_deref(),
            Some("plain text reply")
        );
    }

    #[test]
    fn extract_non_empty_display_or_error_text_returns_structured_error() {
        let raw = r#"{"error":{"message":"no candidate backend for model=\"hi\": available_models=[\"qwen4-max\"]"}}"#;
        assert_eq!(
            extract_non_empty_display_or_error_text(raw).as_deref(),
            Some("error: no candidate backend for model=\"hi\": available_models=[\"qwen4-max\"]")
        );
    }

    #[test]
    fn extract_non_empty_display_or_error_text_still_rejects_blank_assistant_content() {
        let raw = r#"{"choices":[{"message":{"content":"   ","tool_calls":[]}}]}"#;
        assert_eq!(extract_non_empty_display_or_error_text(raw), None);
    }

    #[test]
    fn display_text_supports_structured_content_parts() {
        let raw = r#"{"choices":[{"message":{"content":[{"type":"output_text","text":"Hello"},{"type":"output_text","text":" world"}]}}]}"#;
        let response = ChatCompletionResponseView::from_raw(raw).expect("parse response");
        assert_eq!(response.display_text().as_deref(), Some("Hello world"));
    }

    #[test]
    fn extract_display_text_falls_back_to_raw_json_when_message_text_missing() {
        let raw = r#"{"choices":[{"message":{"role":"assistant"}}]}"#;
        assert_eq!(extract_display_text(raw), raw);
    }

    #[test]
    fn error_message_exposes_upstream_error_payload() {
        let raw = r#"{"error":{"code":"upstream_error","message":"upstream status: 503"}}"#;
        let response = ChatCompletionResponseView::from_raw(raw).expect("parse response");
        assert_eq!(response.error_message(), Some("upstream status: 503"));
    }
}
