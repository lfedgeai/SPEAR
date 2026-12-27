//! Shared node/control-plane preflight contract without vendor variants.
//! 节点与控制面共享的预检契约，不按厂商划分变体。

use serde::{Deserialize, Serialize};

/// Evidence for one requested check / 单个请求检查项的证据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightCheck {
    pub name: String,
    pub ok: bool,
}

/// Protocol probe result; provider identity is preserved as data.
/// 协议探测结果，厂商身份以数据形式保留。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightResult {
    pub provider_name: String,
    pub api_profile: String,
    pub phase: String,
    pub error_code: Option<String>,
    pub resolved_endpoint: Option<String>,
    pub http_status: Option<u16>,
    pub provider_code: Option<String>,
    pub checks: Vec<PreflightCheck>,
    pub auth_valid: Option<bool>,
    pub model_accessible: Option<bool>,
}

/// Shared response envelope / 共享响应包裹结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightResponse {
    pub success: bool,
    pub result: PreflightResult,
    pub message: String,
    pub latency_ms: Option<u64>,
}
