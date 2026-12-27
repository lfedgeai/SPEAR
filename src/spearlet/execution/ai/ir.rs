use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    ChatCompletions,
    Embeddings,
    ImageGeneration,
    SpeechToText,
    TextToSpeech,
}

#[derive(Debug, Clone, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
#[error("{code}: {message}")]
pub struct CanonicalError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub retryable: bool,
    pub operation: Option<Operation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub struct RoutingHints {
    /// Explicit backend chosen by the caller.
    /// 调用方显式指定的 backend。
    pub backend: Option<String>,
    /// Continuation-scoped backend affinity injected by the runtime.
    /// 运行时注入的续写链路 backend 亲和性。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_backend: Option<String>,
    #[serde(default)]
    pub allowlist: Vec<String>,
    #[serde(default)]
    pub denylist: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub struct Requirements {
    #[serde(default)]
    pub required_features: Vec<String>,

    #[serde(default)]
    pub required_transports: Vec<String>,
}

/// Unified AI invocation input, independent of provider wire formats.
/// 统一的 AI 调用输入，独立于厂商的传输格式。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRequest {
    pub version: u32,
    pub request_id: String,
    pub operation: Operation,
    #[serde(default)]
    pub meta: HashMap<String, String>,
    #[serde(default)]
    pub routing: RoutingHints,
    #[serde(default)]
    pub requirements: Requirements,
    pub timeout_ms: Option<u64>,
    pub payload: Payload,
    #[serde(default)]
    pub extra: HashMap<String, Value>,
}

impl AiRequest {
    pub fn validate_basic(&self) -> Result<(), CanonicalError> {
        if self.version != 1 {
            return Err(CanonicalError {
                code: "unsupported_version".to_string(),
                message: format!("unsupported ir version: {}", self.version),
                retryable: false,
                operation: Some(self.operation.clone()),
            });
        }
        let ok = matches!(
            (&self.operation, &self.payload),
            (Operation::ChatCompletions, Payload::ChatCompletions(_))
                | (Operation::Embeddings, Payload::Embeddings(_))
                | (Operation::ImageGeneration, Payload::ImageGeneration(_))
                | (Operation::SpeechToText, Payload::SpeechToText(_))
                | (Operation::TextToSpeech, Payload::TextToSpeech(_))
        );
        if !ok {
            return Err(CanonicalError {
                code: "payload_mismatch".to_string(),
                message: "operation and payload mismatch".to_string(),
                retryable: false,
                operation: Some(self.operation.clone()),
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ChatMessage {
    pub role: String,
    #[serde(default)]
    pub content: Value,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub function: ToolCallFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallFunction {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionsPayload {
    pub model: String,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub tools: Vec<Value>,
    #[serde(default)]
    pub params: HashMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingsPayload {
    #[serde(default)]
    pub input: Vec<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageGenerationPayload {
    pub prompt: String,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechToTextPayload {
    pub model: Option<String>,
    /// File audio for HTTP transcription; realtime sessions use their own audio stream.
    /// HTTP 转写的文件音频；实时会话使用独立音频流。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<super::audio::AudioFile>,
    /// Optional audio sample rate in Hz (e.g. 16000/8000). Backend-specific
    /// adapters may map it into provider session configuration.
    /// 可选音频采样率（Hz，例如 16000/8000）。后端适配器可将其映射到
    /// 对应服务商的会话配置。
    #[serde(default)]
    pub sample_rate: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextToSpeechPayload {
    pub model: Option<String>,
    pub input: String,
    pub voice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum Payload {
    ChatCompletions(ChatCompletionsPayload),
    Embeddings(EmbeddingsPayload),
    ImageGeneration(ImageGenerationPayload),
    SpeechToText(SpeechToTextPayload),
    TextToSpeech(TextToSpeechPayload),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum ResultPayload {
    Payload(Value),
    Error(CanonicalError),
}

/// Structured backend metadata exported alongside one AI response.
/// 随单次 AI 响应一起导出的结构化 backend 元数据。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BackendResponseMetadata {
    pub backend_name: String,
    /// Configured vendor identity, independent of adapter implementation.
    /// 配置中的厂商身份，与 adapter 实现独立。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_name: Option<String>,
    /// Configured API profile, preserved even when several profiles share an adapter.
    /// 配置中的 API profile，即使多个 profile 复用 adapter 也保持不变。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_profile: Option<String>,
    /// Effective backend model for this response when the adapter can determine it.
    /// adapter 能确定时，本次响应实际生效的 backend 模型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Value>,
}

/// Unified AI invocation response, independent of provider wire formats.
/// 统一的 AI 调用响应，独立于厂商的传输格式。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiResponse {
    pub version: u32,
    pub request_id: String,
    pub operation: Operation,
    pub backend: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_meta: Option<BackendResponseMetadata>,
    pub result: ResultPayload,
    pub raw: Option<Vec<u8>>,
}
