//! Typed local and remote write mapping / 本地与远端配置的写入映射。
use super::requests::*;
use crate::ai_backend_types::{
    ApiProfile, BackendDesiredState, BackendHosting, BackendManagementMode, ProviderName,
};
use serde_json::{json, Map, Value};
mod probe;
pub(super) use probe::Probe;
use probe::SpearletLocalModelPreflightRequest;

/// Typed llama.cpp metadata accepted at the admin write boundary.
/// 管理端写入边界接受的强类型 llama.cpp metadata。
#[derive(Debug, Clone, PartialEq, Eq)]
struct LlamaCppAdminMetadataInput {
    model_url: Option<String>,
    model_path: Option<String>,
    skip_download: Option<bool>,
    download_timeout_s: Option<u64>,
    server_mode: Option<String>,
    server_cmd: Option<String>,
    server_cmd_args: Option<String>,
    threads: Option<String>,
    ctx_size: Option<String>,
    ready_probe: Option<String>,
    start_timeout_s: Option<u64>,
}

/// Typed vLLM metadata accepted at the admin write boundary.
/// 管理端写入边界接受的强类型 vLLM metadata。
#[derive(Debug, Clone, PartialEq, Eq)]
struct VllmAdminMetadataInput {
    mode: Option<String>,
    managed_externally: Option<bool>,
}

/// Typed local/remote write view derived from the admin backend write body.
/// 从管理端 backend 写入体派生出的 local/remote 强类型写入视图。
#[derive(Debug, Clone)]
enum AiBackendWriteTypedView {
    Local(LocalAiBackendWriteView),
    Remote(RemoteAiBackendWriteView),
}

/// Typed local backend write view.
/// 强类型 local backend 写入视图。
#[derive(Debug, Clone)]
struct LocalAiBackendWriteView {
    body: AiBackendWriteBody,
    api_profile: ApiProfile,
    provider_name: ProviderName,
}

/// Typed remote backend write view.
/// 强类型 remote backend 写入视图。
#[derive(Debug, Clone)]
struct RemoteAiBackendWriteView {
    body: AiBackendWriteBody,
    api_profile: ApiProfile,
    provider_name: ProviderName,
}

/// Runtime-specific local backend write view.
/// runtime-specific 的 local backend 写入视图。
#[derive(Debug, Clone)]
enum LocalAiBackendRuntimeWriteView<'a> {
    Ollama(&'a LocalAiBackendWriteView),
    LlamaCpp(LlamaCppLocalAiBackendWriteView<'a>),
    Vllm(VllmLocalAiBackendWriteView<'a>),
    Internal(&'a LocalAiBackendWriteView),
}

/// Local llama.cpp write view with parsed runtime-specific metadata.
/// 带有 runtime-specific metadata 的 local llama.cpp 写入视图。
#[derive(Debug, Clone)]
struct LlamaCppLocalAiBackendWriteView<'a> {
    local: &'a LocalAiBackendWriteView,
    metadata: LlamaCppAdminMetadataInput,
}

/// Local vLLM write view with parsed runtime-specific metadata.
/// 带有 runtime-specific metadata 的 local vLLM 写入视图。
#[derive(Debug, Clone)]
struct VllmLocalAiBackendWriteView<'a> {
    local: &'a LocalAiBackendWriteView,
    metadata: VllmAdminMetadataInput,
}

/// Resolved write-time backend spec used by create/update/preflight.
/// create/update/preflight 共享的写入时 backend 规范视图。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedAdminWriteSpec {
    base_url: Option<String>,
    credential_ref: Option<String>,
    operations: Vec<String>,
    features: Vec<String>,
    transports: Vec<String>,
}

