//! Model/account-bound temporary upload; never forward the API key to OSS.
//! 绑定模型/账号的临时上传，绝不向 OSS 转发 API Key。

use super::{
    asr_transport::{json_response, network_error, resource_client},
    http_json::join_url,
};
use crate::spearlet::execution::ai::{
    audio::{asr_error, AudioFile},
    ir::CanonicalError,
};
use reqwest::Client;
use serde::Deserialize;

#[derive(Deserialize)]
struct UploadPolicy {
    upload_host: String,
    upload_dir: String,
    policy: String,
    signature: String,
    oss_access_key_id: String,
    x_oss_object_acl: String,
    x_oss_forbid_overwrite: String,
    max_file_size_mb: u64,
    expire_in_seconds: u64,
}

pub async fn upload(
    client: &Client,
    base_url: &str,
    model: &str,
    token: Option<&str>,
    audio: AudioFile,
) -> Result<String, CanonicalError> {
    let mut request = client
        .get(join_url(base_url, "uploads"))
        .query(&[("action", "getPolicy"), ("model", model)]);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let value = json_response(request.send().await.map_err(network_error)?, 64 * 1024).await?;
    let policy: UploadPolicy = serde_json::from_value(value["data"].clone())
        .map_err(|_| asr_error("invalid_response", "invalid upload policy", false))?;
    if policy.expire_in_seconds == 0
        || policy.upload_dir.is_empty()
        || policy
            .upload_dir
            .split('/')
            .any(|p| matches!(p, "." | ".."))
        || policy.upload_dir.contains(['?', '#', '\\'])
        || audio.bytes.len() as u64 > policy.max_file_size_mb.saturating_mul(1_000_000)
    {
        return Err(asr_error(
            "invalid_upload_policy",
            "upload policy cannot accept this file",
            false,
        ));
    }
    let file_name = format!("{}.{}", uuid::Uuid::new_v4(), audio.format.extension());
    let key = format!("{}/{}", policy.upload_dir.trim_end_matches('/'), file_name);
    let part = reqwest::multipart::Part::bytes(audio.bytes)
        .file_name(file_name)
        .mime_str(audio.format.mime_type())
        .map_err(|_| asr_error("invalid_audio", "invalid audio media type", false))?;
    // The file must be the final form field. All preceding values come from policy.
    // file 必须是最后一个表单字段，前面的值均来自上传凭证。
    let form = reqwest::multipart::Form::new()
        .text("OSSAccessKeyId", policy.oss_access_key_id)
        .text("Signature", policy.signature)
        .text("policy", policy.policy)
        .text("x-oss-object-acl", policy.x_oss_object_acl)
        .text("x-oss-forbid-overwrite", policy.x_oss_forbid_overwrite)
        .text("key", key.clone())
        .text("success_action_status", "200")
        .part("file", part);
    let (upload_client, url) = resource_client(&policy.upload_host, base_url).await?;
    let response = upload_client
        .post(url)
        .multipart(form)
        .send()
        .await
        .map_err(network_error)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(asr_error(
            "upload_failed",
            "temporary audio upload failed",
            false,
        ));
    }
    Ok(format!("oss://{key}"))
}
