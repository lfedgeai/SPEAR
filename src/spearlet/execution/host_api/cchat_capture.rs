//! Detached chat capture context; no FD-table or mutable runtime-scope ownership.
//! 独立 chat capture 上下文，不持有 FD 表或可变 runtime scope。

use super::cchat::redact_canonical_request_for_log;
use super::{core::ArtifactCaptureState, DefaultHostApi};
use crate::spearlet::execution::ai::{
    debug_capture::{
        drain_backend_invocation_debug_captures, BackendInvocationDebugCapture,
        DEBUG_CAPTURE_SCOPE_META_KEY,
    },
    ir::{AiRequest, BackendResponseMetadata, ResultPayload},
};
use crate::spearlet::execution::archive::{ArchiveArtifact, ExecutionArchiveWriter};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};

/// Own unique request/capture identity and discard unarchived captures on cancellation.
/// 持有唯一请求/capture 标识，在取消时清理尚未归档的 capture。
pub(super) struct CapturedRequest(pub AiRequest);

impl CapturedRequest {
    pub fn new(mut request: AiRequest) -> Self {
        request.request_id = uuid::Uuid::new_v4().to_string();
        request.meta.insert(
            DEBUG_CAPTURE_SCOPE_META_KEY.into(),
            request.request_id.clone(),
        );
        Self(request)
    }
}

impl Drop for CapturedRequest {
    fn drop(&mut self) {
        let _ = drain_backend_invocation_debug_captures(&self.0);
    }
}

#[derive(Clone, Debug)]
struct ExecutionCaptureContext {
    execution_id: String,
    capture_seq: u64,
    metadata: HashMap<String, String>,
}

pub(super) struct ChatCapture {
    execution_id: Option<String>,
    archive_writer: Option<Arc<dyn ExecutionArchiveWriter>>,
    artifact_capture_state: Arc<Mutex<ArtifactCaptureState>>,
}

impl ChatCapture {
    pub(super) fn new(host: &DefaultHostApi) -> Self {
        Self {
            execution_id: host.resolved_execution_id(),
            archive_writer: host.archive_writer.clone(),
            artifact_capture_state: host.artifact_capture_state.clone(),
        }
    }

    fn next_execution_artifact_capture_seq(&self, execution_id: &str) -> u64 {
        let mut state = self.artifact_capture_state.lock();
        if state.execution_id.as_deref() != Some(execution_id) {
            state.execution_id = Some(execution_id.to_string());
            state.next_seq = 1;
        }
        let seq = state.next_seq.max(1);
        state.next_seq = seq.saturating_add(1);
        seq
    }

    /// Allocate one execution-local capture context shared by all artifacts of the same backend call.
    /// 为同一次 backend 调用分配一个 execution 内 capture 上下文，供所有 artifact 共享。
    fn cchat_begin_capture(
        &self,
        mut capture_metadata: HashMap<String, String>,
    ) -> Option<ExecutionCaptureContext> {
        let execution_id = self.execution_id.clone()?;
        let capture_seq = self.next_execution_artifact_capture_seq(&execution_id);
        let captured_at_ms = chrono::Utc::now().timestamp_millis();
        capture_metadata.insert("capture_index".to_string(), capture_seq.to_string());
        capture_metadata.insert("captured_at_ms".to_string(), captured_at_ms.to_string());
        Some(ExecutionCaptureContext {
            execution_id,
            capture_seq,
            metadata: capture_metadata,
        })
    }

    /// Persist one execution capture artifact through the archive writer.
    /// 通过 archive writer 持久化一份 execution capture artifact。
    async fn cchat_put_capture_artifact(
        &self,
        context: &ExecutionCaptureContext,
        layer: &str,
        file_name: &str,
        content_type: Option<String>,
        content_encoding: Option<String>,
        mut artifact_metadata: HashMap<String, String>,
        body: Vec<u8>,
    ) {
        let Some(archive_writer) = self.archive_writer.as_ref() else {
            return;
        };
        artifact_metadata.extend(context.metadata.clone());
        artifact_metadata.insert("layer".to_string(), layer.to_string());
        let artifact = ArchiveArtifact {
            path: format!(
                "backend_calls/capture-{}/{}",
                context.capture_seq, file_name
            ),
            content_type,
            content_encoding,
            metadata: artifact_metadata,
            body,
        };
        if let Err(error) = archive_writer
            .put_artifact(&context.execution_id, artifact)
            .await
        {
            tracing::warn!(
                execution_id = %context.execution_id,
                capture_seq = context.capture_seq,
                layer,
                error = %error,
                "cchat capture artifact persistence failed"
            );
        }
    }

