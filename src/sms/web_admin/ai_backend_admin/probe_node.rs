//! Spearlet HTTP probe transport / Spearlet HTTP 探测传输。
use super::mapping::Probe;
use crate::sms::ai_admin_api::{
    AdminAiBackendLocalModelPreflightSourceResponse, AdminAiBackendPreflightDetailsResponse,
    AdminAiBackendPreflightNodeResponse,
};
use serde::Deserialize;
#[derive(Debug, Deserialize)]
#[serde(tag = "source_kind", rename_all = "snake_case")]
enum SpearletLocalModelPreflightDetailsResponse {
    Unavailable,
    ModelPath {
        effective_model_path: String,
    },
    ModelUrl {
        effective_model_path: String,
        final_url: String,
        http_status: u16,
        content_length: Option<u64>,
    },
}

#[derive(Debug, Deserialize)]
struct SpearletLocalModelPreflightResponse {
    success: bool,
    details: SpearletLocalModelPreflightDetailsResponse,
    message: String,
}

pub(super) async fn probe_node(
    http_client: &reqwest::Client,
    probe: &Probe,
    base_url: &str,
) -> Result<AdminAiBackendPreflightNodeResponse, String> {
    match probe {
        Probe::Local(request) => {
            let url = format!("{base_url}/internal/ai/local-models/preflight");
            let response = http_client
                .post(&url)
                .json(request)
                .send()
                .await
                .map_err(|error| error.to_string())?;
            let status = response.status();
            let payload = response
                .json::<SpearletLocalModelPreflightResponse>()
                .await
                .map_err(|error| error.to_string())?;
            let details = match payload.details {
                SpearletLocalModelPreflightDetailsResponse::Unavailable => {
                    AdminAiBackendLocalModelPreflightSourceResponse::Unavailable
                }
                SpearletLocalModelPreflightDetailsResponse::ModelPath {
                    effective_model_path,
                } => AdminAiBackendLocalModelPreflightSourceResponse::ModelPath {
                    effective_model_path,
                },
                SpearletLocalModelPreflightDetailsResponse::ModelUrl {
                    effective_model_path,
                    final_url,
                    http_status,
                    content_length,
                } => AdminAiBackendLocalModelPreflightSourceResponse::ModelUrl {
                    effective_model_path,
                    final_url,
                    http_status,
                    content_length,
                },
            };
            Ok(AdminAiBackendPreflightNodeResponse {
                node_uuid: String::new(),
                success: status.is_success() && payload.success,
                details: AdminAiBackendPreflightDetailsResponse::LocalModel { source: details },
                latency_ms: None,
                message: payload.message,
            })
        }
        Probe::Remote(request) => {
            let url = format!("{base_url}/internal/ai/backends/preflight");
            let response = http_client
                .post(&url)
                .json(request)
                .send()
                .await
                .map_err(|error| error.to_string())?;
            let status = response.status();
            let payload = response
                .json::<crate::ai_backend_preflight::PreflightResponse>()
                .await
                .map_err(|error| error.to_string())?;
            if !request.matches(&payload.result) {
                return Err("node preflight identity does not match request".to_string());
            }
            Ok(AdminAiBackendPreflightNodeResponse {
                node_uuid: String::new(),
                success: status.is_success() && payload.success,
                details: AdminAiBackendPreflightDetailsResponse::RemoteProvider {
                    result: payload.result,
                },
                latency_ms: payload.latency_ms,
                message: payload.message,
            })
        }
    }
}
