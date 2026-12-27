use std::time::Instant;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ai_backend_preflight::PreflightCheck;
use crate::ai_backend_types::ApiProfile;
#[cfg(test)]
use crate::ai_backend_types::{
    BACKEND_PROVIDER_OLLAMA, BACKEND_PROVIDER_OPENAI, BACKEND_PROVIDER_QWEN,
};
use crate::proto::sms::BackendSpec;
use crate::spearlet::ai::credential_resolver::{CredentialResolution, CredentialResolver};
use crate::spearlet::execution::ai::backends::http_json::join_url;

/// Node-side remote backend preflight report.
/// 节点侧 remote backend 预检报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteBackendPreflightReport {
    pub success: bool,
    pub provider_name: String,
    pub phase: String,
    pub error_code: Option<String>,
    pub message: String,
    pub resolved_endpoint: Option<String>,
    pub http_status: Option<u16>,
    pub provider_code: Option<String>,
    pub latency_ms: Option<u64>,
    pub checks: Vec<PreflightCheck>,
    pub auth_valid: Option<bool>,
    pub model_accessible: Option<bool>,
}

impl RemoteBackendPreflightReport {
    /// Create a successful report with consistent defaults.
    /// 构造一个具有一致默认值的成功报告。
    fn success(
        provider_name: &str,
        phase: &str,
        message: String,
        resolved_endpoint: Option<String>,
        http_status: Option<u16>,
        latency_ms: u64,
        checks: Vec<PreflightCheck>,
        auth_valid: Option<bool>,
        model_accessible: Option<bool>,
    ) -> Self {
        Self {
            success: true,
            provider_name: provider_name.to_string(),
            phase: phase.to_string(),
            error_code: None,
            message,
            resolved_endpoint,
            http_status,
            provider_code: None,
            latency_ms: Some(latency_ms),
            checks,
            auth_valid,
            model_accessible,
        }
    }

    /// Create a failed report with consistent defaults.
    /// 构造一个具有一致默认值的失败报告。
    fn failure(
        provider_name: &str,
        phase: &str,
        error_code: &str,
        message: String,
        resolved_endpoint: Option<String>,
        http_status: Option<u16>,
        provider_code: Option<String>,
        latency_ms: u64,
        checks: Vec<PreflightCheck>,
        auth_valid: Option<bool>,
        model_accessible: Option<bool>,
    ) -> Self {
        Self {
            success: false,
            provider_name: provider_name.to_string(),
            phase: phase.to_string(),
            error_code: Some(error_code.to_string()),
            message,
            resolved_endpoint,
            http_status,
            provider_code,
            latency_ms: Some(latency_ms),
            checks,
            auth_valid,
            model_accessible,
        }
    }
}

/// Probe an endpoint from the node, including externally managed local services.
/// 从节点探测 endpoint，包括由外部托管的本地服务。
pub async fn preflight_remote_backend(
    http: &Client,
    resolver: &CredentialResolver,
    spec: &BackendSpec,
    requested_checks: &[String],
) -> RemoteBackendPreflightReport {
    let started = Instant::now();
    let api_profile = ApiProfile::parse(&spec.api_profile);
    let requested = if requested_checks.is_empty() {
        default_requested_checks(spec)
    } else {
        normalized_requested_checks(requested_checks)
    };
    let base_url = spec.base_url.trim().to_string();

    let validation = crate::spearlet::ai::backend_assembly::verify_backend_spec_for_runtime(spec)
        .and_then(|_| {
            if base_url.is_empty() {
                Err("remote backends require spec.base_url".to_string())
            } else if spec.model.trim().is_empty() {
                Err("remote preflight requires model".to_string())
            } else if requested
                .iter()
                .any(|name| !matches!(name.as_str(), "connectivity" | "auth" | "model_access"))
            {
                Err("unsupported preflight check".to_string())
            } else {
                Ok(())
            }
        });
    if let Err(error) = validation {
        return RemoteBackendPreflightReport::failure(
            &spec.provider_name,
            "input",
            "invalid_input",
            error,
            None,
            None,
            None,
            started.elapsed().as_millis() as u64,
            vec![],
            None,
            None,
        );
    }

    match api_profile {
        ApiProfile::AsrQwenHttp => {
            preflight_qwen_asr_http(resolver, spec, &requested, started).await
        }
        // OpenAI file ASR preflight verifies model access, never audio transcription.
        // OpenAI 文件 ASR 预检仅验证模型访问，不代表音频转写。
        ApiProfile::ChatHttp
        | ApiProfile::Vllm
        | ApiProfile::VllmOpenAiCompatible
        | ApiProfile::AsrOpenAiHttp => {
            preflight_bearer_models_endpoint(
                http,
                resolver,
                spec,
                &requested,
                started,
                &spec.provider_name,
            )
            .await
        }
        ApiProfile::OllamaChat => preflight_ollama(http, spec, &requested, started).await,
        ApiProfile::RtAsrOpenAiWs | ApiProfile::RtAsrQwenWs => {
            super::realtime_preflight::preflight_realtime(resolver, spec, &requested).await
        }
        _ => RemoteBackendPreflightReport::failure(
            &spec.provider_name,
            "input",
            "unsupported_preflight",
            format!(
                "remote preflight is not implemented for api_profile '{}'",
                spec.api_profile
            ),
            Some(base_url),
            None,
            None,
            started.elapsed().as_millis() as u64,
            vec![],
            None,
            None,
        ),
    }
}

