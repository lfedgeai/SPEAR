//! Shared backend domain values, independent of transport DTOs.
//! 共享 backend 领域取值，与传输 DTO 独立。

pub use crate::ai_backend_lifecycle::{
    BackendDesiredState, BackendHosting, BackendManagementMode, BackendOrigin,
};
/// API profile identifiers shared across runtime, config, and tests.
/// runtime、配置与测试共享的 API profile 标识符。
pub const API_PROFILE_OPENAI_CHAT_HTTP: &str = "chat_http";
pub const API_PROFILE_OPENAI_REALTIME_ASR_WS: &str = "rt_asr_openai_ws";
pub const API_PROFILE_QWEN_REALTIME_ASR_WS: &str = "rt_asr_qwen_ws";
pub const API_PROFILE_OPENAI_ASR_HTTP: &str = "asr_openai_http";
pub const API_PROFILE_QWEN_ASR_HTTP: &str = "asr_qwen_http";
pub const API_PROFILE_OLLAMA_CHAT_HTTP: &str = "ollama_chat";
pub const API_PROFILE_LLAMACPP_LOCAL_HTTP: &str = "llamacpp";
pub const API_PROFILE_VLLM_LOCAL_HTTP: &str = "vllm";
pub const API_PROFILE_VLLM_OPENAI_COMPATIBLE_HTTP: &str = "vllm_openai_compatible";
pub const API_PROFILE_INTERNAL_STUB: &str = "stub";

/// Optional provider presets; these constants are not an admission registry.
/// 可选的厂商预设，这些常量不是准入注册表。
pub const BACKEND_PROVIDER_OPENAI: &str = "openai";
pub const BACKEND_PROVIDER_OLLAMA: &str = "ollama";
pub const BACKEND_PROVIDER_QWEN: &str = "qwen";
pub const BACKEND_PROVIDER_LLAMACPP: &str = "llamacpp";
pub const BACKEND_PROVIDER_VLLM: &str = "vllm";
pub const BACKEND_PROVIDER_INTERNAL: &str = "internal";

/// Open provider identity; protocol support is determined only by the API profile.
/// 开放的厂商身份；协议支持仅由 API profile 决定。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProviderName(String);

impl ProviderName {
    /// Accept a stable lowercase identifier without a vendor registry.
    /// 接受稳定的小写标识符，不依赖厂商注册表。
    pub fn parse(value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.is_empty()
            || !value.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'-' | b'_' | b'.')
            })
            || !value.as_bytes()[0].is_ascii_alphanumeric()
        {
            return Err("provider_name must be a non-empty lowercase identifier (a-z, 0-9, -, _, .), starting with a letter or digit".to_string());
        }
        Ok(Self(value.to_string()))
    }

    /// Preserve the configured identity through serialization and reporting.
    /// 在序列化和上报时保留配置中的身份。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Implemented API profiles and protocol constraints.
/// 已实现的 API profile 及协议约束。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ApiProfile {
    /// Provider-neutral chat-completions HTTP+JSON adapter family.
    /// Provider-neutral chat-completions HTTP+JSON 适配器家族。
    ChatHttp,
    /// Multipart file transcription / Multipart 文件转写
    AsrOpenAiHttp,
    /// Temporary upload and asynchronous Filetrans / 临时上传与异步 Filetrans
    AsrQwenHttp,
    /// OpenAI-style realtime speech-to-text websocket adapter family.
    /// OpenAI 风格实时语音识别 websocket 适配器家族。
    RtAsrOpenAiWs,
    /// Qwen realtime speech-to-text websocket adapter family.
    /// Qwen 实时语音识别 websocket 适配器家族。
    RtAsrQwenWs,
    /// Ollama chat backend / Ollama chat backend
    OllamaChat,
    /// Local llama.cpp backend / 本地 llama.cpp backend
    LlamaCpp,
    /// Local vLLM backend / 本地 vLLM backend
    Vllm,
    /// Local vLLM OpenAI-compatible backend / 本地 vLLM OpenAI-compatible backend
    VllmOpenAiCompatible,
    /// Internal stub backend / 内部 stub backend
    Stub,
    /// Unknown or unsupported value / 未知或不支持的取值
    Unknown(String),
}

