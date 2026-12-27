//! OpenAI-compatible multipart transcription, separate from chat and realtime ASR.
//! OpenAI 兼容的 multipart 转写，与聊天和实时 ASR 分离。

use serde_json::{json, Value};
use std::time::Duration;

use super::http_json::{
    build_backend_response_metadata, build_json_payload_response, join_url,
    parse_json_response_body, upstream_status_error,
};
use super::BackendAdapter;
use crate::ai_backend_types::ApiProfile;
use crate::proto::sms::BackendSpec;
use crate::spearlet::ai::credential_resolver::CredentialResolver;
use crate::spearlet::ai::tls_settings;
use crate::spearlet::execution::ai::audio::{asr_error, AudioFile, MAX_TRANSCRIPTION_TIMEOUT_MS};
use crate::spearlet::execution::ai::ir::{
    AiRequest, AiResponse, CanonicalError, Operation, Payload,
};

const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

pub struct OpenAiAsrHttpBackend {
    spec: BackendSpec,
    resolver: Option<CredentialResolver>,
}

impl OpenAiAsrHttpBackend {
    pub fn from_spec(spec: &BackendSpec, resolver: Option<&CredentialResolver>) -> Self {
        Self {
            spec: spec.clone(),
            resolver: resolver.cloned(),
        }
    }

    async fn transcribe(&self, req: &AiRequest) -> Result<AiResponse, CanonicalError> {
        req.validate_basic()?;
        if req.extra.contains_key("asr_parameters") {
            return Err(asr_error(
                "invalid_request",
                "Filetrans parameters require a Filetrans backend",
                false,
            ));
        }
        let Payload::SpeechToText(payload) = &req.payload else {
            return Err(asr_error(
                "unsupported_operation",
                "file ASR requires speech_to_text",
                false,
            ));
        };
        let audio = payload
            .audio
            .as_ref()
            .ok_or_else(|| asr_error("invalid_audio", "file audio is required", false))?;
        audio.validate()?;
        if ApiProfile::parse(&self.spec.api_profile) != ApiProfile::AsrOpenAiHttp {
            return Err(asr_error(
                "unsupported_profile",
                "multipart transcription requires asr_openai_http",
                false,
            ));
        }
        if payload.sample_rate.is_some() {
            return Err(asr_error(
                "invalid_request",
                "file sample rate is encoded in the audio container",
                false,
            ));
        }
        let model = if self.spec.model.trim().is_empty() {
            payload.model.as_deref().unwrap_or("").trim()
        } else {
            self.spec.model.trim()
        };
        if model.is_empty() {
            return Err(asr_error("invalid_request", "model is required", false));
        }
        let timeout_ms = req
            .timeout_ms
            .unwrap_or(super::super::audio::DEFAULT_TRANSCRIPTION_TIMEOUT_MS);
        if timeout_ms == 0 || timeout_ms > MAX_TRANSCRIPTION_TIMEOUT_MS {
            return Err(asr_error(
                "invalid_request",
                "timeout must be 1..=1800000 ms",
                false,
            ));
        }
        let token = super::asr_transport::credential(&self.spec, self.resolver.as_ref())?;
        let base_url = self.spec.base_url.clone();
        let audio = audio.clone();
        let request_model = model.to_owned();
        let raw = send_audio(&base_url, request_model, audio, token, timeout_ms).await?;
        let parsed = parse_json_response_body(Operation::SpeechToText, 200, &raw)?;
        let text = parsed.get("text").and_then(Value::as_str).ok_or_else(|| {
            asr_error(
                "invalid_response",
                "final transcription text is missing",
                false,
            )
        })?;
        // Silence may legitimately produce empty text; a missing text field is not success.
        // 静音可以合法返回空文本，但缺少 text 字段不算成功。
        let result = json!({ "text": text, "model": model });
        let meta = build_backend_response_metadata(
            &self.spec.name,
            Some(&self.spec.provider_name),
            Some(&self.spec.api_profile),
            Some(model),
            Some(&self.spec.base_url),
            None,
        );
        Ok(build_json_payload_response(
            req,
            &self.spec.name,
            result,
            raw,
            Some(meta),
        ))
    }
}

impl BackendAdapter for OpenAiAsrHttpBackend {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn supports_request(&self, req: &AiRequest) -> bool {
        !req.extra.contains_key("asr_parameters")
    }

    fn invoke<'a>(&'a self, req: &'a AiRequest) -> super::InvocationFuture<'a> {
        Box::pin(self.transcribe(req))
    }
}

async fn send_audio(
    base_url: &str,
    model: String,
    audio: AudioFile,
    token: Option<String>,
    timeout_ms: u64,
) -> Result<Vec<u8>, CanonicalError> {
    // Never forward credentials or recorded audio through an upstream redirect.
    // 不通过上游重定向转发凭据或录音。
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(tls_settings::insecure_skip_verify())
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(timeout_ms))
        .build()
        .map_err(|_| asr_error("network_error", "cannot build ASR HTTP client", false))?;
    let part = reqwest::multipart::Part::bytes(audio.bytes)
        .file_name(format!("audio.{}", audio.format.extension()))
        .mime_str(audio.format.mime_type())
        .map_err(|_| asr_error("invalid_audio", "invalid audio media type", false))?;
    let mut request = client
        .post(join_url(base_url, "audio/transcriptions"))
        .multipart(
            reqwest::multipart::Form::new()
                .text("model", model)
                .text("response_format", "json")
                .part("file", part),
        );
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    // The deadline covers upload and response collection, including slow chunked bodies.
    // 截止时间覆盖上传和响应收集，包括缓慢的分块响应体。
    tokio::time::timeout(Duration::from_millis(timeout_ms), async {
        let mut response = request.send().await.map_err(network_error)?;
        if !response.status().is_success() {
            // Upstream messages can echo audio/credentials. Keep errors structural.
            // 上游消息可能回显音频或凭据，错误仅保留结构化状态。
            return Err(upstream_status_error(
                Operation::SpeechToText,
                response.status().as_u16() as i32,
                None,
            ));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(network_error)? {
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(asr_error(
                    "invalid_response",
                    "ASR response exceeds 1 MiB",
                    false,
                ));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    })
    .await
    .map_err(|_| asr_error("timeout", "ASR request deadline exceeded", true))?
}

fn network_error(error: reqwest::Error) -> CanonicalError {
    if error.is_timeout() {
        asr_error("timeout", "ASR request deadline exceeded", true)
    } else {
        asr_error("network_error", "ASR HTTP request failed", true)
    }
}
