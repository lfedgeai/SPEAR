//! Construct a credential-reference-only node probe once per request. / 每次请求只构建一份仅携带凭证引用的节点探测请求。
use super::*;
use serde::Serialize;
#[derive(Debug, Clone, Serialize)]
pub(in super::super) struct SpearletLocalModelPreflightRequest {
    pub(super) runtime: String,
    pub(super) model: String,
    pub(super) model_url: Option<String>,
    pub(super) model_path: Option<String>,
    pub(super) skip_download: Option<bool>,
    pub(super) download_timeout_s: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub(in super::super) struct SpearletRemoteBackendPreflightRequest {
    backend: SpearletRemoteBackendDraft,
    requested_checks: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
struct SpearletRemoteBackendDraft {
    provider_name: String,
    model: String,
    hosting: String,
    api_profile: String,
    base_url: Option<String>,
    credential_ref: Option<String>,
    operations: Option<Vec<String>>,
    features: Option<Vec<String>>,
    transports: Option<Vec<String>>,
}

pub(in super::super) enum Probe {
    Local(SpearletLocalModelPreflightRequest),
    Remote(SpearletRemoteBackendPreflightRequest),
}
impl Probe {
    pub(in super::super) fn new(
        backend: AiBackendWriteBody,
        requested_checks: Option<Vec<String>>,
    ) -> Result<Self, String> {
        match AiBackendWriteTypedView::parse(backend)? {
            AiBackendWriteTypedView::Local(local) => {
                if !local.api_profile.supports_local_model_preflight() {
                    return Err("preflight only supports local llamacpp backends".into());
                }
                match local.runtime_view()? {
                    LocalAiBackendRuntimeWriteView::LlamaCpp(llamacpp) => {
                        Ok(Self::Local(llamacpp.to_preflight_request()))
                    }
                    _ => Err("preflight only supports local llamacpp backends".into()),
                }
            }
            AiBackendWriteTypedView::Remote(remote) => {
                if !remote.api_profile.supports_remote_preflight() {
                    return Err(format!(
                        "remote preflight is not implemented for api_profile '{}'",
                        remote.api_profile.as_str()
                    ));
                }
                let resolved_spec = remote.resolved_spec()?;
                let request = SpearletRemoteBackendPreflightRequest {
                    backend: SpearletRemoteBackendDraft {
                        provider_name: remote.provider_name.as_str().to_string(),
                        model: remote.body.model.trim().to_string(),
                        hosting: BackendHosting::Remote.as_str().to_string(),
                        api_profile: remote.api_profile.as_str().to_string(),
                        base_url: resolved_spec.base_url,
                        credential_ref: resolved_spec.credential_ref,
                        operations: Some(resolved_spec.operations),
                        features: Some(resolved_spec.features),
                        transports: Some(resolved_spec.transports),
                    },
                    requested_checks,
                };
                Ok(Self::Remote(request))
            }
        }
    }
}
impl SpearletRemoteBackendPreflightRequest {
    pub(in super::super) fn matches(
        &self,
        result: &crate::ai_backend_preflight::PreflightResult,
    ) -> bool {
        result.provider_name == self.backend.provider_name
            && result.api_profile == self.backend.api_profile
    }
}
