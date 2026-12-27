use std::sync::Arc;

use crate::ai_backend_types::{ApiProfile, BackendHosting, BackendOrigin, ProviderName};
#[cfg(test)]
use crate::ai_backend_types::{
    API_PROFILE_INTERNAL_STUB, API_PROFILE_LLAMACPP_LOCAL_HTTP, API_PROFILE_OLLAMA_CHAT_HTTP,
    API_PROFILE_OPENAI_CHAT_HTTP, API_PROFILE_OPENAI_REALTIME_ASR_WS,
    API_PROFILE_QWEN_REALTIME_ASR_WS, BACKEND_PROVIDER_INTERNAL, BACKEND_PROVIDER_LLAMACPP,
    BACKEND_PROVIDER_OLLAMA, BACKEND_PROVIDER_OPENAI,
};
use crate::proto::sms::{
    BackendHosting as ProtoBackendHosting, BackendInfo, BackendOrigin as ProtoBackendOrigin,
    BackendSpec, BackendStatus,
};
use crate::spearlet::ai::credential_resolver::CredentialResolver;
use crate::spearlet::config::{
    AiBackendConfig, AiBackendTypedView, LocalBackendConfigView, RemoteBackendConfigView,
};
use crate::spearlet::execution::ai::backends::asr_openai_http::OpenAiAsrHttpBackend;
use crate::spearlet::execution::ai::backends::asr_qwen_http::QwenAsrHttpBackend;
use crate::spearlet::execution::ai::backends::chat_http::OpenAIChatCompletionBackendAdapter;
use crate::spearlet::execution::ai::backends::ollama_chat::OllamaChatBackendAdapter;
use crate::spearlet::execution::ai::backends::rt_asr_openai_ws::OpenAIRealtimeWsBackendAdapter;
use crate::spearlet::execution::ai::backends::rt_asr_qwen_ws::QwenAsrRealtimeWsBackendAdapter;
use crate::spearlet::execution::ai::backends::stub::StubBackendAdapter;
use crate::spearlet::execution::ai::backends::BackendAdapter;
use crate::spearlet::execution::ai::ir::Operation;
use crate::spearlet::execution::ai::router::capabilities::Capabilities;
use crate::spearlet::execution::ai::router::registry::{BackendInstance, Hosting};

#[derive(Debug, Clone)]
pub struct BackendSpecParts {
    pub name: String,
    pub api_profile: String,
    pub operations: Vec<String>,
    pub features: Vec<String>,
    pub transports: Vec<String>,
    pub weight: u32,
    pub priority: i32,
    pub base_url: String,
    pub provider_name: Option<String>,
    pub model: Option<String>,
    pub hosting: Hosting,
    pub credential_ref: Option<String>,
    pub origin: ProtoBackendOrigin,
    pub deployment_id: Option<String>,
}

pub fn parse_origin(v: Option<&str>) -> ProtoBackendOrigin {
    // Invalid raw config stays unspecified for reporting, never masquerading as static config.
    // 非法原始配置以 unspecified 上报，绝不伪装成静态配置来源。
    BackendOrigin::parse_optional(v)
        .map(BackendOrigin::to_proto_enum)
        .unwrap_or(ProtoBackendOrigin::Unspecified)
}

pub fn parse_hosting(s: &str) -> Hosting {
    match BackendHosting::parse(s) {
        Ok(BackendHosting::Local) => Hosting::Local,
        Ok(BackendHosting::Remote) => Hosting::Remote,
        Err(_) => Hosting::Unknown,
    }
}

pub fn resolve_hosting(override_value: Option<&str>) -> Hosting {
    if let Some(v) = override_value.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let parsed = parse_hosting(v);
        if parsed != Hosting::Unknown {
            return parsed;
        }
    }
    Hosting::Unknown
}

pub fn hosting_to_proto(h: Hosting) -> i32 {
    match h {
        Hosting::Local => ProtoBackendHosting::NodeLocal as i32,
        Hosting::Remote => ProtoBackendHosting::Remote as i32,
        Hosting::Unknown => ProtoBackendHosting::Unspecified as i32,
    }
}

