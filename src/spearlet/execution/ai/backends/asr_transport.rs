//! Bounded HTTP and credential helpers for file-transcription protocols.
//! 文件转写协议使用的有界 HTTP 与凭据辅助逻辑。

use crate::proto::sms::BackendSpec;
use crate::spearlet::ai::{
    credential_resolver::{CredentialResolution, CredentialResolver},
    tls_settings,
};
use crate::spearlet::execution::ai::{
    audio::asr_error,
    ir::{CanonicalError, Operation},
};
use reqwest::{Client, Response, Url};
use serde_json::Value;
use std::{net::IpAddr, time::Duration};

pub fn credential(
    spec: &BackendSpec,
    resolver: Option<&CredentialResolver>,
) -> Result<Option<String>, CanonicalError> {
    if spec.credential_ref.is_empty() {
        return Ok(None);
    }
    match resolver
        .map(|r| r.resolve_api_key_state(Some(&spec.credential_ref)))
        .unwrap_or(CredentialResolution::Missing)
    {
        CredentialResolution::Ready(secret) => Ok(Some(secret)),
        state => Err(asr_error(
            state.code(),
            &state.message(&spec.credential_ref),
            !matches!(state, CredentialResolution::Disabled),
        )),
    }
}

pub fn client() -> Result<Client, CanonicalError> {
    client_builder().build().map_err(network_error)
}

fn client_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .danger_accept_invalid_certs(tls_settings::insecure_skip_verify())
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(60))
}

pub fn network_error(error: reqwest::Error) -> CanonicalError {
    asr_error(
        if error.is_timeout() {
            "timeout"
        } else {
            "network_error"
        },
        "ASR HTTP operation failed; submission may have reached the server",
        false,
    )
}

pub async fn json_response(mut response: Response, limit: usize) -> Result<Value, CanonicalError> {
    if !response.status().is_success() {
        return Err(super::http_json::upstream_status_error(
            Operation::SpeechToText,
            response.status().as_u16() as i32,
            None,
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(asr_error(
                "invalid_response",
                "ASR response exceeds size limit",
                false,
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| asr_error("invalid_response", "invalid ASR JSON response", false))
}

/// Only the explicitly configured API origin may use private addresses.
/// 仅显式配置的 API origin 可使用私有地址。
/// Pin external DNS results, reject private addresses, and never follow redirects.
/// 固定外部 DNS 结果，拒绝私有地址且不跟随重定向。
pub async fn resource_client(
    resource: &str,
    api_base: &str,
) -> Result<(Client, Url), CanonicalError> {
    let invalid = || {
        asr_error(
            "unsafe_resource_url",
            "invalid or non-public ASR resource URL",
            false,
        )
    };
    let url = Url::parse(resource).map_err(|_| invalid())?;
    let base = Url::parse(api_base).map_err(|_| invalid())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !matches!(url.scheme(), "http" | "https")
    {
        return Err(invalid());
    }
    if url.origin() == base.origin() {
        return Ok((client()?, url));
    }
    if url.scheme() != "https" {
        return Err(invalid());
    }
    let host = url.host_str().ok_or_else(invalid)?;
    let port = url.port_or_known_default().ok_or_else(invalid)?;
    let addresses: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| invalid())?
        .collect();
    if addresses.is_empty() || addresses.iter().any(|a| !is_public(a.ip())) {
        return Err(invalid());
    }
    let client = client_builder()
        .no_proxy()
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(network_error)?;
    Ok((client, url))
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, _, _] = ip.octets();
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_broadcast()
                && !ip.is_documentation()
                && !ip.is_multicast()
                && !ip.is_unspecified()
                && a != 0
                && a < 224
                && !(a == 100 && (64..=127).contains(&b))
                && !(a == 198 && (b == 18 || b == 19))
                && !(a == 192 && b == 0)
        }
        IpAddr::V6(ip) => {
            // Restrict to global unicast and exclude transition/documentation ranges.
            // 仅允许全球单播，排除转换与文档地址段。
            let s = ip.segments();
            s[0] & 0xe000 == 0x2000
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8))
        }
    }
}