    /// Persist one semantic backend-call artifact for the current execution when archive storage
    /// is available.
    /// 当 archive 存储可用时，为当前 execution 持久化一份 backend call 的 semantic artifact。
    async fn cchat_put_semantic_artifact(
        &self,
        context: &ExecutionCaptureContext,
        req: &AiRequest,
        backend: &str,
        backend_meta: Option<&BackendResponseMetadata>,
        result: &ResultPayload,
    ) {
        let body = match serde_json::to_vec(&json!({
            "request": redact_canonical_request_for_log(req),
            "response": {
                "backend": backend,
                "backend_meta": backend_meta,
                "result": result,
            },
            "capture": &context.metadata,
        })) {
            Ok(body) => body,
            Err(error) => {
                tracing::warn!(error = %error, "cchat semantic artifact serialization failed");
                return;
            }
        };
        self.cchat_put_capture_artifact(
            context,
            "semantic",
            "semantic.json",
            Some("application/json".to_string()),
            None,
            HashMap::new(),
            body,
        )
        .await;
    }

    /// Persist transport/request/response/error artifacts for one backend invocation debug capture.
    /// 为一次 backend 调用的 debug capture 持久化 transport/request/response/error 分层 artifact。
    async fn cchat_put_transport_capture_artifacts(
        &self,
        context: &ExecutionCaptureContext,
        capture: &BackendInvocationDebugCapture,
    ) {
        let request_path = format!("backend_calls/capture-{}/request.json", context.capture_seq);
        let response_path_json = format!(
            "backend_calls/capture-{}/response.json",
            context.capture_seq
        );
        let response_path_bin =
            format!("backend_calls/capture-{}/response.bin", context.capture_seq);
        if let Some(body) = capture.request.json_body.as_ref() {
            if let Ok(bytes) = serde_json::to_vec(body) {
                self.cchat_put_capture_artifact(
                    context,
                    "request",
                    "request.json",
                    Some("application/json".to_string()),
                    None,
                    HashMap::new(),
                    bytes,
                )
                .await;
            }
        }

        let mut transport_json = json!({
            "backend": capture.backend_metadata(),
            "request": {
                "method": &capture.request.method,
                "url": &capture.request.url,
                "headers": &capture.request.headers,
                "body_artifact_path": request_path,
            },
            "capture": &context.metadata,
        });

        if let Some(response) = capture.response.as_ref() {
            let response_content_type = response.headers.get("content-type").cloned();
            let response_is_json = response_content_type
                .as_deref()
                .map(|value| value.contains("json"))
                .unwrap_or(false)
                || serde_json::from_slice::<Value>(&response.body).is_ok();
            let response_artifact_path = if response_is_json {
                response_path_json.clone()
            } else {
                response_path_bin.clone()
            };
            if let Some(obj) = transport_json.as_object_mut() {
                obj.insert(
                    "response".to_string(),
                    json!({
                        "status": response.status,
                        "headers": response.headers,
                        "body_artifact_path": response_artifact_path,
                        "size_bytes": response.body.len(),
                    }),
                );
            }
            self.cchat_put_capture_artifact(
                context,
                "response",
                if response_is_json {
                    "response.json"
                } else {
                    "response.bin"
                },
                if response_is_json {
                    Some(response_content_type.unwrap_or_else(|| "application/json".to_string()))
                } else {
                    Some(
                        response_content_type
                            .unwrap_or_else(|| "application/octet-stream".to_string()),
                    )
                },
                None,
                HashMap::new(),
                response.body.clone(),
            )
            .await;
        }

        if let Some(error) = capture.error.as_ref() {
            if let Some(obj) = transport_json.as_object_mut() {
                obj.insert("error".to_string(), json!(error));
            }
            let error_body = match serde_json::to_vec(&json!({
                "backend": capture.backend_metadata(),
                "error": error,
                "capture": &context.metadata,
            })) {
                Ok(body) => body,
                Err(_) => Vec::new(),
            };
            if !error_body.is_empty() {
                self.cchat_put_capture_artifact(
                    context,
                    "error",
                    "error.json",
                    Some("application/json".to_string()),
                    None,
                    HashMap::new(),
                    error_body,
                )
                .await;
            }
        }

        if let Ok(transport_body) = serde_json::to_vec(&transport_json) {
            self.cchat_put_capture_artifact(
                context,
                "transport",
                "transport.json",
                Some("application/json".to_string()),
                None,
                HashMap::new(),
                transport_body,
            )
            .await;
        }
    }