pub fn hosting_from_proto(v: i32) -> Hosting {
    match v {
        x if x == ProtoBackendHosting::NodeLocal as i32 => Hosting::Local,
        x if x == ProtoBackendHosting::Remote as i32 => Hosting::Remote,
        _ => Hosting::Unknown,
    }
}

fn normalized_optional(v: Option<&str>) -> String {
    v.map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_default()
}

fn optional_string(v: &str) -> Option<String> {
    let trimmed = v.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Render a stable hosting label for verification errors.
/// 为校验错误渲染稳定的 hosting 文案。
fn hosting_label(hosting: Hosting) -> &'static str {
    match hosting {
        Hosting::Local => "local",
        Hosting::Remote => "remote",
        Hosting::Unknown => "unknown",
    }
}

/// Validate the provider identity of one runtime spec.
/// 校验单个运行时 spec 的厂商身份。
fn resolve_provider_name_for_runtime(spec: &BackendSpec) -> Result<String, String> {
    ProviderName::parse(&spec.provider_name).map(|provider_name| provider_name.as_str().to_string())
}

/// Verify that one runtime spec is internally consistent before assembly or reporting.
/// 在组装或上报前校验运行时 spec 的内部一致性。
pub fn verify_backend_spec_for_runtime(spec: &BackendSpec) -> Result<(), String> {
    if spec.name.trim().is_empty() {
        return Err("backend name is required".to_string());
    }

    let api_profile = ApiProfile::parse(&spec.api_profile);
    if matches!(api_profile, ApiProfile::Unknown(_)) {
        return Err(format!(
            "unsupported api_profile '{}'",
            spec.api_profile.trim()
        ));
    }

    let hosting = hosting_from_proto(spec.hosting);
    if hosting == Hosting::Unknown {
        return Err("backend hosting must be local or remote".to_string());
    }
    match api_profile.allowed_hosting() {
        crate::ai_backend_types::AllowedHosting::LocalOnly if hosting != Hosting::Local => {
            return Err(format!(
                "api_profile '{}' does not support {} hosting",
                api_profile.as_str(),
                hosting_label(hosting)
            ));
        }
        crate::ai_backend_types::AllowedHosting::RemoteOnly if hosting != Hosting::Remote => {
            return Err(format!(
                "api_profile '{}' does not support {} hosting",
                api_profile.as_str(),
                hosting_label(hosting)
            ));
        }
        crate::ai_backend_types::AllowedHosting::Any
        | crate::ai_backend_types::AllowedHosting::LocalOnly
        | crate::ai_backend_types::AllowedHosting::RemoteOnly => {}
    }

    let _provider_name = resolve_provider_name_for_runtime(spec)?;
    api_profile.validate_capabilities(&spec.operations, &spec.transports)
}

/// Adapter implementation selected by protocol; several profiles may share one.
/// 按协议选择的 adapter 实现，多个 profile 可以共用同一个实现。
#[derive(Debug, Clone, PartialEq, Eq)]
enum RuntimeAdapterKind {
    /// OpenAI-compatible multipart ASR over HTTP / OpenAI 兼容的 HTTP multipart ASR
    AsrOpenAiHttp,
    /// Qwen native HTTP ASR using Filetrans / 使用 Filetrans 的 Qwen 原生 HTTP ASR
    AsrQwenHttp,
    /// Provider-neutral chat-completions HTTP+JSON adapter.
    /// 与厂商无关的 chat-completions HTTP+JSON 适配器。
    ChatHttp,
    /// OpenAI realtime websocket adapter / OpenAI realtime websocket 适配器
    RtAsrOpenAiWs,
    /// Qwen realtime ASR websocket adapter / Qwen 实时 ASR websocket 适配器
    RtAsrQwenWs,
    /// Ollama chat adapter / Ollama chat 适配器
    OllamaChat,
    /// Internal stub adapter / 内部 stub 适配器
    Stub,
    /// Unsupported API profile / 不支持的 API profile
    Unknown(String),
}

