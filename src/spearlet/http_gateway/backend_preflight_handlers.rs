use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;

use crate::ai_backend_preflight::{PreflightResponse, PreflightResult};
use crate::proto::sms::{BackendHosting, BackendOrigin, BackendSpec};
use crate::spearlet::ai::credential_resolver::global as global_credential_resolver;
use crate::spearlet::ai::remote_preflight::{default_requested_checks, preflight_remote_backend};

use super::AppState;

/// Node-side backend preflight request.
/// 节点侧 backend 预检请求。
#[derive(Debug, Clone, Deserialize)]
pub(super) struct BackendPreflightRequest {
    pub(super) backend: BackendPreflightBackend,
    pub(super) requested_checks: Option<Vec<String>>,
}

/// Canonical backend draft used by node-side preflight.
/// 节点侧预检使用的规范 backend 草稿。
#[derive(Debug, Clone, Deserialize)]
pub(super) struct BackendPreflightBackend {
    pub(super) provider_name: String,
    pub(super) model: String,
    pub(super) hosting: String,
    pub(super) api_profile: String,
    pub(super) base_url: Option<String>,
    pub(super) credential_ref: Option<String>,
    pub(super) operations: Option<Vec<String>>,
    pub(super) features: Option<Vec<String>>,
    pub(super) transports: Option<Vec<String>>,
}

/// Build a typed remote-preflight failure response.
/// 构建强类型 remote-preflight 失败响应。
fn backend_preflight_failure_response(
    provider_name: String,
    api_profile: String,
    phase: String,
    error_code: String,
    message: String,
) -> PreflightResponse {
    PreflightResponse {
        success: false,
        result: PreflightResult {
            provider_name,
            api_profile,
            phase,
            error_code: Some(error_code),
            resolved_endpoint: None,
            http_status: None,
            provider_code: None,
            checks: vec![],
            auth_valid: None,
            model_accessible: None,
        },
        message,
        latency_ms: None,
    }
}

/// POST /internal/ai/backends/preflight
/// 在 SPEARlet 节点本地验证 remote backend 的可达性与权限。
pub(super) async fn preflight_backend(
    State(state): State<AppState>,
    Json(body): Json<BackendPreflightRequest>,
) -> (StatusCode, Json<PreflightResponse>) {
    if !body.backend.hosting.trim().eq_ignore_ascii_case("remote") {
        return (
            StatusCode::BAD_REQUEST,
            Json(backend_preflight_failure_response(
                body.backend.provider_name.trim().to_string(),
                body.backend.api_profile.trim().to_string(),
                "input".to_string(),
                "invalid_input".to_string(),
                "only remote backend preflight is supported on this route".to_string(),
            )),
        );
    }

    let Some(resolver) = global_credential_resolver() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(backend_preflight_failure_response(
                body.backend.provider_name.trim().to_string(),
                body.backend.api_profile.trim().to_string(),
                "input".to_string(),
                "internal_error".to_string(),
                "global credential resolver is not initialized".to_string(),
            )),
        );
    };

    let spec = BackendSpec {
        name: "preflight-backend".to_string(),
        api_profile: body.backend.api_profile.trim().to_string(),
        operations: body.backend.operations.unwrap_or_default(),
        features: body.backend.features.unwrap_or_default(),
        transports: body.backend.transports.unwrap_or_default(),
        weight: 100,
        priority: 0,
        base_url: body.backend.base_url.unwrap_or_default().trim().to_string(),
        provider_name: body.backend.provider_name.trim().to_string(),
        model: body.backend.model.trim().to_string(),
        credential_ref: body
            .backend
            .credential_ref
            .unwrap_or_default()
            .trim()
            .to_string(),
        hosting: BackendHosting::Remote as i32,
        origin: BackendOrigin::Sms as i32,
        deployment_id: String::new(),
    };

    let requested_checks = body
        .requested_checks
        .unwrap_or_else(|| default_requested_checks(&spec));
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .danger_accept_invalid_certs(state.config.ai.insecure_skip_verify)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let report = preflight_remote_backend(&http, &resolver, &spec, &requested_checks).await;
    let status = if report.success {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };

    (
        status,
        Json(PreflightResponse {
            success: report.success,
            result: PreflightResult {
                provider_name: report.provider_name,
                api_profile: spec.api_profile,
                phase: report.phase,
                error_code: report.error_code,
                resolved_endpoint: report.resolved_endpoint,
                http_status: report.http_status,
                provider_code: report.provider_code,
                checks: report.checks,
                auth_valid: report.auth_valid,
                model_accessible: report.model_accessible,
            },
            message: report.message,
            latency_ms: report.latency_ms,
        }),
    )
}