    /// Persist a best-effort error artifact even when no adapter transport capture is available.
    /// 即使没有 adapter transport capture，也尽力持久化一份 error artifact。
    async fn cchat_put_error_artifact(
        &self,
        context: &ExecutionCaptureContext,
        req: &AiRequest,
        capture: Option<&BackendInvocationDebugCapture>,
        message: &str,
    ) {
        let Ok(body) = serde_json::to_vec(&json!({
            "request": redact_canonical_request_for_log(req),
            "backend": capture.map(BackendInvocationDebugCapture::backend_metadata),
            "error": {
                "message": message,
            },
            "capture": &context.metadata,
        })) else {
            return;
        };
        self.cchat_put_capture_artifact(
            context,
            "error",
            "error.json",
            Some("application/json".to_string()),
            None,
            HashMap::new(),
            body,
        )
        .await;
    }

    /// Persist all capture layers for one successful backend invocation.
    /// 为一次成功的 backend 调用持久化所有 capture 分层 artifact。
    pub(super) async fn cchat_persist_success_capture_layers(
        &self,
        req: &AiRequest,
        backend: &str,
        backend_meta: Option<&BackendResponseMetadata>,
        result: &ResultPayload,
        capture_metadata: HashMap<String, String>,
    ) {
        let captures = drain_backend_invocation_debug_captures(req);
        if captures.is_empty() {
            let Some(context) = self.cchat_begin_capture(capture_metadata) else {
                return;
            };
            self.cchat_put_semantic_artifact(&context, req, backend, backend_meta, result)
                .await;
            return;
        }

        for (ordinal, capture) in captures.iter().enumerate() {
            let mut context_metadata = capture_metadata.clone();
            if ordinal > 0 {
                context_metadata.insert(
                    "transport_capture_ordinal".to_string(),
                    (ordinal + 1).to_string(),
                );
            }
            let Some(context) = self.cchat_begin_capture(context_metadata) else {
                continue;
            };
            self.cchat_put_transport_capture_artifacts(&context, capture)
                .await;
            if ordinal == 0 {
                self.cchat_put_semantic_artifact(&context, req, backend, backend_meta, result)
                    .await;
            }
        }
    }

    /// Persist all capture layers for one failed backend invocation.
    /// 为一次失败的 backend 调用持久化所有 capture 分层 artifact。
    pub(super) async fn cchat_persist_error_capture_layers(
        &self,
        req: &AiRequest,
        error_message: &str,
        capture_metadata: HashMap<String, String>,
    ) {
        let captures = drain_backend_invocation_debug_captures(req);
        if captures.is_empty() {
            let Some(context) = self.cchat_begin_capture(capture_metadata) else {
                return;
            };
            self.cchat_put_error_artifact(&context, req, None, error_message)
                .await;
            return;
        }

        for capture in captures.iter() {
            let Some(context) = self.cchat_begin_capture(capture_metadata.clone()) else {
                continue;
            };
            self.cchat_put_transport_capture_artifacts(&context, capture)
                .await;
            // Do not overwrite the adapter's structured error with a generic fallback.
            // 不使用通用兜底覆盖 adapter 提供的结构化错误。
            if capture.error.is_none() {
                self.cchat_put_error_artifact(&context, req, Some(capture), error_message)
                    .await;
            }
        }
    }
}