/// Build the default check list for one backend spec.
/// 为一个 backend spec 构建默认检查项列表。
pub fn default_requested_checks(spec: &BackendSpec) -> Vec<String> {
    match ApiProfile::parse(&spec.api_profile) {
        // Upload permission is not evidence of transcription model execution.
        // 上传权限不是模型转写执行成功的证据。
        ApiProfile::AsrQwenHttp => vec!["connectivity".into(), "auth".into()],
        ApiProfile::OllamaChat => vec!["connectivity".into(), "model_access".into()],
        ApiProfile::Vllm | ApiProfile::VllmOpenAiCompatible if spec.credential_ref.is_empty() => {
            vec!["connectivity".into(), "model_access".into()]
        }
        _ => vec!["connectivity".into(), "auth".into(), "model_access".into()],
    }
}

/// Probe Qwen HTTP ASR upload authorization without executing a Filetrans task.
/// 探测 Qwen HTTP ASR 上传权限，不执行 Filetrans 任务。
async fn preflight_qwen_asr_http(
    resolver: &CredentialResolver,
    spec: &BackendSpec,
    requested: &[String],
    started: Instant,
) -> RemoteBackendPreflightReport {
    use crate::spearlet::execution::ai::{audio::asr_error, backends::asr_transport};
    let endpoint = join_url(&spec.base_url, "uploads");
    if requested.iter().any(|name| name == "model_access") {
        return RemoteBackendPreflightReport::failure(&spec.provider_name, "input", "unsupported_preflight",
            "Filetrans can verify upload authorization, not transcription model access without a paid invocation".into(),
            Some(endpoint), None, None, 0, vec![], None, None);
    }
    let probe = async {
        let token = asr_transport::credential(spec, Some(resolver))?.ok_or_else(|| {
            asr_error(
                "auth_missing",
                "Filetrans preflight requires credentials",
                false,
            )
        })?;
        let client = asr_transport::client()?;
        let response = client
            .get(&endpoint)
            .bearer_auth(token)
            .query(&[("action", "getPolicy"), ("model", spec.model.as_str())])
            .send()
            .await
            .map_err(asr_transport::network_error)?;
        let value = asr_transport::json_response(response, 64 * 1024).await?;
        if value
            .pointer("/data/policy")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .is_none()
            || value
                .pointer("/data/upload_host")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .is_none()
        {
            return Err(asr_error(
                "invalid_response",
                "invalid upload authorization response",
                false,
            ));
        }
        Ok(())
    };
    let result = tokio::time::timeout(std::time::Duration::from_secs(15), probe)
        .await
        .unwrap_or_else(|_| {
            Err(asr_error(
                "timeout",
                "upload authorization probe timed out",
                false,
            ))
        });
    let elapsed = started.elapsed().as_millis() as u64;
    match result {
        Ok(()) => RemoteBackendPreflightReport::success(
            &spec.provider_name,
            "upload_authorization",
            "Upload authorization verified; no audio uploaded or transcription verified".into(),
            Some(endpoint),
            Some(200),
            elapsed,
            requested
                .iter()
                .map(|name| PreflightCheck {
                    name: name.clone(),
                    ok: true,
                })
                .collect(),
            Some(true),
            None,
        ),
        Err(error) => RemoteBackendPreflightReport::failure(
            &spec.provider_name,
            "upload_authorization",
            &error.code,
            error.message.clone(),
            Some(endpoint),
            None,
            None,
            elapsed,
            checks_with_default_values(requested),
            None,
            None,
        ),
    }
}

