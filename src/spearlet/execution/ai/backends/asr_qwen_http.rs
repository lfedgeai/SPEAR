//! Qwen native HTTP ASR: Filetrans upload, single submission, polling and result download.
//! Qwen 原生 HTTP ASR：Filetrans 上传、单次提交、轮询和结果下载。

use super::{asr_transport, http_json, qwen_temporary_upload, BackendAdapter, InvocationFuture};
use crate::proto::sms::BackendSpec;
use crate::spearlet::ai::credential_resolver::CredentialResolver;
use crate::spearlet::execution::ai::{
    audio::{
        asr_error, QwenAsrHttpParameters, DEFAULT_TRANSCRIPTION_TIMEOUT_MS,
        MAX_TRANSCRIPTION_TIMEOUT_MS,
    },
    ir::{AiRequest, AiResponse, CanonicalError, Payload},
};
use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone)]
pub struct QwenAsrHttpBackend {
    spec: BackendSpec,
    resolver: Option<CredentialResolver>,
}

impl QwenAsrHttpBackend {
    pub fn from_spec(spec: &BackendSpec, resolver: Option<&CredentialResolver>) -> Self {
        Self {
            spec: spec.clone(),
            resolver: resolver.cloned(),
        }
    }

    async fn transcribe(&self, req: &AiRequest) -> Result<AiResponse, CanonicalError> {
        req.validate_basic()?;
        let Payload::SpeechToText(payload) = &req.payload else {
            return Err(asr_error(
                "unsupported_operation",
                "Filetrans requires speech_to_text",
                false,
            ));
        };
        let audio = payload
            .audio
            .as_ref()
            .ok_or_else(|| asr_error("invalid_audio", "file audio is required", false))?;
        audio.validate()?;
        if payload.sample_rate.is_some() {
            return Err(asr_error(
                "invalid_request",
                "file sample rate comes from its container",
                false,
            ));
        }
        let model = if self.spec.model.trim().is_empty() {
            payload.model.as_deref().unwrap_or("")
        } else {
            &self.spec.model
        };
        if model.trim().is_empty() {
            return Err(asr_error("invalid_request", "model is required", false));
        }
        let parameters: QwenAsrHttpParameters = req
            .extra
            .get("asr_parameters")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| asr_error("invalid_request", "invalid Filetrans parameters", false))?
            .unwrap_or_default();
        parameters.validate()?;
        let timeout = req.timeout_ms.unwrap_or(DEFAULT_TRANSCRIPTION_TIMEOUT_MS);
        if timeout == 0 || timeout > MAX_TRANSCRIPTION_TIMEOUT_MS {
            return Err(asr_error("invalid_request", "invalid ASR deadline", false));
        }
        let token = asr_transport::credential(&self.spec, self.resolver.as_ref())?;
        let client = asr_transport::client()?;
        let mut submission_started = false;
        let flow = async {
            let url = qwen_temporary_upload::upload(
                &client,
                &self.spec.base_url,
                model,
                token.as_deref(),
                audio.clone(),
            )
            .await?;
            submission_started = true;
            let id = self
                .submit(&client, token.as_deref(), model, &url, &parameters)
                .await?;
            let result_url = self.wait_for_result(&client, token.as_deref(), &id).await?;
            let (download, url) =
                asr_transport::resource_client(&result_url, &self.spec.base_url).await?;
            let result = asr_transport::json_response(
                download
                    .get(url)
                    .send()
                    .await
                    .map_err(asr_transport::network_error)?,
                8 * 1024 * 1024,
            )
            .await?;
            self.final_response(req, model, &id, result)
        };
        tokio::time::timeout(Duration::from_millis(timeout), flow)
            .await
            .map_err(|_| {
                asr_error(
                    "timeout",
                    "Filetrans deadline exceeded; upstream task may still be running",
                    false,
                )
            })?
            .map_err(|mut error| {
                // Retrying the whole invocation may duplicate an accepted, billable task.
                // 重试整个调用可能重复创建已被接受的计费任务。
                if submission_started {
                    error.retryable = false;
                }
                error
            })
    }

    async fn submit(
        &self,
        client: &Client,
        token: Option<&str>,
        model: &str,
        url: &str,
        parameters: &QwenAsrHttpParameters,
    ) -> Result<String, CanonicalError> {
        let mut submit = client.post(http_json::join_url(&self.spec.base_url, "services/audio/asr/transcription"))
            .header("X-DashScope-Async", "enable")
            .header("X-DashScope-OssResourceResolve", "enable")
            .json(&json!({"model":model, "input":{"file_urls":[url]}, "parameters":parameters.wire_value()}));
        if let Some(token) = token {
            submit = submit.bearer_auth(token);
        }
        // No submit retries: a transport failure can still mean the billable task was accepted.
        // 不重试提交：传输失败也可能意味着计费任务已被接受。
        let submitted = asr_transport::json_response(
            submit.send().await.map_err(asr_transport::network_error)?,
            64 * 1024,
        )
        .await?;
        submitted
            .pointer("/output/task_id")
            .and_then(Value::as_str)
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
            .map(str::to_owned)
            .ok_or_else(|| {
                asr_error(
                    "invalid_response",
                    "missing or invalid Filetrans task id",
                    false,
                )
            })
    }

    fn final_response(
        &self,
        req: &AiRequest,
        model: &str,
        id: &str,
        result: Value,
    ) -> Result<AiResponse, CanonicalError> {
        let transcripts = result["transcripts"]
            .as_array()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| asr_error("invalid_response", "missing transcripts", false))?;
        let text = transcripts
            .iter()
            .map(|v| {
                v["text"]
                    .as_str()
                    .ok_or_else(|| asr_error("invalid_response", "missing transcript text", false))
            })
            .collect::<Result<Vec<_>, _>>()?
            .join("\n");
        let meta = http_json::build_backend_response_metadata(
            &self.spec.name,
            Some(&self.spec.provider_name),
            Some(&self.spec.api_profile),
            Some(model),
            Some(&self.spec.base_url),
            None,
        );
        // Preserve structured transcripts, but never expose temporary input/result URLs.
        // 保留结构化转写，但不暴露临时输入和结果 URL。
        Ok(http_json::build_json_payload_response(
            req,
            &self.spec.name,
            json!({"text":text,"model":model,"transcripts":transcripts,"task_id":id}),
            Vec::new(),
            Some(meta),
        ))
    }

    async fn wait_for_result(
        &self,
        client: &Client,
        token: Option<&str>,
        id: &str,
    ) -> Result<String, CanonicalError> {
        loop {
            let mut query = client.get(http_json::join_url(
                &self.spec.base_url,
                &format!("tasks/{id}"),
            ));
            if let Some(token) = token {
                query = query.bearer_auth(token);
            }
            let value = asr_transport::json_response(
                query.send().await.map_err(asr_transport::network_error)?,
                256 * 1024,
            )
            .await?;
            match value.pointer("/output/task_status").and_then(Value::as_str) {
                Some("PENDING" | "RUNNING") => tokio::time::sleep(Duration::from_secs(3)).await,
                Some("SUCCEEDED") => {
                    let results = value
                        .pointer("/output/results")
                        .and_then(Value::as_array)
                        .filter(|v| v.len() == 1)
                        .ok_or_else(|| {
                            asr_error("invalid_response", "expected one Filetrans result", false)
                        })?;
                    if results[0]["subtask_status"] != "SUCCEEDED" {
                        return Err(asr_error(
                            "transcription_failed",
                            "Filetrans audio subtask failed",
                            false,
                        ));
                    }
                    return results[0]["transcription_url"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            asr_error("invalid_response", "missing transcription URL", false)
                        });
                }
                Some("FAILED" | "CANCELED" | "CANCELLED" | "UNKNOWN") => {
                    return Err(asr_error(
                        "transcription_failed",
                        "Filetrans task failed, cancelled or unavailable",
                        false,
                    ))
                }
                _ => {
                    return Err(asr_error(
                        "invalid_response",
                        "unknown Filetrans task state",
                        false,
                    ))
                }
            }
        }
    }
}

impl BackendAdapter for QwenAsrHttpBackend {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn invoke<'a>(&'a self, req: &'a AiRequest) -> InvocationFuture<'a> {
        Box::pin(self.transcribe(req))
    }
}