impl RuntimeAdapterKind {
    /// Resolve an adapter implementation from the configured API profile.
    /// 从配置的 API profile 解析 adapter 实现。
    fn from_api_profile(api_profile: &str) -> Self {
        match ApiProfile::parse(api_profile) {
            ApiProfile::ChatHttp
            | ApiProfile::LlamaCpp
            | ApiProfile::Vllm
            | ApiProfile::VllmOpenAiCompatible => Self::ChatHttp,
            ApiProfile::RtAsrOpenAiWs => Self::RtAsrOpenAiWs,
            ApiProfile::RtAsrQwenWs => Self::RtAsrQwenWs,
            ApiProfile::AsrOpenAiHttp => Self::AsrOpenAiHttp,
            ApiProfile::AsrQwenHttp => Self::AsrQwenHttp,
            ApiProfile::OllamaChat => Self::OllamaChat,
            ApiProfile::Stub => Self::Stub,
            other => Self::Unknown(other.as_str().to_string()),
        }
    }

    /// Return the fixed operation set supported by this adapter.
    /// 返回此 adapter 支持的固定 operation 集合。
    fn supported_operations(&self) -> Option<&'static [Operation]> {
        match self {
            Self::ChatHttp | Self::OllamaChat | Self::Stub => Some(&[Operation::ChatCompletions]),
            Self::RtAsrOpenAiWs | Self::RtAsrQwenWs | Self::AsrOpenAiHttp | Self::AsrQwenHttp => {
                Some(&[Operation::SpeechToText])
            }
            Self::Unknown(_) => None,
        }
    }
}

pub fn origin_to_config_value(origin: i32) -> Option<String> {
    Some(
        BackendOrigin::from_proto_i32(origin)
            .map(|origin| origin.as_str().to_string())
            .unwrap_or_else(|_| "unknown".to_string()),
    )
}

pub fn hosting_to_config_value(hosting: i32) -> Option<String> {
    match hosting {
        x if x == ProtoBackendHosting::Remote as i32 => Some("remote".to_string()),
        x if x == ProtoBackendHosting::NodeLocal as i32 => Some("local".to_string()),
        x if x == ProtoBackendHosting::Unspecified as i32 => Some("unknown".to_string()),
        _ => None,
    }
}

/// Build the canonical `BackendSpec` from typed parts.
/// 基于类型化输入构建统一的 `BackendSpec`。
pub fn backend_spec_from_parts(parts: BackendSpecParts) -> BackendSpec {
    // Keep invalid identity visible for diagnostics; never infer a different vendor.
    // 保留无效身份用于诊断，绝不推断成另一厂商。
    let provider_name = normalized_optional(parts.provider_name.as_deref());
    BackendSpec {
        name: parts.name,
        api_profile: ApiProfile::parse(&parts.api_profile).as_str().to_string(),
        operations: parts.operations,
        features: parts.features,
        transports: parts.transports,
        weight: parts.weight,
        priority: parts.priority,
        base_url: parts.base_url,
        provider_name,
        model: normalized_optional(parts.model.as_deref()),
        hosting: hosting_to_proto(parts.hosting),
        credential_ref: normalized_optional(parts.credential_ref.as_deref()),
        origin: parts.origin as i32,
        deployment_id: normalized_optional(parts.deployment_id.as_deref()),
    }
}

/// Apply runtime weight/priority overrides to a backend spec.
/// 将运行时 weight/priority 覆盖项应用到 backend spec。
pub fn apply_runtime_overrides(
    spec: &mut BackendSpec,
    weight_override: Option<i32>,
    priority_override: Option<i32>,
) {
    if let Some(weight_override) = weight_override {
        spec.weight = weight_override.max(0) as u32;
    }
    if let Some(priority_override) = priority_override {
        spec.priority = priority_override;
    }
}

/// Build an available runtime backend info from a canonical spec.
/// 基于规范 spec 构建一个可用状态的运行时 backend info。
pub fn available_backend_info(spec: BackendSpec) -> BackendInfo {
    BackendInfo {
        spec: Some(spec),
        status: BackendStatus::Available as i32,
        status_reason: String::new(),
    }
}