fn normalized_requested_checks(requested_checks: &[String]) -> Vec<String> {
    let mut out = requested_checks
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    out.sort();
    out.dedup();
    if out.is_empty() {
        vec![
            "connectivity".to_string(),
            "auth".to_string(),
            "model_access".to_string(),
        ]
    } else {
        out
    }
}

fn check_enabled(requested: &[String], check: &str) -> bool {
    requested.iter().any(|value| value == check)
}

fn checks_with_default_values(requested: &[String]) -> Vec<PreflightCheck> {
    requested
        .iter()
        .map(|name| PreflightCheck {
            name: name.clone(),
            ok: false,
        })
        .collect()
}

fn mark_check(checks: &mut [PreflightCheck], name: &str, ok: bool) {
    if let Some(check) = checks.iter_mut().find(|check| check.name == name) {
        check.ok = ok;
    }
}

fn credential_error_code(state: &CredentialResolution) -> &'static str {
    match state {
        CredentialResolution::Ready(_) => "ok",
        CredentialResolution::Disabled => "credential_disabled",
        CredentialResolution::NotSynced => "credential_not_synced",
        CredentialResolution::Missing => "auth_missing",
    }
}

fn extract_provider_code(payload: &Value) -> Option<String> {
    payload
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(|value| {
            value
                .as_str()
                .map(ToOwned::to_owned)
                .or_else(|| value.as_i64().map(|number| number.to_string()))
        })
}

fn map_http_failure(
    _provider: &str,
    phase: &str,
    status: u16,
    payload: Option<&Value>,
) -> (&'static str, Option<String>, String) {
    let provider_code = payload.and_then(extract_provider_code);
    let provider_message = payload
        .and_then(|body| body.get("error"))
        .and_then(|error| error.get("message"))
        .and_then(|value| value.as_str())
        .map(ToOwned::to_owned);
    let message = provider_message.unwrap_or_else(|| format!("upstream status: {}", status));
    let error_code = match status {
        401 => "auth_invalid",
        403 => "permission_denied",
        404 => "http_404",
        429 => "provider_rate_limited",
        500..=599 => "provider_unavailable",
        _ if phase == "auth" => "auth_invalid",
        _ => "provider_unavailable",
    };
    (error_code, provider_code, message)
}

fn map_reqwest_error_code(error: &reqwest::Error) -> &'static str {
    let message = error.to_string().to_ascii_lowercase();
    if error.is_timeout() {
        "connect_timeout"
    } else if message.contains("dns") || message.contains("lookup address") {
        "dns_resolve_failed"
    } else if message.contains("certificate") || message.contains("tls") || message.contains("ssl")
    {
        "tls_handshake_failed"
    } else if error.is_connect() {
        "node_unreachable"
    } else {
        "provider_unavailable"
    }
}

