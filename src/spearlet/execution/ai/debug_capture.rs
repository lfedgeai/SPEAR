use crate::spearlet::execution::ai::ir::{CanonicalError, CanonicalRequestEnvelope};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// One redacted HTTP request snapshot emitted by a backend adapter.
/// backend adapter 发出的一份脱敏 HTTP 请求快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendHttpRequestDebugCapture {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_body: Option<Value>,
}

/// One HTTP response snapshot emitted by a backend adapter.
/// backend adapter 发出的一份 HTTP 响应快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendHttpResponseDebugCapture {
    pub status: i32,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub body: Vec<u8>,
}

/// Structured transport/debug capture for one backend invocation.
/// 单次 backend 调用的结构化 transport/debug capture。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendInvocationDebugCapture {
    pub backend_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    pub request: BackendHttpRequestDebugCapture,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<BackendHttpResponseDebugCapture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CanonicalError>,
}

/// Request meta key carrying a runtime-generated debug capture scope id.
/// 携带运行时生成 debug capture scope id 的请求 meta key。
pub const DEBUG_CAPTURE_SCOPE_META_KEY: &str = "_spear_capture_scope";

fn registry() -> &'static Mutex<HashMap<String, Vec<BackendInvocationDebugCapture>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Vec<BackendInvocationDebugCapture>>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Record one backend debug capture under a canonical request id.
/// 按 canonical request id 记录一份 backend debug capture。
pub fn record_backend_invocation_debug_capture(
    capture_scope: &str,
    capture: BackendInvocationDebugCapture,
) {
    if capture_scope.trim().is_empty() {
        return;
    }
    let mut registry = registry().lock().expect("backend debug capture registry");
    registry
        .entry(capture_scope.to_string())
        .or_default()
        .push(capture);
}

/// Resolve the effective registry key for one canonical request.
/// 解析某个 canonical request 对应的实际注册表 key。
pub fn backend_invocation_capture_scope(req: &CanonicalRequestEnvelope) -> String {
    req.meta
        .get(DEBUG_CAPTURE_SCOPE_META_KEY)
        .map(String::as_str)
        .unwrap_or(req.request_id.as_str())
        .trim()
        .to_string()
}

/// Drain and return backend debug captures for one canonical request.
/// 取出并清空某个 canonical request 对应的 backend debug captures。
pub fn drain_backend_invocation_debug_captures(
    req: &CanonicalRequestEnvelope,
) -> Vec<BackendInvocationDebugCapture> {
    let capture_scope = backend_invocation_capture_scope(req);
    if capture_scope.is_empty() {
        return Vec::new();
    }
    let mut registry = registry().lock().expect("backend debug capture registry");
    registry.remove(&capture_scope).unwrap_or_default()
}