pub(super) fn ai_backend_proto_from_body(
    body: AiBackendWriteBody,
    backend_id: String,
) -> Result<crate::proto::sms::AiBackendRecord, String> {
    if body.display_name.trim().is_empty() {
        return Err("display_name is required".to_string());
    }
    if body.provider_name.trim().is_empty() {
        return Err("provider_name is required".to_string());
    }
    if body.model.trim().is_empty() {
        return Err("model is required".to_string());
    }
    if body.api_profile.trim().is_empty() {
        return Err("api_profile is required".to_string());
    }
    // Parse the identity once; domain construction does not roundtrip through protobuf.
    // 身份只解析一次，构建领域模型时不再绕经 protobuf。
    let typed = AiBackendWriteTypedView::parse(body)?;
    let (body, api_profile, provider_name, hosting) = typed.parts();
    let resolved_spec = typed.resolved_spec()?;
    if resolved_spec.operations.is_empty() {
        return Err("spec.operations is required".to_string());
    }
    let management_mode = match body.management_mode.as_deref() {
        Some(value) => BackendManagementMode::parse(value)?,
        None => BackendManagementMode::default_for_hosting(hosting),
    };
    let desired_state = match body.desired_state.as_deref() {
        Some(value) => BackendDesiredState::parse(value)?,
        None => BackendDesiredState::Enabled,
    };
    let credential_ref = resolved_spec.credential_ref.clone();
    let normalized_metadata = typed.normalized_metadata()?;

    let record = crate::sms::ai_backends::model::AiBackendRecordModel {
        backend_id,
        display_name: body.display_name.trim().to_string(),
        provider_name: provider_name.as_str().to_string(),
        model: body.model.trim().to_string(),
        hosting,
        api_profile: api_profile.as_str().to_string(),
        desired_state,
        management_mode,
        credential_ref: credential_ref.clone(),
        spec: crate::sms::ai_backends::model::AiBackendSpecModel {
            name: String::new(),
            api_profile: api_profile.as_str().to_string(),
            operations: resolved_spec.operations,
            features: resolved_spec.features,
            transports: resolved_spec.transports,
            weight: body.spec.weight.unwrap_or(100),
            priority: body.spec.priority.unwrap_or(0),
            base_url: resolved_spec.base_url.unwrap_or_default(),
            provider_name: provider_name.as_str().to_string(),
            model: body.model.trim().to_string(),
            credential_ref: credential_ref.unwrap_or_default(),
            origin: 0,
            deployment_id: String::new(),
        },
        labels: body
            .labels
            .clone()
            .unwrap_or_default()
            .into_iter()
            .collect(),
        metadata: normalized_metadata,
        generation: 0,
        created_at_ms: 0,
        updated_at_ms: 0,
    };
    Ok(crate::sms::ai_backends::proto_conv::proto_backend_from_domain(&record))
}

impl AiBackendWriteTypedView {
    /// Parse one admin write body into a typed local/remote write view.
    /// 将管理端写入体解析成强类型 local/remote 写入视图。
    fn parse(mut body: AiBackendWriteBody) -> Result<Self, String> {
        let hosting = BackendHosting::parse(&body.hosting)?;
        let api_profile = ApiProfile::parse(&body.api_profile);
        let provider_name = ProviderName::parse(&body.provider_name)?;
        if matches!(api_profile, ApiProfile::Unknown(_)) {
            return Err(format!("unsupported api_profile '{}'", body.api_profile));
        }
        if body.metadata.is_none() {
            body.metadata = Some(json!({}));
        }
        // Typed views may only expose object-shaped metadata.
        // 强类型视图只允许对象形态的 metadata。
        if !body.metadata.as_ref().is_some_and(Value::is_object) {
            return Err("metadata must be a JSON object".to_string());
        }
        match hosting {
            BackendHosting::Local => Ok(Self::Local(LocalAiBackendWriteView {
                body,
                api_profile,
                provider_name,
            })),
            BackendHosting::Remote => Ok(Self::Remote(RemoteAiBackendWriteView {
                body,
                api_profile,
                provider_name,
            })),
        }
    }

    /// Borrow already-validated identity and the original DTO.
    /// 借用已校验的身份与原始 DTO。
    fn parts(
        &self,
    ) -> (
        &AiBackendWriteBody,
        &ApiProfile,
        &ProviderName,
        BackendHosting,
    ) {
        match self {
            Self::Local(view) => (
                &view.body,
                &view.api_profile,
                &view.provider_name,
                BackendHosting::Local,
            ),
            Self::Remote(view) => (
                &view.body,
                &view.api_profile,
                &view.provider_name,
                BackendHosting::Remote,
            ),
        }
    }

