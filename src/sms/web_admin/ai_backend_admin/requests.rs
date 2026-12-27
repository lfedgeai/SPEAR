//! Admin HTTP request DTOs / 管理端 HTTP 请求体。
use serde::Deserialize;
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AiBackendWriteBody {
    pub(crate) display_name: String,
    pub(crate) provider_name: String,
    pub(crate) model: String,
    pub(crate) hosting: String,
    pub(crate) api_profile: String,
    pub(crate) management_mode: Option<String>,
    pub(crate) credential_ref: Option<String>,
    pub(crate) desired_state: Option<String>,
    pub(crate) spec: AiBackendSpecBody,
    pub(crate) labels: Option<std::collections::HashMap<String, String>>,
    pub(crate) local: Option<AiBackendLocalRuntimeWriteBody>,
    pub(crate) remote: Option<AiBackendRemoteWriteBody>,
    pub(crate) metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AiBackendSpecBody {
    pub(crate) base_url: Option<String>,
    pub(crate) operations: Vec<String>,
    pub(crate) features: Option<Vec<String>>,
    pub(crate) transports: Option<Vec<String>>,
    pub(crate) weight: Option<u32>,
    pub(crate) priority: Option<i32>,
}

/// Runtime-specific local settings, independent of provider identity.
/// 本地运行时专属设置，独立于厂商身份。
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "runtime", content = "config", rename_all = "snake_case")]
pub(crate) enum AiBackendLocalRuntimeWriteBody {
    /// Structured local llama.cpp input body / 结构化 local llama.cpp 输入体
    #[serde(rename = "llamacpp")]
    LlamaCpp(AiBackendLlamaCppLocalWriteBody),
    /// Structured local vLLM input body / 结构化 local vLLM 输入体
    Vllm(AiBackendVllmLocalWriteBody),
    /// Local Ollama input body with no extra structured fields yet / 暂无额外结构化字段的 local Ollama 输入体
    Ollama,
    /// Internal local provider body / 内部 local provider 输入体
    Internal,
}

/// Structured local llama.cpp write body accepted at the admin API boundary.
/// 管理端 API 边界接受的结构化 local llama.cpp 写入体。
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AiBackendLlamaCppLocalWriteBody {
    pub(crate) model_url: Option<String>,
    pub(crate) model_path: Option<String>,
    pub(crate) skip_download: Option<bool>,
    pub(crate) download_timeout_s: Option<u64>,
    pub(crate) server_mode: Option<String>,
    pub(crate) server_cmd: Option<String>,
    pub(crate) server_cmd_args: Option<String>,
    pub(crate) threads: Option<u32>,
    pub(crate) ctx_size: Option<u32>,
    pub(crate) ready_probe: Option<String>,
    pub(crate) start_timeout_s: Option<u64>,
}

/// Structured local vLLM write body accepted at the admin API boundary.
/// 管理端 API 边界接受的结构化 local vLLM 写入体。
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AiBackendVllmLocalWriteBody {
    pub(crate) mode: Option<String>,
    pub(crate) managed_externally: Option<bool>,
}

/// Shared endpoint settings; the API profile selects the protocol.
/// 共享 endpoint 设置，由 API profile 选择协议。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AiBackendRemoteWriteBody {
    pub(crate) config: AiBackendRemoteConfig,
}

/// Protocol-neutral remote connection configuration.
/// 协议中立的远端连接配置。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AiBackendRemoteConfig {
    pub(crate) base_url: Option<String>,
    pub(crate) credential_ref: Option<String>,
    pub(crate) operations: Option<Vec<String>>,
    pub(crate) features: Option<Vec<String>>,
    pub(crate) transports: Option<Vec<String>>,
}
#[derive(Deserialize)]
pub(crate) struct AiBackendPreflightBody {
    pub(crate) backend: AiBackendWriteBody,
    pub(crate) node_uuids: Vec<String>,
    pub(crate) verification_policy: Option<String>,
    pub(crate) requested_checks: Option<Vec<String>>,
}
#[derive(Deserialize)]
pub(crate) struct SetAiBackendDesiredStateBody {
    pub(crate) desired_state: String,
}

#[derive(Deserialize)]
pub(crate) struct AiBackendPlacementWriteBody {
    pub(crate) placement_id: Option<String>,
    pub(crate) backend_id: String,
    pub(crate) node_uuid: String,
    pub(crate) desired_state: Option<String>,
    pub(crate) weight_override: Option<i32>,
    pub(crate) priority_override: Option<i32>,
}

#[derive(Deserialize)]
pub(crate) struct AiBackendPlacementsQuery {
    pub(crate) backend_id: Option<String>,
    pub(crate) node_uuid: Option<String>,
}