/// Convert config-layer backend definition into the shared `BackendSpec`.
/// 将配置层 backend 定义转换为统一的 `BackendSpec`。
pub fn backend_spec_from_config(b: &AiBackendConfig) -> BackendSpec {
    if let Ok(view) = b.typed_view() {
        return backend_spec_from_typed_config(&view);
    }
    let hosting = resolve_hosting(b.hosting.as_deref());
    let origin = parse_origin(b.origin.as_deref());
    backend_spec_from_parts(BackendSpecParts {
        name: b.name.clone(),
        api_profile: b.api_profile.clone(),
        operations: b.ops.clone(),
        features: b.features.clone(),
        transports: b.transports.clone(),
        weight: b.weight,
        priority: b.priority,
        base_url: b.base_url.clone(),
        provider_name: b.provider_name.clone(),
        model: b.model.clone(),
        hosting,
        credential_ref: b.credential_ref.clone(),
        origin,
        deployment_id: b.deployment_id.clone(),
    })
}

/// Convert typed config view into the shared `BackendSpec`.
/// 将强类型配置视图转换为统一的 `BackendSpec`。
pub fn backend_spec_from_typed_config(view: &AiBackendTypedView) -> BackendSpec {
    match view {
        AiBackendTypedView::Local(local) => backend_spec_from_local_typed_config(local),
        AiBackendTypedView::Remote(remote) => backend_spec_from_remote_typed_config(remote),
    }
}

fn backend_spec_from_local_typed_config(view: &LocalBackendConfigView) -> BackendSpec {
    backend_spec_from_parts(BackendSpecParts {
        name: view.common.name.clone(),
        api_profile: view.common.api_profile.as_str().to_string(),
        operations: view.common.ops.clone(),
        features: view.common.features.clone(),
        transports: view.common.transports.clone(),
        weight: view.common.weight,
        priority: view.common.priority,
        base_url: view.base_url.clone(),
        provider_name: Some(view.common.provider_name.as_str().to_string()),
        model: view.model.clone(),
        hosting: parse_hosting("local"),
        credential_ref: view.credential_ref.clone(),
        origin: view.common.origin.to_proto_enum(),
        deployment_id: view.common.deployment_id.clone(),
    })
}

fn backend_spec_from_remote_typed_config(view: &RemoteBackendConfigView) -> BackendSpec {
    backend_spec_from_parts(BackendSpecParts {
        name: view.common.name.clone(),
        api_profile: view.common.api_profile.as_str().to_string(),
        operations: view.common.ops.clone(),
        features: view.common.features.clone(),
        transports: view.common.transports.clone(),
        weight: view.common.weight,
        priority: view.common.priority,
        base_url: view.base_url.clone(),
        provider_name: Some(view.common.provider_name.as_str().to_string()),
        model: view.model.clone(),
        hosting: parse_hosting("remote"),
        credential_ref: view.credential_ref.clone(),
        origin: view.common.origin.to_proto_enum(),
        deployment_id: view.common.deployment_id.clone(),
    })
}

/// Convert the shared `BackendSpec` into config-layer backend definition.
/// 将统一的 `BackendSpec` 转回配置层 backend 定义。
pub fn ai_backend_config_from_spec(spec: BackendSpec) -> AiBackendConfig {
    AiBackendConfig {
        name: spec.name,
        api_profile: spec.api_profile,
        base_url: spec.base_url,
        hosting: hosting_to_config_value(spec.hosting),
        model: optional_string(&spec.model),
        credential_ref: optional_string(&spec.credential_ref),
        provider_name: optional_string(&spec.provider_name),
        origin: origin_to_config_value(spec.origin),
        deployment_id: optional_string(&spec.deployment_id),
        weight: spec.weight,
        priority: spec.priority,
        ops: spec.operations,
        features: spec.features,
        transports: spec.transports,
    }
}

pub fn parse_operation(s: &str) -> Option<Operation> {
    match s {
        "chat_completions" => Some(Operation::ChatCompletions),
        "embeddings" => Some(Operation::Embeddings),
        "image_generation" => Some(Operation::ImageGeneration),
        "speech_to_text" => Some(Operation::SpeechToText),
        "text_to_speech" => Some(Operation::TextToSpeech),
        _ => None,
    }
}

fn supported_operations_for_profile(api_profile: &str) -> Option<&'static [Operation]> {
    RuntimeAdapterKind::from_api_profile(api_profile).supported_operations()
}