    /// Render one stable normalized metadata JSON shape.
    /// 渲染稳定的规范化 metadata JSON 形态。
    fn normalized_metadata(&self) -> Result<Value, String> {
        match self {
            Self::Local(local) => local.normalized_metadata(),
            Self::Remote(remote) => Ok(remote.metadata_object().clone().into()),
        }
    }

    /// Resolve the effective write-time spec after applying runtime-specific input views.
    /// 应用 runtime-specific 输入视图后，解析有效的写入时 spec。
    fn resolved_spec(&self) -> Result<ResolvedAdminWriteSpec, String> {
        match self {
            Self::Local(local) => Ok(local.default_resolved_spec()),
            Self::Remote(remote) => remote.resolved_spec(),
        }
    }
}

impl LocalAiBackendWriteView {
    /// Resolve the local execution spec from the shared top-level fields.
    /// 从共享的顶层字段解析本地执行规格。
    fn default_resolved_spec(&self) -> ResolvedAdminWriteSpec {
        ResolvedAdminWriteSpec {
            base_url: trim_to_option(self.body.spec.base_url.clone()),
            credential_ref: trim_to_option(self.body.credential_ref.clone()),
            operations: self.body.spec.operations.clone(),
            features: self.body.spec.features.clone().unwrap_or_default(),
            transports: self
                .body
                .spec
                .transports
                .clone()
                .unwrap_or_else(|| vec!["http".to_string()]),
        }
    }

    /// Return the runtime-specific local request body when present.
    /// 返回存在时的 runtime-specific local 请求体。
    fn local_runtime_body(&self) -> Option<&AiBackendLocalRuntimeWriteBody> {
        self.body.local.as_ref()
    }

    /// Reject duplicated legacy metadata keys once structured local input is present.
    /// 当结构化 local 输入存在时，拒绝重复出现的 legacy metadata 字段。
    fn ensure_no_legacy_metadata_overlap(
        &self,
        keys: &[&str],
        provider_label: &str,
    ) -> Result<(), String> {
        let duplicates = keys
            .iter()
            .copied()
            .filter(|key| self.metadata_object().contains_key(*key))
            .collect::<Vec<_>>();
        if duplicates.is_empty() {
            return Ok(());
        }
        Err(format!(
            "local {provider_label} structured input cannot be combined with metadata keys: {}",
            duplicates.join(", ")
        ))
    }