impl ApiProfile {
    /// Parse one API profile from a raw string boundary value.
    /// 从边界层原始字符串解析 API profile。
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            API_PROFILE_OPENAI_CHAT_HTTP => Self::ChatHttp,
            API_PROFILE_OPENAI_ASR_HTTP => Self::AsrOpenAiHttp,
            API_PROFILE_QWEN_ASR_HTTP => Self::AsrQwenHttp,
            API_PROFILE_OPENAI_REALTIME_ASR_WS => Self::RtAsrOpenAiWs,
            API_PROFILE_QWEN_REALTIME_ASR_WS => Self::RtAsrQwenWs,
            API_PROFILE_OLLAMA_CHAT_HTTP => Self::OllamaChat,
            API_PROFILE_LLAMACPP_LOCAL_HTTP => Self::LlamaCpp,
            API_PROFILE_VLLM_LOCAL_HTTP => Self::Vllm,
            API_PROFILE_VLLM_OPENAI_COMPATIBLE_HTTP => Self::VllmOpenAiCompatible,
            API_PROFILE_INTERNAL_STUB => Self::Stub,
            other => Self::Unknown(other.to_string()),
        }
    }

    /// Return the canonical string form for stable serialization.
    /// 返回稳定序列化使用的规范字符串形式。
    pub fn as_str(&self) -> &str {
        match self {
            Self::ChatHttp => API_PROFILE_OPENAI_CHAT_HTTP,
            Self::AsrOpenAiHttp => API_PROFILE_OPENAI_ASR_HTTP,
            Self::AsrQwenHttp => API_PROFILE_QWEN_ASR_HTTP,
            Self::RtAsrOpenAiWs => API_PROFILE_OPENAI_REALTIME_ASR_WS,
            Self::RtAsrQwenWs => API_PROFILE_QWEN_REALTIME_ASR_WS,
            Self::OllamaChat => API_PROFILE_OLLAMA_CHAT_HTTP,
            Self::LlamaCpp => API_PROFILE_LLAMACPP_LOCAL_HTTP,
            Self::Vllm => API_PROFILE_VLLM_LOCAL_HTTP,
            Self::VllmOpenAiCompatible => API_PROFILE_VLLM_OPENAI_COMPATIBLE_HTTP,
            Self::Stub => API_PROFILE_INTERNAL_STUB,
            Self::Unknown(value) => value.as_str(),
        }
    }

    /// Return the allowed hosting family for one API profile.
    /// 返回一个 API profile 允许的 hosting 家族。
    pub fn allowed_hosting(&self) -> AllowedHosting {
        match self {
            Self::LlamaCpp | Self::Vllm | Self::VllmOpenAiCompatible => AllowedHosting::LocalOnly,
            Self::ChatHttp
            | Self::RtAsrOpenAiWs
            | Self::RtAsrQwenWs
            | Self::AsrOpenAiHttp
            | Self::AsrQwenHttp => AllowedHosting::RemoteOnly,
            Self::OllamaChat => AllowedHosting::Any,
            Self::Stub | Self::Unknown(_) => AllowedHosting::Any,
        }
    }

    /// Check whether this API profile supports local-model preflight.
    /// 检查该 API profile 是否支持 local-model preflight。
    pub fn supports_local_model_preflight(&self) -> bool {
        match self {
            Self::LlamaCpp => true,
            _ => false,
        }
    }

    /// Whether a protocol-specific remote probe is implemented.
    /// 是否已实现该协议专属的远端探测。
    pub fn supports_remote_preflight(&self) -> bool {
        matches!(
            self,
            Self::ChatHttp
                | Self::OllamaChat
                | Self::RtAsrOpenAiWs
                | Self::RtAsrQwenWs
                | Self::AsrOpenAiHttp
                | Self::AsrQwenHttp
        )
    }

    /// Validate every declared capability; unknown values must not disappear.
    /// 校验每个声明的能力，未知取值不得被静默丢弃。
    pub fn validate_capabilities(
        &self,
        operations: &[String],
        transports: &[String],
    ) -> Result<(), String> {
        let (operation, transports_allowed): (&str, &[&str]) = match self {
            Self::RtAsrOpenAiWs | Self::RtAsrQwenWs => ("speech_to_text", &["websocket"]),
            Self::AsrOpenAiHttp | Self::AsrQwenHttp => ("speech_to_text", &["http"]),
            Self::ChatHttp
            | Self::OllamaChat
            | Self::LlamaCpp
            | Self::Vllm
            | Self::VllmOpenAiCompatible => ("chat_completions", &["http"]),
            Self::Stub => ("chat_completions", &["memory", "http"]),
            Self::Unknown(value) => return Err(format!("unsupported api_profile '{value}'")),
        };
        if operations.is_empty() || operations.iter().any(|value| value != operation) {
            return Err(format!(
                "api_profile '{}' requires operations [{}]; received {:?}",
                self.as_str(),
                operation,
                operations
            ));
        }
        if transports.is_empty()
            || transports
                .iter()
                .any(|value| !transports_allowed.contains(&value.as_str()))
        {
            return Err(format!(
                "api_profile '{}' requires transports {:?}; received {:?}",
                self.as_str(),
                transports_allowed,
                transports
            ));
        }
        Ok(())
    }
}