fn api_profile_supports_operation(api_profile: &str, operation: &Operation) -> bool {
    supported_operations_for_profile(api_profile)
        .map(|ops| ops.iter().any(|op| op == operation))
        .unwrap_or(true)
}

pub fn capabilities_from_spec(spec: &BackendSpec) -> Option<Capabilities> {
    let ops = spec
        .operations
        .iter()
        .filter_map(|s| parse_operation(s))
        .collect::<Vec<_>>();
    if ops.is_empty() {
        return None;
    }
    if ops
        .iter()
        .any(|operation| !api_profile_supports_operation(&spec.api_profile, operation))
    {
        tracing::warn!(
            backend = %spec.name,
            api_profile = %spec.api_profile,
            operations = ?spec.operations,
            "backend declares operations that are unsupported for this api_profile"
        );
        return None;
    }
    Some(Capabilities {
        ops,
        features: spec.features.clone(),
        transports: spec.transports.clone(),
    })
}

/// Build a canonical runtime backend instance from `BackendSpec`.
/// 基于 `BackendSpec` 构建统一的运行时 backend instance。
pub fn build_instance_from_spec(
    mut spec: BackendSpec,
    credential_resolver: Option<&CredentialResolver>,
    allow_stub: bool,
) -> Option<BackendInstance> {
    if spec.name.trim().is_empty() {
        return None;
    }
    spec.provider_name = resolve_provider_name_for_runtime(&spec).ok()?;
    verify_backend_spec_for_runtime(&spec).ok()?;
    let hosting = hosting_from_proto(spec.hosting);
    let capabilities = capabilities_from_spec(&spec)?;
    let adapter = build_adapter_from_spec(&spec, credential_resolver, allow_stub)?;
    Some(BackendInstance {
        spec,
        hosting,
        capabilities,
        adapter,
    })
}

/// Build a canonical runtime backend instance from config-layer backend definition.
/// 基于配置层 backend 定义构建统一的运行时 backend instance。
pub fn build_instance_from_config(
    backend: &AiBackendConfig,
    credential_resolver: Option<&CredentialResolver>,
    allow_stub: bool,
) -> Option<BackendInstance> {
    // Reporting can retain malformed input, but runtime assembly requires a valid typed view.
    // 上报可保留非法输入，运行时组装则必须通过强类型视图校验。
    let spec = backend_spec_from_typed_config(&backend.typed_view().ok()?);
    build_instance_from_spec(spec, credential_resolver, allow_stub)
}