    /// Select local runtime configuration by protocol, independently of provider identity.
    /// 按协议选择本地运行时配置，与厂商身份无关。
    fn runtime_view(&self) -> Result<LocalAiBackendRuntimeWriteView<'_>, String> {
        match self.api_profile {
            ApiProfile::OllamaChat => {
                if matches!(
                    self.local_runtime_body(),
                    Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(_))
                        | Some(AiBackendLocalRuntimeWriteBody::Vllm(_))
                        | Some(AiBackendLocalRuntimeWriteBody::Internal)
                ) {
                    return Err(
                        "local.runtime must be ollama for api_profile ollama_chat".to_string()
                    );
                }
                Ok(LocalAiBackendRuntimeWriteView::Ollama(self))
            }
            ApiProfile::LlamaCpp => Ok(LocalAiBackendRuntimeWriteView::LlamaCpp(
                LlamaCppLocalAiBackendWriteView {
                    local: self,
                    metadata: match self.local_runtime_body() {
                        Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(body)) => {
                            self.ensure_no_legacy_metadata_overlap(
                                &[
                                    "model_url",
                                    "model_path",
                                    "skip_download",
                                    "download_timeout_s",
                                    "server_mode",
                                    "server_cmd",
                                    "server_cmd_args",
                                    "threads",
                                    "ctx_size",
                                    "ready_probe",
                                    "start_timeout_s",
                                ],
                                "llamacpp",
                            )?;
                            LlamaCppAdminMetadataInput::from_local_write_body(body)?
                        }
                        Some(_) => {
                            return Err("local.runtime must be llamacpp for api_profile llamacpp"
                                .to_string())
                        }
                        None => return Err(
                            "local.runtime and local.config are required for api_profile llamacpp"
                                .to_string(),
                        ),
                    },
                },
            )),
            ApiProfile::Vllm | ApiProfile::VllmOpenAiCompatible => Ok(
                LocalAiBackendRuntimeWriteView::Vllm(VllmLocalAiBackendWriteView {
                    local: self,
                    metadata: match self.local_runtime_body() {
                        Some(AiBackendLocalRuntimeWriteBody::Vllm(body)) => {
                            self.ensure_no_legacy_metadata_overlap(
                                &["mode", "managed_externally"],
                                "vllm",
                            )?;
                            VllmAdminMetadataInput::from_local_write_body(body)?
                        }
                        Some(_) => {
                            return Err("local.runtime must be vllm for the selected api_profile"
                                .to_string())
                        }
                        None => {
                            return Err(
                                "local.runtime and local.config are required for api_profile vllm"
                                    .to_string(),
                            )
                        }
                    },
                }),
            ),
            ApiProfile::Stub => {
                if matches!(
                    self.local_runtime_body(),
                    Some(AiBackendLocalRuntimeWriteBody::LlamaCpp(_))
                        | Some(AiBackendLocalRuntimeWriteBody::Vllm(_))
                        | Some(AiBackendLocalRuntimeWriteBody::Ollama)
                ) {
                    return Err("local.runtime must be internal for api_profile stub".to_string());
                }
                Ok(LocalAiBackendRuntimeWriteView::Internal(self))
            }
            _ => Err(format!(
                "api_profile '{}' does not support local hosting",
                self.api_profile.as_str()
            )),
        }
    }

    /// Return the write-body metadata object for local providers.
    /// 返回 local provider 使用的写入体 metadata 对象。
    fn metadata_object(&self) -> &Map<String, Value> {
        self.body
            .metadata
            .as_ref()
            .and_then(|value| value.as_object())
            .expect("typed write view should always carry object metadata")
    }

    /// Render one normalized local metadata JSON shape.
    /// 渲染规范化后的 local metadata JSON 形态。
    fn normalized_metadata(&self) -> Result<Value, String> {
        match self.runtime_view()? {
            LocalAiBackendRuntimeWriteView::LlamaCpp(llamacpp) => {
                Ok(llamacpp.normalized_metadata())
            }
            LocalAiBackendRuntimeWriteView::Vllm(vllm) => Ok(vllm.normalized_metadata()),
            LocalAiBackendRuntimeWriteView::Ollama(local)
            | LocalAiBackendRuntimeWriteView::Internal(local) => {
                Ok(local.metadata_object().clone().into())
            }
        }
    }
}

impl RemoteAiBackendWriteView {
    /// Reject duplicated legacy top-level fields once structured remote input is present.
    /// 当结构化 remote 输入存在时，拒绝重复出现的 legacy 顶层字段。
    fn ensure_no_legacy_remote_overlap(&self, provider_label: &str) -> Result<(), String> {
        let mut duplicates = Vec::new();
        if trim_to_option(self.body.spec.base_url.clone()).is_some() {
            duplicates.push("spec.base_url");
        }
        if trim_to_option(self.body.credential_ref.clone()).is_some() {
            duplicates.push("credential_ref");
        }
        if !self.body.spec.operations.is_empty() {
            duplicates.push("spec.operations");
        }
        if self
            .body
            .spec
            .features
            .as_ref()
            .is_some_and(|features| !features.is_empty())
        {
            duplicates.push("spec.features");
        }
        if self
            .body
            .spec
            .transports
            .as_ref()
            .is_some_and(|transports| !transports.is_empty())
        {
            duplicates.push("spec.transports");
        }
        if duplicates.is_empty() {
            return Ok(());
        }
        Err(format!(
            "remote {provider_label} structured input cannot be combined with legacy fields: {}",
            duplicates.join(", ")
        ))
    }