/// Probe the chat HTTP model-list endpoint, irrespective of provider identity.
/// 探测 chat HTTP 模型列表接口，与厂商身份无关。
async fn preflight_bearer_models_endpoint(
    http: &Client,
    resolver: &CredentialResolver,
    spec: &BackendSpec,
    requested: &[String],
    started: Instant,
    provider_name: &str,
) -> RemoteBackendPreflightReport {
    let endpoint = if spec.base_url.contains("/v1") {
        join_url(&spec.base_url, "models")
    } else {
        join_url(&spec.base_url, "v1/models")
    };
    let mut checks = checks_with_default_values(requested);
    let credential_state = resolver.resolve_api_key_state(Some(&spec.credential_ref));
    let api_key = match credential_state.clone() {
        CredentialResolution::Ready(secret) => Some(secret),
        state if check_enabled(requested, "auth") => {
            return RemoteBackendPreflightReport::failure(
                provider_name,
                "auth",
                credential_error_code(&state),
                state.message(spec.credential_ref.as_str()),
                Some(endpoint),
                None,
                None,
                started.elapsed().as_millis() as u64,
                checks,
                Some(false),
                None,
            );
        }
        _ => None,
    };

    let mut request = http
        .get(&endpoint)
        .timeout(std::time::Duration::from_secs(10));
    if let Some(api_key) = api_key.as_deref() {
        request = request.bearer_auth(api_key);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            return RemoteBackendPreflightReport::failure(
                provider_name,
                "connectivity",
                map_reqwest_error_code(&error),
                error.to_string(),
                Some(endpoint),
                None,
                None,
                started.elapsed().as_millis() as u64,
                checks,
                None,
                None,
            );
        }
    };

    mark_check(&mut checks, "connectivity", true);
    let status = response.status().as_u16();
    let payload = response.json::<Value>().await.ok();
    if !(200..300).contains(&status) {
        let phase = if matches!(status, 401 | 403) {
            "auth"
        } else {
            "connectivity"
        };
        let (error_code, provider_code, message) =
            map_http_failure(provider_name, phase, status, payload.as_ref());
        return RemoteBackendPreflightReport::failure(
            provider_name,
            phase,
            error_code,
            message,
            Some(endpoint),
            Some(status),
            provider_code,
            started.elapsed().as_millis() as u64,
            checks,
            Some(false),
            None,
        );
    }

    if check_enabled(requested, "auth") {
        mark_check(&mut checks, "auth", true);
    }

    let model = spec.model.trim();
    if check_enabled(requested, "model_access") && !model.is_empty() {
        let found = payload
            .as_ref()
            .and_then(|body| body.get("data"))
            .and_then(|value| value.as_array())
            .map(|items| {
                items.iter().any(|item| {
                    item.get("id")
                        .and_then(|value| value.as_str())
                        .map(|value| value == model)
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if !found {
            return RemoteBackendPreflightReport::failure(
                provider_name,
                "model_access",
                "model_not_found",
                format!("model '{}' is not visible from this node", model),
                Some(endpoint),
                Some(status),
                None,
                started.elapsed().as_millis() as u64,
                checks,
                Some(true),
                Some(false),
            );
        }
        mark_check(&mut checks, "model_access", true);
    }

    RemoteBackendPreflightReport::success(
        provider_name,
        if check_enabled(requested, "model_access") && !model.is_empty() {
            "model_access"
        } else if check_enabled(requested, "auth") {
            "auth"
        } else {
            "connectivity"
        },
        "authentication and model access verified".to_string(),
        Some(endpoint),
        Some(status),
        started.elapsed().as_millis() as u64,
        checks,
        Some(true),
        if check_enabled(requested, "model_access") && !model.is_empty() {
            Some(true)
        } else {
            None
        },
    )
}

async fn preflight_ollama(
    http: &Client,
    spec: &BackendSpec,
    requested: &[String],
    started: Instant,
) -> RemoteBackendPreflightReport {
    let endpoint = if spec.base_url.contains("/api/") || spec.base_url.ends_with("/api") {
        join_url(&spec.base_url, "tags")
    } else {
        join_url(&spec.base_url, "api/tags")
    };
    let mut checks = checks_with_default_values(requested);
    let response = match http
        .get(&endpoint)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            return RemoteBackendPreflightReport::failure(
                &spec.provider_name,
                "connectivity",
                map_reqwest_error_code(&error),
                error.to_string(),
                Some(endpoint),
                None,
                None,
                started.elapsed().as_millis() as u64,
                checks,
                None,
                None,
            );
        }
    };

    mark_check(&mut checks, "connectivity", true);
    let status = response.status().as_u16();
    let payload = response.json::<Value>().await.ok();
    if !(200..300).contains(&status) {
        let (error_code, provider_code, message) = map_http_failure(
            &spec.provider_name,
            "connectivity",
            status,
            payload.as_ref(),
        );
        return RemoteBackendPreflightReport::failure(
            &spec.provider_name,
            "connectivity",
            error_code,
            message,
            Some(endpoint),
            Some(status),
            provider_code,
            started.elapsed().as_millis() as u64,
            checks,
            None,
            None,
        );
    }

    let model = spec.model.trim();
    if check_enabled(requested, "model_access") && !model.is_empty() {
        let found = payload
            .as_ref()
            .and_then(|body| body.get("models"))
            .and_then(|value| value.as_array())
            .map(|items| {
                items.iter().any(|item| {
                    item.get("name")
                        .and_then(|value| value.as_str())
                        .map(|value| value == model || value.starts_with(&format!("{model}:")))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if !found {
            return RemoteBackendPreflightReport::failure(
                &spec.provider_name,
                "model_access",
                "model_not_found",
                format!("model '{}' is not available from this node", model),
                Some(endpoint),
                Some(status),
                None,
                started.elapsed().as_millis() as u64,
                checks,
                None,
                Some(false),
            );
        }
        mark_check(&mut checks, "model_access", true);
    }

    RemoteBackendPreflightReport::success(
        &spec.provider_name,
        if check_enabled(requested, "model_access") && !model.is_empty() {
            "model_access"
        } else {
            "connectivity"
        },
        "endpoint reachability and model access verified".to_string(),
        Some(endpoint),
        Some(status),
        started.elapsed().as_millis() as u64,
        checks,
        None,
        if check_enabled(requested, "model_access") && !model.is_empty() {
            Some(true)
        } else {
            None
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_backend_types::{
        API_PROFILE_OLLAMA_CHAT_HTTP, API_PROFILE_OPENAI_CHAT_HTTP,
        API_PROFILE_OPENAI_REALTIME_ASR_WS, API_PROFILE_QWEN_REALTIME_ASR_WS,
    };
    use axum::{routing::get, Json, Router};
    use serde_json::json;
    use std::collections::HashMap;
    use tokio::net::TcpListener;

    use crate::spearlet::config::{AiCredentialConfig, SpearletConfig};

    async fn start_json_server(
        path: &'static str,
        payload: Value,
    ) -> (tokio::task::JoinHandle<()>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let app = Router::new().route(
            path,
            get(move || {
                let payload = payload.clone();
                async move { Json(payload) }
            }),
        );
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        (handle, format!("http://{}", addr))
    }

    fn test_backend_spec(kind: &str, provider: &str) -> BackendSpec {
        BackendSpec {
            name: "backend".to_string(),
            api_profile: kind.to_string(),
            operations: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
            weight: 100,
            priority: 0,
            base_url: "https://example.invalid".to_string(),
            provider_name: provider.to_string(),
            model: "demo".to_string(),
            hosting: crate::proto::sms::BackendHosting::Remote as i32,
            credential_ref: String::new(),
            origin: crate::proto::sms::BackendOrigin::Sms as i32,
            deployment_id: String::new(),
        }
    }

    // An HTTP model list is not evidence of a realtime WebSocket session.
    // HTTP 模型列表不能作为实时 WebSocket 会话已验证的证据。
    #[tokio::test]
    async fn realtime_profiles_do_not_fall_back_to_http_probes() {
        let (server, base_url) =
            start_json_server("/v1/models", json!({"data": [{"id": "demo"}]})).await;
        let resolver = CredentialResolver::from_config(&SpearletConfig::default());
        for profile in [
            API_PROFILE_OPENAI_REALTIME_ASR_WS,
            API_PROFILE_QWEN_REALTIME_ASR_WS,
        ] {
            let mut spec = test_backend_spec(profile, "my-asr-proxy");
            spec.base_url = base_url.clone();
            spec.operations = vec!["speech_to_text".into()];
            spec.transports = vec!["websocket".into()];
            let report = preflight_remote_backend(&Client::new(), &resolver, &spec, &[]).await;
            assert!(!report.success);
            assert_eq!(
                report.error_code.as_deref(),
                Some("websocket_handshake_failed")
            );
            assert_eq!(report.provider_name, "my-asr-proxy");
            assert!(report.checks.iter().all(|check| !check.ok));
        }
        server.abort();
    }

    #[test]
    fn default_requested_checks_follow_provider_selector() {
        let openai_spec = test_backend_spec(API_PROFILE_OPENAI_CHAT_HTTP, BACKEND_PROVIDER_OPENAI);
        let qwen_spec = test_backend_spec(API_PROFILE_QWEN_REALTIME_ASR_WS, "");
        let ollama_spec = test_backend_spec(API_PROFILE_OLLAMA_CHAT_HTTP, "");

        assert_eq!(
            default_requested_checks(&openai_spec),
            vec![
                "connectivity".to_string(),
                "auth".to_string(),
                "model_access".to_string(),
            ]
        );
        assert_eq!(
            default_requested_checks(&qwen_spec),
            vec![
                "connectivity".to_string(),
                "auth".to_string(),
                "model_access".to_string(),
            ]
        );
        assert_eq!(
            default_requested_checks(&ollama_spec),
            vec!["connectivity".to_string(), "model_access".to_string()]
        );
    }

    #[tokio::test]
    async fn openai_preflight_verifies_model_access() {
        let (handle, base_url) = start_json_server(
            "/v1/models",
            json!({
                "data": [{"id": "gpt-4o-mini"}]
            }),
        )
        .await;
        let resolver =
            CredentialResolver::from_config(&crate::spearlet::config::SpearletConfig::default());
        let spec = BackendSpec {
            name: "backend-1".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            operations: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
            weight: 100,
            priority: 0,
            base_url,
            provider_name: BACKEND_PROVIDER_OPENAI.to_string(),
            model: "gpt-4o-mini".to_string(),
            hosting: crate::proto::sms::BackendHosting::Remote as i32,
            credential_ref: String::new(),
            origin: crate::proto::sms::BackendOrigin::Sms as i32,
            deployment_id: String::new(),
        };

        let report = preflight_remote_backend(
            &Client::new(),
            &resolver,
            &spec,
            &["connectivity".to_string(), "model_access".to_string()],
        )
        .await;

        assert!(report.success);
        assert_eq!(report.phase, "model_access");
        assert_eq!(report.model_accessible, Some(true));
        handle.abort();
    }

    #[tokio::test]
    async fn qwen_chat_preflight_verifies_model_access() {
        let (handle, server_base_url) = start_json_server(
            "/compatible-mode/v1/models",
            json!({
                "data": [{"id": "qwen4-max"}]
            }),
        )
        .await;

        let http = Client::new();
        let mut cfg = SpearletConfig::default();
        cfg.ai.credentials.push(AiCredentialConfig {
            name: "qwen-live".to_string(),
            kind: "env".to_string(),
            api_key_env: "DASHSCOPE_API_KEY".to_string(),
        });
        let resolver = CredentialResolver::from_config_with_env(
            &cfg,
            &HashMap::from([("DASHSCOPE_API_KEY".to_string(), "sk-test".to_string())]),
        );
        let report = preflight_remote_backend(
            &http,
            &resolver,
            &BackendSpec {
                base_url: format!("{server_base_url}/compatible-mode/v1"),
                credential_ref: "qwen-live".to_string(),
                model: "qwen4-max".to_string(),
                api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
                provider_name: BACKEND_PROVIDER_QWEN.to_string(),
                ..test_backend_spec(API_PROFILE_OPENAI_CHAT_HTTP, BACKEND_PROVIDER_QWEN)
            },
            &[
                "connectivity".to_string(),
                "auth".to_string(),
                "model_access".to_string(),
            ],
        )
        .await;

        assert!(report.success);
        assert_eq!(report.provider_name, BACKEND_PROVIDER_QWEN);
        assert_eq!(report.phase, "model_access");
        assert_eq!(report.auth_valid, Some(true));
        assert_eq!(report.model_accessible, Some(true));
        handle.abort();
    }

    #[tokio::test]
    async fn ollama_preflight_reports_missing_model() {
        let (handle, base_url) = start_json_server(
            "/api/tags",
            json!({
                "models": [{"name": "llama3:8b"}]
            }),
        )
        .await;
        let resolver =
            CredentialResolver::from_config(&crate::spearlet::config::SpearletConfig::default());
        let spec = BackendSpec {
            name: "backend-2".to_string(),
            api_profile: API_PROFILE_OLLAMA_CHAT_HTTP.to_string(),
            operations: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
            weight: 100,
            priority: 0,
            base_url,
            provider_name: BACKEND_PROVIDER_OLLAMA.to_string(),
            model: "qwen2.5".to_string(),
            hosting: crate::proto::sms::BackendHosting::Remote as i32,
            credential_ref: String::new(),
            origin: crate::proto::sms::BackendOrigin::Sms as i32,
            deployment_id: String::new(),
        };

        let report = preflight_remote_backend(
            &Client::new(),
            &resolver,
            &spec,
            &["connectivity".to_string(), "model_access".to_string()],
        )
        .await;

        assert!(!report.success);
        assert_eq!(report.error_code.as_deref(), Some("model_not_found"));
        assert_eq!(report.model_accessible, Some(false));
        handle.abort();
    }
}