/// Hosting modes supported by one API profile.
/// 单个 API profile 支持的托管方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AllowedHosting {
    /// Only local hosting is valid / 仅允许 local hosting
    LocalOnly,
    /// Only remote hosting is valid / 仅允许 remote hosting
    RemoteOnly,
    /// Both hosting kinds are acceptable / 两种 hosting 都可接受
    Any,
}

#[cfg(test)]
mod tests {
    use super::{
        AllowedHosting, ApiProfile, ProviderName, API_PROFILE_LLAMACPP_LOCAL_HTTP,
        API_PROFILE_OLLAMA_CHAT_HTTP, API_PROFILE_OPENAI_REALTIME_ASR_WS,
    };

    #[test]
    fn profile_exposes_hosting_constraint() {
        let profile = ApiProfile::parse(API_PROFILE_OPENAI_REALTIME_ASR_WS);
        assert_eq!(profile.allowed_hosting(), AllowedHosting::RemoteOnly);
    }

    #[test]
    fn ollama_profile_allows_both_local_and_remote_hosting() {
        let profile = ApiProfile::parse(API_PROFILE_OLLAMA_CHAT_HTTP);
        assert_eq!(profile.allowed_hosting(), AllowedHosting::Any);
    }

    #[test]
    fn profile_parses_llamacpp_value() {
        let profile = ApiProfile::parse(API_PROFILE_LLAMACPP_LOCAL_HTTP);
        assert_eq!(profile.as_str(), API_PROFILE_LLAMACPP_LOCAL_HTTP);
        assert!(profile.supports_local_model_preflight());
    }

    #[test]
    fn provider_identity_is_open_and_preserved() {
        for name in ["openai", "qwen", "my-company-asr-proxy", "tenant_42.api"] {
            assert_eq!(ProviderName::parse(name).unwrap().as_str(), name);
        }
    }

    #[test]
    fn provider_identity_rejects_invalid_names() {
        for name in [
            "",
            " ",
            "OpenAI",
            "my provider",
            "../vendor",
            "-vendor",
            "厂商",
        ] {
            assert!(ProviderName::parse(name).is_err(), "{name}");
        }
    }

    #[test]
    fn legacy_kind_aliases_are_rejected() {
        assert!(matches!(
            ApiProfile::parse("openai_chat_completion"),
            ApiProfile::Unknown(_)
        ));
        assert!(matches!(
            ApiProfile::parse("openai_realtime_ws"),
            ApiProfile::Unknown(_)
        ));
        assert!(matches!(
            ApiProfile::parse("qwen_asr_realtime_ws"),
            ApiProfile::Unknown(_)
        ));
        assert!(matches!(
            ApiProfile::parse("vllm-openai"),
            ApiProfile::Unknown(_)
        ));
    }
}