    /// Return the write-body metadata object for remote providers.
    /// 返回 remote provider 使用的写入体 metadata 对象。
    fn metadata_object(&self) -> &Map<String, Value> {
        self.body
            .metadata
            .as_ref()
            .and_then(|value| value.as_object())
            .expect("typed write view should always carry object metadata")
    }

    /// Resolve one endpoint configuration without brand-specific branches or fallback.
    /// 解析统一 endpoint 配置，不使用厂商分支或旧字段兜底。
    fn resolved_spec(&self) -> Result<ResolvedAdminWriteSpec, String> {
        let config = &self
            .body
            .remote
            .as_ref()
            .ok_or_else(|| "remote.config is required".to_string())?
            .config;
        self.ensure_no_legacy_remote_overlap(self.provider_name.as_str())?;
        if self.api_profile.allowed_hosting() == crate::ai_backend_types::AllowedHosting::LocalOnly
        {
            return Err(format!(
                "api_profile '{}' does not support remote hosting",
                self.api_profile.as_str()
            ));
        }
        let spec = ResolvedAdminWriteSpec {
            base_url: trim_to_option(config.base_url.clone()),
            credential_ref: trim_to_option(config.credential_ref.clone()),
            operations: config.operations.clone().unwrap_or_default(),
            features: config.features.clone().unwrap_or_default(),
            transports: config.transports.clone().unwrap_or_default(),
        };
        self.api_profile
            .validate_capabilities(&spec.operations, &spec.transports)?;
        Ok(spec)
    }
}

impl<'a> LlamaCppLocalAiBackendWriteView<'a> {
    /// Render one normalized llama.cpp metadata JSON shape.
    /// 渲染规范化后的 llama.cpp metadata JSON 形态。
    fn normalized_metadata(&self) -> Value {
        let mut normalized = self.local.metadata_object().clone();
        self.metadata.apply_normalized(&mut normalized);
        Value::Object(normalized)
    }

    /// Build the node-side local-model preflight request.
    /// 构建节点侧 local-model preflight 请求。
    fn to_preflight_request(&self) -> SpearletLocalModelPreflightRequest {
        SpearletLocalModelPreflightRequest {
            runtime: "llamacpp".to_string(),
            model: self.local.body.model.trim().to_string(),
            model_url: self.metadata.model_url.clone(),
            model_path: self.metadata.model_path.clone(),
            skip_download: self.metadata.skip_download,
            download_timeout_s: self.metadata.download_timeout_s,
        }
    }
}

impl<'a> VllmLocalAiBackendWriteView<'a> {
    /// Render one normalized vLLM metadata JSON shape.
    /// 渲染规范化后的 vLLM metadata JSON 形态。
    fn normalized_metadata(&self) -> Value {
        let mut normalized = self.local.metadata_object().clone();
        self.metadata.apply_normalized(&mut normalized);
        Value::Object(normalized)
    }
}

impl LlamaCppAdminMetadataInput {
    /// Parse typed llama.cpp metadata from one structured local write body.
    /// 从结构化 local 写入体解析强类型 llama.cpp metadata。
    fn from_local_write_body(body: &AiBackendLlamaCppLocalWriteBody) -> Result<Self, String> {
        let server_mode =
            trim_to_option(body.server_mode.clone()).map(|value| value.to_ascii_lowercase());
        let ready_probe =
            trim_to_option(body.ready_probe.clone()).map(|value| value.to_ascii_lowercase());
        let input = Self {
            model_url: trim_to_option(body.model_url.clone()),
            model_path: trim_to_option(body.model_path.clone()),
            skip_download: body.skip_download,
            download_timeout_s: body.download_timeout_s,
            server_mode: server_mode.clone(),
            server_cmd: trim_to_option(body.server_cmd.clone()),
            server_cmd_args: trim_to_option(body.server_cmd_args.clone()),
            threads: body.threads.map(|value| value.to_string()),
            ctx_size: body.ctx_size.map(|value| value.to_string()),
            ready_probe,
            start_timeout_s: body.start_timeout_s,
        };
        if matches!(server_mode.as_deref(), Some("raw")) && input.server_cmd_args.is_none() {
            return Err("llamacpp metadata server_mode=raw requires server_cmd_args".to_string());
        }
        Ok(input)
    }