/// Build a runtime adapter from the shared `BackendSpec`.
/// 基于统一 `BackendSpec` 构建运行时 adapter。
pub fn build_adapter_from_spec(
    spec: &BackendSpec,
    credential_resolver: Option<&CredentialResolver>,
    allow_stub: bool,
) -> Option<Arc<dyn BackendAdapter>> {
    // Managed declarations become invokable only after an endpoint is materialized.
    // 托管声明只有在 endpoint 物化后才可调用。
    if spec.base_url.trim().is_empty() && ApiProfile::parse(&spec.api_profile) != ApiProfile::Stub {
        return None;
    }
    let cred_ref = if spec.credential_ref.trim().is_empty() {
        None
    } else {
        Some(spec.credential_ref.as_str())
    };
    match RuntimeAdapterKind::from_api_profile(&spec.api_profile) {
        RuntimeAdapterKind::AsrQwenHttp => Some(Arc::new(QwenAsrHttpBackend::from_spec(
            spec,
            credential_resolver,
        ))),
        RuntimeAdapterKind::AsrOpenAiHttp => Some(Arc::new(OpenAiAsrHttpBackend::from_spec(
            spec,
            credential_resolver,
        ))),
        RuntimeAdapterKind::ChatHttp => {
            let mut a = OpenAIChatCompletionBackendAdapter::new(
                spec.name.clone(),
                spec.base_url.clone(),
                cred_ref.map(ToOwned::to_owned),
                credential_resolver.cloned(),
            )
            .with_backend_identity(
                optional_string(&spec.provider_name),
                Some(spec.api_profile.clone()),
            );
            if !spec.model.trim().is_empty() {
                a = a.with_fixed_model(spec.model.clone());
            }
            Some(Arc::new(a))
        }
        RuntimeAdapterKind::RtAsrOpenAiWs => Some(Arc::new(OpenAIRealtimeWsBackendAdapter::new(
            spec.name.clone(),
            spec.base_url.clone(),
            cred_ref.map(ToOwned::to_owned),
            credential_resolver.cloned(),
        ))),
        RuntimeAdapterKind::RtAsrQwenWs => Some(Arc::new(QwenAsrRealtimeWsBackendAdapter::new(
            spec.name.clone(),
            spec.base_url.clone(),
            cred_ref.map(ToOwned::to_owned),
            credential_resolver.cloned(),
        ))),
        RuntimeAdapterKind::OllamaChat => Some(Arc::new(
            OllamaChatBackendAdapter::new(
                spec.name.clone(),
                spec.base_url.clone(),
                if spec.model.trim().is_empty() {
                    None
                } else {
                    Some(spec.model.clone())
                },
            )
            .with_backend_identity(
                optional_string(&spec.provider_name),
                Some(spec.api_profile.clone()),
            ),
        )),
        RuntimeAdapterKind::Stub => {
            if !allow_stub {
                return None;
            }
            Some(Arc::new(
                StubBackendAdapter::new(&spec.name)
                    .with_provider_name(optional_string(&spec.provider_name)),
            ))
        }
        RuntimeAdapterKind::Unknown(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::BackendOrigin as ProtoBackendOrigin;
    use crate::spearlet::config::{
        AiBackendCommonView, AiBackendTypedView, LocalBackendConfigView, RemoteBackendConfigView,
    };

    #[test]
    fn runtime_adapter_selection_classifies_supported_profiles() {
        assert_eq!(
            RuntimeAdapterKind::from_api_profile(API_PROFILE_OPENAI_CHAT_HTTP),
            RuntimeAdapterKind::ChatHttp
        );
        assert_eq!(
            RuntimeAdapterKind::from_api_profile(API_PROFILE_OPENAI_REALTIME_ASR_WS),
            RuntimeAdapterKind::RtAsrOpenAiWs
        );
        assert_eq!(
            RuntimeAdapterKind::from_api_profile(API_PROFILE_QWEN_REALTIME_ASR_WS),
            RuntimeAdapterKind::RtAsrQwenWs
        );
        assert_eq!(
            RuntimeAdapterKind::from_api_profile(API_PROFILE_OLLAMA_CHAT_HTTP),
            RuntimeAdapterKind::OllamaChat
        );
        assert_eq!(
            RuntimeAdapterKind::from_api_profile(API_PROFILE_INTERNAL_STUB),
            RuntimeAdapterKind::Stub
        );
    }

    #[test]
    fn capabilities_from_spec_uses_adapter_selector() {
        let spec = backend_spec_from_parts(BackendSpecParts {
            name: "rt".to_string(),
            api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
            operations: vec!["speech_to_text".to_string()],
            features: vec![],
            transports: vec!["websocket".to_string()],
            weight: 100,
            priority: 0,
            base_url: "https://api.openai.com/v1".to_string(),
            provider_name: None,
            model: None,
            hosting: Hosting::Remote,
            credential_ref: None,
            origin: ProtoBackendOrigin::Sms,
            deployment_id: None,
        });

        let capabilities = capabilities_from_spec(&spec).expect("capabilities should exist");
        assert_eq!(capabilities.ops, vec![Operation::SpeechToText]);
    }

    #[test]
    fn build_instance_from_spec_preserves_explicit_provider_and_hosting() {
        let inst = build_instance_from_spec(
            backend_spec_from_parts(BackendSpecParts {
                name: "rt".to_string(),
                api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
                operations: vec!["speech_to_text".to_string()],
                features: vec![],
                transports: vec!["websocket".to_string()],
                weight: 100,
                priority: 0,
                base_url: "https://api.openai.com/v1".to_string(),
                provider_name: Some("custom-realtime".to_string()),
                model: None,
                hosting: Hosting::Remote,
                credential_ref: None,
                origin: ProtoBackendOrigin::Sms,
                deployment_id: None,
            }),
            None,
            true,
        )
        .expect("backend instance should be built");

        assert_eq!(inst.spec.provider_name, "custom-realtime");
        assert_eq!(inst.hosting, Hosting::Remote);
        assert_eq!(inst.spec.api_profile, API_PROFILE_OPENAI_REALTIME_ASR_WS);
    }

    #[test]
    fn verify_backend_spec_for_runtime_rejects_missing_provider_for_chat_http() {
        let spec = BackendSpec {
            name: "chat-http".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            operations: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
            weight: 100,
            priority: 0,
            base_url: "https://api.example.com/v1".to_string(),
            provider_name: String::new(),
            model: "gpt-4.1".to_string(),
            hosting: ProtoBackendHosting::Remote as i32,
            credential_ref: String::new(),
            origin: ProtoBackendOrigin::Sms as i32,
            deployment_id: String::new(),
        };

        let error = verify_backend_spec_for_runtime(&spec).expect_err("verification should fail");
        assert!(error.contains("provider_name must be"));
    }

    #[test]
    fn verify_backend_spec_accepts_custom_identity_but_rejects_invalid_capabilities() {
        let mut spec = BackendSpec {
            name: "qwen-rt".to_string(),
            api_profile: API_PROFILE_QWEN_REALTIME_ASR_WS.to_string(),
            operations: vec!["speech_to_text".to_string()],
            features: vec![],
            transports: vec!["websocket".to_string()],
            weight: 100,
            priority: 0,
            base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string(),
            provider_name: "my-company-asr-proxy".to_string(),
            model: "qwen3-asr-flash-realtime".to_string(),
            hosting: ProtoBackendHosting::Remote as i32,
            credential_ref: String::new(),
            origin: ProtoBackendOrigin::Sms as i32,
            deployment_id: String::new(),
        };

        verify_backend_spec_for_runtime(&spec).unwrap();
        spec.operations.push("unknown_operation".to_string());
        assert!(verify_backend_spec_for_runtime(&spec)
            .unwrap_err()
            .contains("operations"));
        spec.operations.pop();
        spec.transports = vec!["http".to_string()];
        assert!(verify_backend_spec_for_runtime(&spec)
            .unwrap_err()
            .contains("transports"));
    }

    #[test]
    fn backend_spec_from_parts_preserves_identity_and_profile() {
        let spec = backend_spec_from_parts(BackendSpecParts {
            name: "local-llama".to_string(),
            api_profile: API_PROFILE_LLAMACPP_LOCAL_HTTP.to_string(),
            operations: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
            weight: 100,
            priority: 0,
            base_url: String::new(),
            provider_name: Some(BACKEND_PROVIDER_LLAMACPP.to_string()),
            model: Some("qwen".to_string()),
            hosting: Hosting::Local,
            credential_ref: None,
            origin: ProtoBackendOrigin::StaticConfig,
            deployment_id: None,
        });

        assert_eq!(spec.api_profile, API_PROFILE_LLAMACPP_LOCAL_HTTP);
        assert_eq!(spec.provider_name, BACKEND_PROVIDER_LLAMACPP);
    }

    #[test]
    fn local_profiles_preserve_custom_identity_and_require_materialized_endpoint() {
        for profile in ["llamacpp", "vllm", "vllm_openai_compatible"] {
            let mut spec = BackendSpec {
                name: "custom-local".into(),
                api_profile: profile.into(),
                provider_name: "my-local-runtime".into(),
                model: "model".into(),
                operations: vec!["chat_completions".into()],
                transports: vec!["http".into()],
                hosting: ProtoBackendHosting::NodeLocal as i32,
                ..Default::default()
            };
            assert!(build_instance_from_spec(spec.clone(), None, false).is_none());
            spec.base_url = "http://127.0.0.1:8080/v1".into();
            let instance = build_instance_from_spec(spec, None, false).unwrap();
            assert_eq!(instance.spec.provider_name, "my-local-runtime");
            assert_eq!(instance.spec.api_profile, profile);
            assert_eq!(instance.capabilities.ops, vec![Operation::ChatCompletions]);
        }
    }

    #[test]
    fn parse_origin_and_config_value_use_shared_origin_type() {
        assert_eq!(
            parse_origin(Some("local_controller")),
            ProtoBackendOrigin::LocalController
        );
        assert_eq!(
            origin_to_config_value(ProtoBackendOrigin::Sms as i32),
            Some("sms".to_string())
        );
    }

    #[test]
    fn backend_spec_from_typed_config_supports_local_variant() {
        let spec =
            backend_spec_from_typed_config(&AiBackendTypedView::Local(LocalBackendConfigView {
                common: AiBackendCommonView {
                    name: "ollama-local".to_string(),
                    api_profile: ApiProfile::parse(API_PROFILE_OLLAMA_CHAT_HTTP),
                    provider_name: ProviderName::parse(BACKEND_PROVIDER_OLLAMA).unwrap(),
                    origin: BackendOrigin::LocalController,
                    deployment_id: None,
                    weight: 100,
                    priority: 0,
                    ops: vec!["chat_completions".to_string()],
                    features: vec![],
                    transports: vec!["http".to_string()],
                },
                model: Some("llama3.1:8b".to_string()),
                credential_ref: None,
                base_url: "http://127.0.0.1:11434".to_string(),
            }));

        assert_eq!(spec.api_profile, API_PROFILE_OLLAMA_CHAT_HTTP);
        assert_eq!(spec.provider_name, BACKEND_PROVIDER_OLLAMA);
        assert_eq!(spec.hosting, ProtoBackendHosting::NodeLocal as i32);
    }

    #[test]
    fn backend_spec_from_typed_config_supports_remote_variant() {
        let spec =
            backend_spec_from_typed_config(&AiBackendTypedView::Remote(RemoteBackendConfigView {
                common: AiBackendCommonView {
                    name: "openai-remote".to_string(),
                    api_profile: ApiProfile::parse(API_PROFILE_OPENAI_CHAT_HTTP),
                    provider_name: ProviderName::parse(BACKEND_PROVIDER_OPENAI).unwrap(),
                    origin: BackendOrigin::Sms,
                    deployment_id: Some("deploy-1".to_string()),
                    weight: 100,
                    priority: 0,
                    ops: vec!["chat_completions".to_string()],
                    features: vec![],
                    transports: vec!["http".to_string()],
                },
                model: Some("gpt-4o-mini".to_string()),
                credential_ref: Some("openai-key".to_string()),
                base_url: "https://api.openai.com/v1".to_string(),
            }));

        assert_eq!(spec.api_profile, API_PROFILE_OPENAI_CHAT_HTTP);
        assert_eq!(spec.provider_name, BACKEND_PROVIDER_OPENAI);
        assert_eq!(spec.hosting, ProtoBackendHosting::Remote as i32);
        assert_eq!(spec.credential_ref, "openai-key");
    }

    #[test]
    fn parse_operation_rejects_unimplemented_realtime_voice() {
        assert_eq!(parse_operation("realtime_voice"), None);
    }

    #[test]
    fn build_instance_from_spec_rejects_profile_operation_mismatch() {
        let inst = build_instance_from_spec(
            backend_spec_from_parts(BackendSpecParts {
                name: "rt-invalid".to_string(),
                api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
                operations: vec!["chat_completions".to_string()],
                features: vec![],
                transports: vec!["websocket".to_string()],
                weight: 100,
                priority: 0,
                base_url: "https://api.openai.com/v1".to_string(),
                provider_name: None,
                model: None,
                hosting: Hosting::Remote,
                credential_ref: None,
                origin: ProtoBackendOrigin::Sms,
                deployment_id: None,
            }),
            None,
            true,
        );

        assert!(inst.is_none());
    }

    #[test]
    fn build_adapter_from_spec_respects_stub_adapter_gate() {
        let spec = backend_spec_from_parts(BackendSpecParts {
            name: "stub-backend".to_string(),
            api_profile: API_PROFILE_INTERNAL_STUB.to_string(),
            operations: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["memory".to_string()],
            weight: 100,
            priority: 0,
            base_url: String::new(),
            provider_name: Some(BACKEND_PROVIDER_INTERNAL.to_string()),
            model: None,
            hosting: Hosting::Local,
            credential_ref: None,
            origin: ProtoBackendOrigin::StaticConfig,
            deployment_id: None,
        });

        assert!(build_adapter_from_spec(&spec, None, false).is_none());
        assert!(build_adapter_from_spec(&spec, None, true).is_some());
    }
}