    /// Apply the normalized llama.cpp metadata rendering to one JSON object.
    /// 将规范化后的 llama.cpp metadata 渲染回 JSON 对象。
    fn apply_normalized(&self, metadata: &mut Map<String, Value>) {
        set_optional_string(metadata, "model_url", self.model_url.clone());
        set_optional_string(metadata, "model_path", self.model_path.clone());
        set_optional_bool_string(metadata, "skip_download", self.skip_download);
        set_optional_u64_string(metadata, "download_timeout_s", self.download_timeout_s);
        set_optional_string(metadata, "server_mode", self.server_mode.clone());
        set_optional_string(metadata, "server_cmd", self.server_cmd.clone());
        set_optional_string(metadata, "server_cmd_args", self.server_cmd_args.clone());
        set_optional_string(metadata, "threads", self.threads.clone());
        set_optional_string(metadata, "ctx_size", self.ctx_size.clone());
        set_optional_string(metadata, "ready_probe", self.ready_probe.clone());
        set_optional_u64_string(metadata, "start_timeout_s", self.start_timeout_s);
    }
}

impl VllmAdminMetadataInput {
    /// Parse typed vLLM metadata from one structured local write body.
    /// 从结构化 local 写入体解析强类型 vLLM metadata。
    fn from_local_write_body(body: &AiBackendVllmLocalWriteBody) -> Result<Self, String> {
        Ok(Self {
            mode: trim_to_option(body.mode.clone()).map(|value| value.to_ascii_lowercase()),
            managed_externally: body.managed_externally,
        })
    }

    /// Apply the normalized vLLM metadata rendering to one JSON object.
    /// 将规范化后的 vLLM metadata 渲染回 JSON 对象。
    fn apply_normalized(&self, metadata: &mut Map<String, Value>) {
        set_optional_string(metadata, "mode", self.mode.clone());
        set_optional_bool_string(metadata, "managed_externally", self.managed_externally);
    }
}

fn set_optional_string(metadata: &mut Map<String, Value>, key: &str, value: Option<String>) {
    match value {
        Some(value) => {
            metadata.insert(key.to_string(), Value::String(value));
        }
        None => {
            metadata.remove(key);
        }
    }
}

fn set_optional_bool_string(metadata: &mut Map<String, Value>, key: &str, value: Option<bool>) {
    set_optional_string(metadata, key, value.map(|value| value.to_string()));
}

fn set_optional_u64_string(metadata: &mut Map<String, Value>, key: &str, value: Option<u64>) {
    set_optional_string(metadata, key, value.map(|value| value.to_string()));
}

pub(super) fn ai_backend_placement_proto_from_body(
    body: AiBackendPlacementWriteBody,
) -> Result<crate::proto::sms::AiBackendPlacementRecord, String> {
    if body.backend_id.trim().is_empty() {
        return Err("backend_id is required".to_string());
    }
    if body.node_uuid.trim().is_empty() {
        return Err("node_uuid is required".to_string());
    }

    Ok(crate::proto::sms::AiBackendPlacementRecord {
        placement_id: body.placement_id.unwrap_or_default(),
        backend_id: body.backend_id,
        node_uuid: body.node_uuid,
        desired_state: match body.desired_state.as_deref() {
            Some(value) => parse_ai_backend_desired_state(value)? as i32,
            None => crate::proto::sms::AiBackendDesiredState::Enabled as i32,
        },
        weight_override: body.weight_override,
        priority_override: body.priority_override,
        generation: 0,
        created_at_ms: 0,
        updated_at_ms: 0,
    })
}

pub(super) fn parse_ai_backend_desired_state(
    value: &str,
) -> Result<crate::proto::sms::AiBackendDesiredState, String> {
    BackendDesiredState::parse(value).map(BackendDesiredState::to_proto_enum)
}

fn trim_to_option(value: Option<String>) -> Option<String> {
    value.and_then(|inner| {
        let trimmed = inner.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

#[cfg(test)]
mod tests;
