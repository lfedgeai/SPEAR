use super::errno::{EACCES, EBADF, EINVAL, EIO};
use crate::proto::sms::{McpServerRecord, McpTransport};
use crate::spearlet::execution::ai::debug_capture::{
    drain_backend_invocation_debug_captures, BackendInvocationDebugCapture,
    DEBUG_CAPTURE_SCOPE_META_KEY,
};
use crate::spearlet::execution::ai::ir::{
    BackendResponseMetadata, CanonicalRequestEnvelope, Payload, ResultPayload,
};
use crate::spearlet::execution::ai::ir::{ChatMessage, ToolCall};
use crate::spearlet::execution::ai::normalize::chat::normalize_cchat_session;
use crate::spearlet::execution::archive::ArchiveArtifact;
use crate::spearlet::execution::host_api::iface::SpearHostApi;
use crate::spearlet::execution::host_api::DefaultHostApi;
use crate::spearlet::execution::hostcall::types::{
    ChatResponseState, ChatSessionState, FdEntry, FdFlags, FdInner, FdKind, PollEvents,
};
use crate::spearlet::mcp::budgets::clamp_mcp_list_tools_timeout_ms;
use crate::spearlet::mcp::client::RequestScopedClient;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::spearlet::mcp::policy::{
    decide_mcp_exec_for_target, present_openai_mcp_tools, resolve_mcp_tool_target,
    McpSessionParams, McpToolCallCatalog,
};
use crate::spearlet::mcp::task_subset::{task_default_session_params, McpTaskPolicy};
use crate::spearlet::param_keys::{chat as chat_keys, mcp as mcp_keys};

/// Default max auto tool-call loop iterations when the caller does not provide one.
/// 当调用方未显式提供时，自动 tool-call 循环使用的默认最大迭代次数。
const DEFAULT_CCHAT_MAX_ITERATIONS: u64 = 32;

#[derive(Clone, Debug)]
struct ExecutionCaptureContext {
    execution_id: String,
    capture_seq: u64,
    metadata: HashMap<String, String>,
}

fn redact_canonical_request_for_log(req: &CanonicalRequestEnvelope) -> CanonicalRequestEnvelope {
    let mut out = req.clone();

    for (k, v) in out.meta.iter_mut() {
        if should_redact_key(k) {
            *v = "***".to_string();
        }
    }

    for (k, v) in out.extra.iter_mut() {
        redact_value_by_key(k, v);
    }

    match &mut out.payload {
        Payload::ChatCompletions(p) => {
            for (k, v) in p.params.iter_mut() {
                redact_value_by_key(k, v);
            }
        }
        Payload::Embeddings(_) => {}
        Payload::ImageGeneration(_) => {}
        Payload::SpeechToText(_) => {}
        Payload::TextToSpeech(_) => {}
    }

    out
}

fn should_redact_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.contains("api_key")
        || k.contains("apikey")
        || k.contains("authorization")
        || k == "auth"
        || k.ends_with("_token")
        || k.contains("token")
        || k.contains("secret")
        || k.contains("password")
        || k.contains("cookie")
}

fn should_redact_header_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "authorization" || n == "cookie" || n == "x-api-key" || n.ends_with("-token")
}

fn redact_value_by_key(key: &str, v: &mut Value) {
    if should_redact_key(key) {
        *v = Value::String("***".to_string());
        return;
    }

    if key.eq_ignore_ascii_case("headers") {
        if let Value::Object(obj) = v {
            for (hk, hv) in obj.iter_mut() {
                if should_redact_header_name(hk) {
                    *hv = Value::String("***".to_string());
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct ChatSessionSnapshot {
    pub fd: i32,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<(i32, String)>,
    pub params: HashMap<String, serde_json::Value>,
    pub mcp: McpSessionParams,
}

#[derive(Clone, Debug)]
struct InjectedMcpToolsSnapshot {
    snapshot: ChatSessionSnapshot,
    mcp_tool_catalog: McpToolCallCatalog,
}

struct ScopedMcpClient {
    client: RequestScopedClient,
}

impl ScopedMcpClient {
    fn new() -> Self {
        Self {
            client: RequestScopedClient::default(),
        }
    }

    /// Close any transport-level MCP sessions before the host call returns so stateful servers do
    /// not accumulate abandoned request-local sessions.
    /// 在 host call 返回前关闭 transport 级 MCP session，避免有状态 server 积累被遗弃的
    /// 请求级 session。
    async fn shutdown(&mut self) {
        if !self.client.requires_shutdown() {
            return;
        }
        self.client.shutdown().await;
    }

    async fn list_tools(
        &mut self,
        server: &McpServerRecord,
    ) -> Result<Vec<serde_json::Value>, String> {
        self.client.list_tools(server).await
    }

    async fn call_tool(
        &mut self,
        server: &McpServerRecord,
        tool_name: &str,
        args_json: &str,
    ) -> Result<serde_json::Value, String> {
        self.client.call_tool(server, tool_name, args_json).await
    }
}

#[derive(Clone, Debug, Default)]
struct ToolCallRoutingContinuation {
    pinned_backend: Option<String>,
}

impl ToolCallRoutingContinuation {
    /// Reuse the selected backend across one auto tool-call loop so follow-up turns keep
    /// provider/model behavior stable without leaking this affinity outside the current request.
    /// 在一次自动 tool-call 循环内复用已选 backend，使后续轮次保持稳定的 provider/model
    /// 行为，同时避免把这种亲和性泄漏到当前请求链路之外。
    fn apply(&self, req: &mut CanonicalRequestEnvelope) {
        if req.routing.backend.is_none() && req.routing.pinned_backend.is_none() {
            req.routing.pinned_backend = self.pinned_backend.clone();
        }
    }

    /// Pin the first routed backend for the rest of the tool-capable continuation.
    /// 为剩余的 tool 续写链路固定第一次路由选中的 backend。
    fn observe_backend(&mut self, request_has_tools: bool, backend: &str) {
        if request_has_tools && self.pinned_backend.is_none() && !backend.trim().is_empty() {
            self.pinned_backend = Some(backend.to_string());
        }
    }
}

/// Convert MCP transport enum values into stable JSON strings for WASM discovery APIs.
/// 将 MCP transport 枚举转换为稳定的 JSON 字符串，供 WASM 发现类接口使用。
fn mcp_transport_name(transport: i32) -> &'static str {
    match McpTransport::try_from(transport).unwrap_or(McpTransport::Unspecified) {
        McpTransport::Stdio => "stdio",
        McpTransport::StreamableHttp => "streamable_http",
        McpTransport::Unspecified => "unspecified",
    }
}

/// Build a task/session-scoped MCP discovery view so WASM can inspect usable servers without
/// depending on SMS or Web Admin APIs directly.
/// 构造 task/session 作用域下的 MCP 发现视图，让 WASM 可以直接查看当前可用 server，
/// 无需直接依赖 SMS 或 Web Admin API。
///
/// This view only reports registry-backed external MCP servers. Builtin providers such as `core`
/// are injected separately at runtime and therefore do not appear in this registry snapshot.
/// 该视图只返回由 registry 管理的外部 MCP server。像 `core` 这样的 builtin provider
/// 会在运行时单独注入，因此不会出现在这个 registry 快照里。
fn available_mcp_servers_json(
    registry_available: bool,
    servers: &[McpServerRecord],
    task_policy: Option<&McpTaskPolicy>,
    session: &McpSessionParams,
) -> Value {
    let task_policy_applied = task_policy.is_some();
    let mut allowed_ids = task_policy
        .map(|policy| {
            if !policy.enabled {
                Vec::new()
            } else {
                policy.allowed_server_ids.clone()
            }
        })
        .unwrap_or_else(|| {
            servers
                .iter()
                .map(|server| server.server_id.clone())
                .collect::<Vec<_>>()
        });
    allowed_ids.sort();
    allowed_ids.dedup();
    let allowed_set = allowed_ids
        .iter()
        .map(|sid| sid.as_str())
        .collect::<HashSet<_>>();

    let default_set = task_policy
        .filter(|policy| policy.enabled)
        .map(|policy| {
            policy
                .default_enabled_server_ids
                .iter()
                .map(|sid| sid.as_str())
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default();
    let selected_set = session
        .server_ids
        .iter()
        .map(|sid| sid.as_str())
        .collect::<HashSet<_>>();

    let mut out = servers
        .iter()
        .filter(|server| allowed_set.contains(server.server_id.as_str()))
        .map(|server| {
            json!({
                "server_id": server.server_id,
                "display_name": server.display_name,
                "transport": mcp_transport_name(server.transport),
                "is_enabled_by_default": default_set.contains(server.server_id.as_str()),
                "is_selected": selected_set.contains(server.server_id.as_str()),
            })
        })
        .collect::<Vec<_>>();
    out.sort_by(|a, b| {
        let a_id = a.get("server_id").and_then(|v| v.as_str()).unwrap_or("");
        let b_id = b.get("server_id").and_then(|v| v.as_str()).unwrap_or("");
        a_id.cmp(b_id)
    });

    json!({
        "registry_available": registry_available,
        "task_policy_applied": task_policy_applied,
        "session_mcp_enabled": session.enabled,
        "servers": out,
    })
}

/// Attach stable runtime/debug metadata to one guest-visible response body.
/// 向一份 guest 可见响应体附加稳定的 runtime/debug 元数据。
fn attach_response_metadata(
    mut value: Value,
    backend: &str,
    requested_model: &str,
    backend_meta: Option<&BackendResponseMetadata>,
) -> Value {
    let backend_model = backend_meta
        .and_then(|meta| meta.model.as_deref())
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            value
                .get("model")
                .and_then(|model| model.as_str())
                .map(str::trim)
                .filter(|model| !model.is_empty())
                .map(ToOwned::to_owned)
        });
    let spear_model = backend_model
        .as_deref()
        .or_else(|| {
            let requested = requested_model.trim();
            (!requested.is_empty()).then_some(requested)
        })
        .unwrap_or("");

    let backend_json = backend_meta
        .and_then(|meta| serde_json::to_value(meta).ok())
        .unwrap_or_else(|| json!({ "backend_name": backend }));

    match value.as_object_mut() {
        Some(obj) => {
            obj.insert(
                "_spear".to_string(),
                json!({"backend": backend, "model": spear_model}),
            );
            obj.insert("_backend".to_string(), backend_json);
            value
        }
        None => json!({
            "_spear": {"backend": backend, "model": spear_model},
            "_backend": backend_json,
            "result": value,
        }),
    }
}

impl DefaultHostApi {
    fn cchat_attach_debug_fields(
        &self,
        value: Value,
        backend: &str,
        requested_model: &str,
        backend_meta: Option<&BackendResponseMetadata>,
    ) -> Value {
        attach_response_metadata(value, backend, requested_model, backend_meta)
    }

    /// Allocate one execution-local capture context shared by all artifacts of the same backend call.
    /// 为同一次 backend 调用分配一个 execution 内 capture 上下文，供所有 artifact 共享。
    fn cchat_begin_capture(
        &self,
        mut capture_metadata: HashMap<String, String>,
    ) -> Option<ExecutionCaptureContext> {
        let execution_id = self
            .execution_id
            .clone()
            .or_else(super::core::current_wasm_execution_id)?;
        let capture_seq = self.next_execution_artifact_capture_seq(&execution_id);
        let captured_at_ms = self.time_now_ms();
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
    fn cchat_put_capture_artifact(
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
        if let Err(error) =
            self.block_on(archive_writer.put_artifact(&context.execution_id, artifact.clone()))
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
    fn cchat_put_semantic_artifact(
        &self,
        context: &ExecutionCaptureContext,
        req: &CanonicalRequestEnvelope,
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
        );
    }

    /// Persist transport/request/response/error artifacts for one backend invocation debug capture.
    /// 为一次 backend 调用的 debug capture 持久化 transport/request/response/error 分层 artifact。
    fn cchat_put_transport_capture_artifacts(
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
                );
            }
        }

        let mut transport_json = json!({
            "backend": {
                "backend_name": &capture.backend_name,
                "provider": &capture.provider,
                "adapter_kind": &capture.adapter_kind,
                "model": &capture.model,
                "endpoint": &capture.endpoint,
            },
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
            );
        }

        if let Some(error) = capture.error.as_ref() {
            if let Some(obj) = transport_json.as_object_mut() {
                obj.insert("error".to_string(), json!(error));
            }
            let error_body = match serde_json::to_vec(&json!({
                "backend": {
                    "backend_name": &capture.backend_name,
                    "provider": &capture.provider,
                    "adapter_kind": &capture.adapter_kind,
                    "model": &capture.model,
                    "endpoint": &capture.endpoint,
                },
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
                );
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
            );
        }
    }

    /// Persist a best-effort error artifact even when no adapter transport capture is available.
    /// 即使没有 adapter transport capture，也尽力持久化一份 error artifact。
    fn cchat_put_error_artifact(
        &self,
        context: &ExecutionCaptureContext,
        req: &CanonicalRequestEnvelope,
        backend: Option<&str>,
        message: &str,
    ) {
        let Ok(body) = serde_json::to_vec(&json!({
            "request": redact_canonical_request_for_log(req),
            "backend": backend,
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
        );
    }

    /// Persist all capture layers for one successful backend invocation.
    /// 为一次成功的 backend 调用持久化所有 capture 分层 artifact。
    fn cchat_persist_success_capture_layers(
        &self,
        req: &CanonicalRequestEnvelope,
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
            self.cchat_put_semantic_artifact(&context, req, backend, backend_meta, result);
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
            self.cchat_put_transport_capture_artifacts(&context, capture);
            if ordinal == 0 {
                self.cchat_put_semantic_artifact(&context, req, backend, backend_meta, result);
            }
        }
    }

    /// Persist all capture layers for one failed backend invocation.
    /// 为一次失败的 backend 调用持久化所有 capture 分层 artifact。
    fn cchat_persist_error_capture_layers(
        &self,
        req: &CanonicalRequestEnvelope,
        error_message: &str,
        capture_metadata: HashMap<String, String>,
    ) {
        let captures = drain_backend_invocation_debug_captures(req);
        if captures.is_empty() {
            let Some(context) = self.cchat_begin_capture(capture_metadata) else {
                return;
            };
            self.cchat_put_error_artifact(&context, req, None, error_message);
            return;
        }

        for capture in captures.iter() {
            let Some(context) = self.cchat_begin_capture(capture_metadata.clone()) else {
                continue;
            };
            self.cchat_put_transport_capture_artifacts(&context, capture);
            self.cchat_put_error_artifact(
                &context,
                req,
                Some(capture.backend_name.as_str()),
                error_message,
            );
        }
    }

    /// Attach a unique debug-capture scope key so transport captures do not collide across requests.
    /// 挂上一条唯一的 debug-capture scope key，避免不同请求之间的 transport capture 冲突。
    fn cchat_set_capture_scope_meta(
        &self,
        req: &mut CanonicalRequestEnvelope,
        fd: i32,
        response_fd: i32,
        iteration: Option<u32>,
    ) {
        let scope_owner = self
            .execution_id
            .as_deref()
            .or(self.instance_id.as_deref())
            .unwrap_or("local");
        let iteration_suffix = iteration
            .map(|value| format!("iter-{value}"))
            .unwrap_or_else(|| "single".to_string());
        req.meta.insert(
            DEBUG_CAPTURE_SCOPE_META_KEY.to_string(),
            format!(
                "{scope_owner}:{fd}:{response_fd}:{iteration_suffix}:{}",
                self.time_now_ms()
            ),
        );
    }

    pub fn cchat_create(&self) -> i32 {
        let fd = self.fd_table.alloc(FdEntry {
            kind: FdKind::ChatSession,
            flags: FdFlags::default(),
            poll_mask: PollEvents::default(),
            watchers: HashSet::new(),
            closed: false,
            inner: FdInner::ChatSession(ChatSessionState::default()),
        });
        self.cchat_apply_task_mcp_defaults(fd);
        fd
    }

    fn cchat_apply_task_mcp_defaults(&self, fd: i32) {
        let Some(task_policy) = self.mcp_task_policy.as_ref() else {
            return;
        };
        let defaults = task_default_session_params(task_policy);
        if !defaults.is_effectively_enabled() {
            return;
        }

        let Some(entry) = self.fd_table.get(fd) else {
            return;
        };
        let mut e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return,
        };
        if e.closed {
            return;
        }
        let FdInner::ChatSession(s) = &mut e.inner else {
            return;
        };
        if !s.mcp.enabled {
            s.mcp.enabled = defaults.enabled;
        }
        if s.mcp.server_ids.is_empty() {
            s.mcp.server_ids = defaults.server_ids;
        }
    }

    pub fn cchat_write_msg(&self, fd: i32, role: String, content: String) -> i32 {
        let Some(entry) = self.fd_table.get(fd) else {
            return -EBADF;
        };
        let mut e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return -EIO,
        };
        if e.closed {
            return -EBADF;
        }
        let FdInner::ChatSession(s) = &mut e.inner else {
            return -EBADF;
        };
        s.messages.push(ChatMessage {
            role,
            content: serde_json::Value::String(content),
            tool_call_id: None,
            tool_calls: None,
            name: None,
        });
        0
    }

    pub fn cchat_append_message(&self, fd: i32, msg: ChatMessage) -> i32 {
        let Some(entry) = self.fd_table.get(fd) else {
            return -EBADF;
        };
        let mut e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return -EIO,
        };
        if e.closed {
            return -EBADF;
        }
        let FdInner::ChatSession(s) = &mut e.inner else {
            return -EBADF;
        };
        s.messages.push(msg);
        0
    }

    pub fn cchat_snapshot(&self, fd: i32) -> Result<ChatSessionSnapshot, i32> {
        self.cchat_get_session_snapshot(fd)
    }

    pub fn cchat_write_fn(&self, fd: i32, fn_offset: i32, fn_json: String) -> i32 {
        let Some(entry) = self.fd_table.get(fd) else {
            return -EBADF;
        };
        let mut e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return -EIO,
        };
        if e.closed {
            return -EBADF;
        }
        let FdInner::ChatSession(s) = &mut e.inner else {
            return -EBADF;
        };
        s.tools.push((fn_offset, fn_json));
        0
    }

    pub fn cchat_ctl_set_param(&self, fd: i32, key: String, value: serde_json::Value) -> i32 {
        let Some(entry) = self.fd_table.get(fd) else {
            return -EBADF;
        };
        if key.starts_with(mcp_keys::param::TASK_PREFIX) {
            return -EACCES;
        }
        if key == mcp_keys::param::ENABLED || key == mcp_keys::param::SERVER_IDS {
            if let Some(task_policy) = self.mcp_task_policy.as_ref() {
                if key == mcp_keys::param::ENABLED {
                    let Some(b) = value.as_bool() else {
                        return -EINVAL;
                    };
                    if b && !task_policy.enabled {
                        return -EACCES;
                    }
                }
                if key == mcp_keys::param::SERVER_IDS {
                    let Some(arr) = value.as_array() else {
                        return -EINVAL;
                    };
                    let requested = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect::<Vec<_>>();
                    if crate::spearlet::mcp::task_subset::validate_requested_server_ids(
                        task_policy,
                        &requested,
                    )
                    .is_err()
                    {
                        return -EACCES;
                    }
                }
            }
        }
        let mut e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return -EIO,
        };
        if e.closed {
            return -EBADF;
        }
        match &mut e.inner {
            FdInner::ChatSession(s) => {
                if key == mcp_keys::param::ENABLED {
                    let Some(b) = value.as_bool() else {
                        return -EINVAL;
                    };
                    s.mcp.enabled = b;
                    return 0;
                }
                if key == mcp_keys::param::SERVER_IDS {
                    let Some(arr) = value.as_array() else {
                        return -EINVAL;
                    };
                    let requested = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect::<Vec<_>>();
                    s.mcp.server_ids = requested;
                    return 0;
                }
                s.params.insert(key, value);
                0
            }
            FdInner::ChatResponse(_) => 0,
            _ => -EBADF,
        }
    }

    pub fn cchat_ctl_get_metrics(&self, fd: i32) -> Result<Vec<u8>, i32> {
        let Some(entry) = self.fd_table.get(fd) else {
            return Err(-EBADF);
        };
        let e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return Err(-EIO),
        };
        let FdInner::ChatResponse(r) = &e.inner else {
            return Err(-EBADF);
        };
        if r.metrics_bytes.is_empty() {
            Ok(b"{}".to_vec())
        } else {
            Ok(r.metrics_bytes.clone())
        }
    }

    /// Return the MCP servers usable by the current chat session after task-policy filtering.
    /// 返回当前 chat session 在 task 策略过滤后的可用 MCP servers 列表。
    pub fn cchat_ctl_get_available_mcp_servers(&self, fd: i32) -> Result<Vec<u8>, i32> {
        let snapshot = self.cchat_get_session_snapshot(fd)?;
        let payload = match self.mcp_registry_sync.as_ref() {
            Some(sync) => {
                let registry = sync.cache().snapshot();
                available_mcp_servers_json(
                    true,
                    &registry.servers,
                    self.mcp_task_policy.as_deref(),
                    &snapshot.mcp,
                )
            }
            None => available_mcp_servers_json(
                false,
                &[],
                self.mcp_task_policy.as_deref(),
                &snapshot.mcp,
            ),
        };
        serde_json::to_vec(&payload).map_err(|_| -EIO)
    }

    pub fn cchat_send(&self, fd: i32, flags: i32) -> Result<i32, i32> {
        let metrics_enabled = (flags & 1) != 0;
        let snapshot = self.cchat_get_session_snapshot(fd)?;
        let mut mcp_client = ScopedMcpClient::new();
        let injected = self.cchat_inject_mcp_tools(&snapshot, &mut mcp_client, false);
        let resp_fd = self.fd_table.alloc(FdEntry {
            kind: FdKind::ChatResponse,
            flags: FdFlags::default(),
            poll_mask: PollEvents::default(),
            watchers: HashSet::new(),
            closed: false,
            inner: FdInner::ChatResponse(ChatResponseState::default()),
        });

        let request_has_tools = !injected.snapshot.tools.is_empty();
        let mut req = normalize_cchat_session(&injected.snapshot);
        self.cchat_set_capture_scope_meta(&mut req, fd, resp_fd, None);
        tracing::debug!(
            chat_fd = fd,
            response_fd = resp_fd,
            flags,
            req = ?redact_canonical_request_for_log(&req),
            "cchat_send canonical request"
        );
        let _ = drain_backend_invocation_debug_captures(&req);
        let resp = match self.ai_engine_holder.get().invoke(&req) {
            Ok(r) => r,
            Err(e) => {
                self.cchat_persist_error_capture_layers(
                    &req,
                    &e.to_string(),
                    HashMap::from([("mode".to_string(), "single".to_string())]),
                );
                let body = json!({"error": {"message": e.to_string()}});
                let bytes = serde_json::to_vec(&body).map_err(|_| -EIO)?;
                let metrics_bytes = if metrics_enabled {
                    b"{}".to_vec()
                } else {
                    Vec::new()
                };
                self.block_on(mcp_client.shutdown());
                self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                return Ok(resp_fd);
            }
        };
        self.cchat_persist_success_capture_layers(
            &req,
            &resp.backend,
            resp.backend_meta.as_ref(),
            &resp.result,
            HashMap::from([("mode".to_string(), "single".to_string())]),
        );

        let req_model = match &req.payload {
            Payload::ChatCompletions(p) => p.model.as_str(),
            _ => "",
        };

        let bytes = match resp.result {
            ResultPayload::Payload(v) => {
                match parse_and_validate_openai_tool_calls(&v, request_has_tools, &resp.backend) {
                    Ok(_) => {
                        let v = self.cchat_attach_debug_fields(
                            v,
                            &resp.backend,
                            req_model,
                            resp.backend_meta.as_ref(),
                        );
                        serde_json::to_vec(&v).map_err(|_| -EIO)?
                    }
                    Err(body) => serde_json::to_vec(&body).map_err(|_| -EIO)?,
                }
            }
            ResultPayload::Error(e) => {
                let body = json!({"error": {"code": e.code, "message": e.message}});
                serde_json::to_vec(&body).map_err(|_| -EIO)?
            }
        };
        let metrics_bytes = if metrics_enabled {
            let usage = json!({
                "prompt_tokens": snapshot.messages.len() as i64,
                "completion_tokens": 1,
                "total_tokens": (snapshot.messages.len() as i64) + 1,
            });
            serde_json::to_vec(&usage).unwrap_or_else(|_| b"{}".to_vec())
        } else {
            Vec::new()
        };

        self.block_on(mcp_client.shutdown());
        self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
        Ok(resp_fd)
    }

    pub fn cchat_send_with_tools<F>(
        &self,
        fd: i32,
        flags: i32,
        mut tool_exec: F,
    ) -> Result<i32, i32>
    where
        F: FnMut(i32, &str) -> Result<String, i32>,
    {
        const METRICS_ENABLED: i32 = 1;
        const AUTO_TOOL_CALL: i32 = 2;

        if (flags & AUTO_TOOL_CALL) == 0 {
            return self.cchat_send(fd, flags);
        }

        let metrics_enabled = (flags & METRICS_ENABLED) != 0;
        let resp_fd = self.fd_table.alloc(FdEntry {
            kind: FdKind::ChatResponse,
            flags: FdFlags::default(),
            poll_mask: PollEvents::default(),
            watchers: HashSet::new(),
            closed: false,
            inner: FdInner::ChatResponse(ChatResponseState::default()),
        });

        let mut total_tool_calls: u32 = 0;
        let mut iter: u32 = 0;
        let mut routing_continuation = ToolCallRoutingContinuation::default();
        let mut mcp_client = ScopedMcpClient::new();

        loop {
            let snapshot = match self.cchat_get_session_snapshot(fd) {
                Ok(s) => s,
                Err(e) => return Err(e),
            };

            let injected = self.cchat_inject_mcp_tools(&snapshot, &mut mcp_client, true);

            let max_iterations = snapshot
                .params
                .get(chat_keys::MAX_ITERATIONS)
                .and_then(|v| v.as_u64())
                .unwrap_or(DEFAULT_CCHAT_MAX_ITERATIONS)
                .min(128) as u32;
            let max_total_tool_calls = snapshot
                .params
                .get(chat_keys::MAX_TOTAL_TOOL_CALLS)
                .or_else(|| snapshot.params.get(chat_keys::MAX_TOOL_CALLS))
                .and_then(|v| v.as_u64())
                .unwrap_or(32)
                .min(10_000) as u32;

            if iter >= max_iterations {
                let body = json!({"error": {"code": "tool_call_limit", "message": "exceeded max_iterations"}});
                let bytes = serde_json::to_vec(&body).map_err(|_| -EIO)?;
                let metrics_bytes = if metrics_enabled {
                    b"{}".to_vec()
                } else {
                    Vec::new()
                };
                self.block_on(mcp_client.shutdown());
                self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                return Ok(resp_fd);
            }

            if total_tool_calls > max_total_tool_calls {
                let body = json!({"error": {"code": "tool_call_limit", "message": "exceeded max_total_tool_calls"}});
                let bytes = serde_json::to_vec(&body).map_err(|_| -EIO)?;
                let metrics_bytes = if metrics_enabled {
                    b"{}".to_vec()
                } else {
                    Vec::new()
                };
                self.block_on(mcp_client.shutdown());
                self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                return Ok(resp_fd);
            }

            let tool_name_to_offset = build_tool_name_to_offset(&snapshot.tools);

            let request_has_tools = !injected.snapshot.tools.is_empty();
            let mut req = normalize_cchat_session(&injected.snapshot);
            routing_continuation.apply(&mut req);
            self.cchat_set_capture_scope_meta(&mut req, fd, resp_fd, Some(iter));
            tracing::debug!(
                chat_fd = fd,
                response_fd = resp_fd,
                iter,
                total_tool_calls,
                max_iterations,
                max_total_tool_calls,
                pinned_backend = routing_continuation.pinned_backend.as_deref(),
                req = ?redact_canonical_request_for_log(&req),
                "cchat_send canonical request"
            );
            let _ = drain_backend_invocation_debug_captures(&req);
            let resp = match self.ai_engine_holder.get().invoke(&req) {
                Ok(r) => r,
                Err(e) => {
                    self.cchat_persist_error_capture_layers(
                        &req,
                        &e.to_string(),
                        HashMap::from([
                            ("loop_iteration".to_string(), iter.to_string()),
                            ("mode".to_string(), "tool_loop".to_string()),
                        ]),
                    );
                    let body = json!({"error": {"message": e.to_string()}});
                    let bytes = serde_json::to_vec(&body).map_err(|_| -EIO)?;
                    let metrics_bytes = if metrics_enabled {
                        b"{}".to_vec()
                    } else {
                        Vec::new()
                    };
                    self.block_on(mcp_client.shutdown());
                    self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                    return Ok(resp_fd);
                }
            };
            self.cchat_persist_success_capture_layers(
                &req,
                &resp.backend,
                resp.backend_meta.as_ref(),
                &resp.result,
                HashMap::from([
                    ("loop_iteration".to_string(), iter.to_string()),
                    ("mode".to_string(), "tool_loop".to_string()),
                ]),
            );
            routing_continuation.observe_backend(request_has_tools, &resp.backend);

            let req_model = match &req.payload {
                Payload::ChatCompletions(p) => p.model.as_str(),
                _ => "",
            };

            let response_value = match resp.result {
                ResultPayload::Payload(v) => v,
                ResultPayload::Error(e) => {
                    let body = json!({"error": {"code": e.code, "message": e.message}});
                    let bytes = serde_json::to_vec(&body).map_err(|_| -EIO)?;
                    let metrics_bytes = if metrics_enabled {
                        b"{}".to_vec()
                    } else {
                        Vec::new()
                    };
                    self.block_on(mcp_client.shutdown());
                    self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                    return Ok(resp_fd);
                }
            };

            let parsed = match parse_and_validate_openai_tool_calls(
                &response_value,
                request_has_tools,
                &resp.backend,
            ) {
                Ok(parsed) => parsed,
                Err(body) => {
                    let bytes = serde_json::to_vec(&body).map_err(|_| -EIO)?;
                    let metrics_bytes = if metrics_enabled {
                        b"{}".to_vec()
                    } else {
                        Vec::new()
                    };
                    self.block_on(mcp_client.shutdown());
                    self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                    return Ok(resp_fd);
                }
            };

            match parsed {
                None => {
                    let assistant_msg = extract_openai_assistant_message(&response_value);
                    if let Some(m) = assistant_msg {
                        let _ = self.cchat_append_message(fd, m);
                    }

                    let response_value = self.cchat_attach_debug_fields(
                        response_value,
                        &resp.backend,
                        req_model,
                        resp.backend_meta.as_ref(),
                    );
                    let bytes = serde_json::to_vec(&response_value).map_err(|_| -EIO)?;
                    let metrics_bytes = if metrics_enabled {
                        let usage = json!({
                            "prompt_tokens": snapshot.messages.len() as i64,
                            "completion_tokens": 1,
                            "total_tokens": (snapshot.messages.len() as i64) + 1,
                        });
                        serde_json::to_vec(&usage).unwrap_or_else(|_| b"{}".to_vec())
                    } else {
                        Vec::new()
                    };
                    self.block_on(mcp_client.shutdown());
                    self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                    return Ok(resp_fd);
                }
                Some((assistant, tool_calls)) => {
                    // Emit one summary log per tool-call round so we can reconstruct loop progress
                    // without dumping full arguments or tool outputs into logs.
                    // 每轮 tool-call 先输出一条摘要日志，便于重建循环进展，同时避免把完整参数或工具输出直接打进日志。
                    tracing::debug!(
                        chat_fd = fd,
                        response_fd = resp_fd,
                        iter,
                        total_tool_calls,
                        tool_call_count = tool_calls.len(),
                        tool_names = ?tool_calls
                            .iter()
                            .map(|call| call.function.name.as_str())
                            .collect::<Vec<_>>(),
                        "cchat_send tool-call round"
                    );
                    let _ = self.cchat_append_message(fd, assistant);

                    for tc in tool_calls.iter() {
                        if total_tool_calls >= max_total_tool_calls {
                            let body = json!({"error": {"code": "tool_call_limit", "message": "exceeded max_total_tool_calls"}});
                            let bytes = serde_json::to_vec(&body).map_err(|_| -EIO)?;
                            let metrics_bytes = if metrics_enabled {
                                b"{}".to_vec()
                            } else {
                                Vec::new()
                            };
                            self.block_on(mcp_client.shutdown());
                            self.cchat_put_response(resp_fd, bytes, metrics_bytes)?;
                            return Ok(resp_fd);
                        }

                        total_tool_calls += 1;
                        let tool_name = tc.function.name.clone();
                        let args = tc.function.arguments.clone();
                        let is_mcp_tool = injected.mcp_tool_catalog.resolve(&tool_name).is_some()
                            || tool_name.starts_with(mcp_keys::tool::NAMESPACE_PREFIX_DOT)
                            || tool_name
                                .starts_with(mcp_keys::tool::NAMESPACE_PREFIX_DBL_UNDERSCORE);
                        let out = if let Some(off) = tool_name_to_offset.get(&tool_name).copied() {
                            match tool_exec(off, &args) {
                                Ok(s) => s,
                                Err(rc) => json!({"error": {"code": "tool_exec_failed", "message": format!("tool rc: {}", rc)}}).to_string(),
                            }
                        } else if is_mcp_tool {
                            match self.cchat_exec_mcp_tool(
                                &snapshot,
                                &mut mcp_client,
                                &injected.mcp_tool_catalog,
                                &tool_name,
                                &args,
                            ) {
                                Ok(s) => s,
                                Err(msg) => {
                                    json!({"error": {"code": "mcp_tool_failed", "message": msg}})
                                        .to_string()
                                }
                            }
                        } else {
                            json!({"error": {"code": "unknown_tool", "message": format!("unknown tool: {}", tool_name)}}).to_string()
                        };
                        tracing::debug!(
                            chat_fd = fd,
                            response_fd = resp_fd,
                            iter,
                            total_tool_calls,
                            tool_name = %tool_name,
                            tool_call_id = %tc.id,
                            is_mcp_tool,
                            args_len = args.len(),
                            output_len = out.len(),
                            "cchat_send tool execution"
                        );
                        let _ = self.cchat_append_message(
                            fd,
                            ChatMessage {
                                role: "tool".to_string(),
                                content: serde_json::Value::String(out),
                                tool_call_id: Some(tc.id.clone()),
                                tool_calls: None,
                                name: None,
                            },
                        );
                    }

                    iter += 1;
                    continue;
                }
            }
        }
    }

    pub fn cchat_recv(&self, response_fd: i32) -> Result<Vec<u8>, i32> {
        let Some(entry) = self.fd_table.get(response_fd) else {
            return Err(-EBADF);
        };
        let e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return Err(-EIO),
        };
        let FdInner::ChatResponse(r) = &e.inner else {
            return Err(-EBADF);
        };
        Ok(r.bytes.clone())
    }

    pub fn cchat_close(&self, fd: i32) -> i32 {
        self.fd_table.close(fd)
    }

    fn cchat_get_session_snapshot(&self, fd: i32) -> Result<ChatSessionSnapshot, i32> {
        let Some(entry) = self.fd_table.get(fd) else {
            return Err(-EBADF);
        };
        let e = entry.lock().map_err(|_| -EIO)?;
        if e.closed {
            return Err(-EBADF);
        }
        let FdInner::ChatSession(s) = &e.inner else {
            return Err(-EBADF);
        };
        let mut params = s.params.clone();
        s.mcp.materialize_into(&mut params);
        Ok(ChatSessionSnapshot {
            fd,
            messages: s.messages.clone(),
            tools: s.tools.clone(),
            params,
            mcp: s.mcp.clone(),
        })
    }

    fn cchat_put_response(
        &self,
        resp_fd: i32,
        bytes: Vec<u8>,
        metrics_bytes: Vec<u8>,
    ) -> Result<(), i32> {
        let Some(entry) = self.fd_table.get(resp_fd) else {
            return Err(-EBADF);
        };
        {
            let mut e = entry.lock().map_err(|_| -EIO)?;
            let FdInner::ChatResponse(r) = &mut e.inner else {
                return Err(-EBADF);
            };
            r.bytes = bytes;
            r.metrics_bytes = metrics_bytes;
            e.poll_mask.insert(PollEvents::IN);
        }
        self.fd_table.notify_watchers(resp_fd);
        Ok(())
    }

    fn cchat_inject_mcp_tools(
        &self,
        snapshot: &ChatSessionSnapshot,
        mcp_client: &mut ScopedMcpClient,
        include_builtin_tools: bool,
    ) -> InjectedMcpToolsSnapshot {
        let session = &snapshot.mcp;
        let mut out = snapshot.clone();
        let mut appended: Vec<(i32, String)> = Vec::new();
        let mut mcp_tool_catalog = McpToolCallCatalog::default();

        if include_builtin_tools {
            for tool in self
                .builtin_mcp_registry
                .present_tools(&self.builtin_tool_context())
                .into_iter()
            {
                mcp_tool_catalog.insert(
                    tool.public_name.clone(),
                    tool.server_id.clone(),
                    tool.tool_name.clone(),
                );
                appended.push((0, tool.tool_def_json));
            }
        }

        if session.is_effectively_enabled() {
            let Some(sync) = self.mcp_registry_sync.as_ref() else {
                tracing::debug!(
                    chat_fd = snapshot.fd,
                    server_ids = ?session.server_ids,
                    "mcp tool injection skipped: registry sync unavailable for external servers"
                );
                out.tools.extend(appended);
                return InjectedMcpToolsSnapshot {
                    snapshot: out,
                    mcp_tool_catalog,
                };
            };

            let reg = sync.cache().snapshot();
            for sid in session.server_ids.iter() {
                let Some(server) = reg.servers.iter().find(|s| s.server_id == *sid) else {
                    tracing::debug!(
                        chat_fd = snapshot.fd,
                        server_id = sid,
                        known_servers = reg.servers.len(),
                        "mcp tool injection skipped: unknown server_id"
                    );
                    continue;
                };

                let timeout_ms = clamp_mcp_list_tools_timeout_ms(
                    server.budgets.as_ref().map(|b| b.tool_timeout_ms),
                );
                let tools_res = self.block_on(async {
                    tokio::time::timeout(
                        Duration::from_millis(timeout_ms),
                        mcp_client.list_tools(server),
                    )
                    .await
                });

                let tools = match tools_res {
                    Ok(Ok(t)) => t,
                    Ok(Err(e)) => {
                        tracing::debug!(
                            chat_fd = snapshot.fd,
                            server_id = sid,
                            error = %e,
                            "mcp tool injection: list_tools failed"
                        );
                        Vec::new()
                    }
                    Err(_) => {
                        tracing::debug!(
                            chat_fd = snapshot.fd,
                            server_id = sid,
                            timeout_ms,
                            "mcp tool injection: list_tools timeout"
                        );
                        Vec::new()
                    }
                };

                let presented = present_openai_mcp_tools(sid, &tools);
                if presented.is_empty() {
                    tracing::debug!(
                        chat_fd = snapshot.fd,
                        server_id = sid,
                        tools_count = tools.len(),
                        "mcp tool injection produced no tools"
                    );
                }
                for tool in presented.into_iter() {
                    mcp_tool_catalog.insert(
                        tool.public_name.clone(),
                        tool.server_id.clone(),
                        tool.tool_name.clone(),
                    );
                    appended.push((0, tool.tool_def_json));
                }
            }
        } else {
            tracing::debug!(
                chat_fd = snapshot.fd,
                builtin_tools = appended.len(),
                "external mcp disabled for session; builtin tools remain available"
            );
        }

        tracing::debug!(
            chat_fd = snapshot.fd,
            server_ids = ?session.server_ids,
            injected_tools = appended.len(),
            "mcp tool injection completed"
        );
        out.tools.extend(appended);
        InjectedMcpToolsSnapshot {
            snapshot: out,
            mcp_tool_catalog,
        }
    }

    fn cchat_exec_mcp_tool(
        &self,
        snapshot: &ChatSessionSnapshot,
        mcp_client: &mut ScopedMcpClient,
        catalog: &McpToolCallCatalog,
        namespaced: &str,
        args: &str,
    ) -> Result<String, String> {
        let target = resolve_mcp_tool_target(catalog, namespaced)?;
        if let Some(outcome) = self.block_on(self.builtin_mcp_registry.call_tool(
            self.builtin_tool_context(),
            &target,
            args,
        )) {
            let mut s = serde_json::to_string(&outcome?).map_err(|e| e.to_string())?;
            let max_tool_output_bytes = snapshot
                .params
                .get(chat_keys::MAX_TOOL_OUTPUT_BYTES)
                .and_then(|v| v.as_u64())
                .unwrap_or(64 * 1024);
            if s.len() > max_tool_output_bytes as usize {
                s.truncate(max_tool_output_bytes as usize);
            }
            return Ok(s);
        }

        let Some(sync) = self.mcp_registry_sync.as_ref() else {
            return Err("mcp registry not available".to_string());
        };
        let server_id = target.server_id.clone();
        let reg = sync.cache().snapshot();
        let server = reg
            .servers
            .iter()
            .find(|s| s.server_id == server_id)
            .ok_or_else(|| "unknown mcp server".to_string())?
            .clone();

        let decision =
            decide_mcp_exec_for_target(&snapshot.mcp, &snapshot.params, &server, &target)?;

        let out = self.block_on(async {
            tokio::time::timeout(
                Duration::from_millis(decision.timeout_ms),
                mcp_client.call_tool(&server, &decision.tool_name, args),
            )
            .await
        });

        let v = match out {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err("mcp tool timeout".to_string()),
        };
        let mut s = serde_json::to_string(&v).map_err(|e| e.to_string())?;
        if s.len() > decision.max_tool_output_bytes as usize {
            s.truncate(decision.max_tool_output_bytes as usize);
        }
        Ok(s)
    }
}

fn build_tool_name_to_offset(tools: &[(i32, String)]) -> HashMap<String, i32> {
    let mut m: HashMap<String, i32> = HashMap::new();
    for (off, s) in tools.iter() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(s) else {
            continue;
        };
        let name = v
            .get("function")
            .and_then(|x| x.get("name"))
            .and_then(|x| x.as_str())
            .or_else(|| v.get("name").and_then(|x| x.as_str()));
        let Some(name) = name else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        m.entry(name.to_string()).or_insert(*off);
    }
    m
}

/// Reject tool-call-only responses when the request did not advertise any tools.
/// 当请求未声明任何工具时，拒绝返回仅包含 tool_calls 的响应。
fn parse_and_validate_openai_tool_calls(
    v: &serde_json::Value,
    request_has_tools: bool,
    backend: &str,
) -> Result<Option<(ChatMessage, Vec<ToolCall>)>, serde_json::Value> {
    let parsed = parse_openai_tool_calls(v);
    if request_has_tools || parsed.is_none() {
        return Ok(parsed);
    }

    let tool_names = parsed
        .as_ref()
        .map(|(_, calls)| {
            calls
                .iter()
                .map(|call| call.function.name.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Err(json!({
        "error": {
            "code": "unexpected_tool_calls",
            "message": format!(
                "backend '{}' returned tool_calls even though the request did not advertise any tools",
                backend
            ),
            "details": {
                "backend": backend,
                "tool_names": tool_names,
            }
        }
    }))
}

fn parse_openai_tool_calls(v: &serde_json::Value) -> Option<(ChatMessage, Vec<ToolCall>)> {
    let msg = v
        .get("choices")
        .and_then(|x| x.as_array())
        .and_then(|x| x.first())
        .and_then(|x| x.get("message"))?;
    let tool_calls_val = msg.get("tool_calls")?;
    let calls: Vec<ToolCall> = serde_json::from_value(tool_calls_val.clone()).ok()?;
    if calls.is_empty() {
        return None;
    }
    let content = msg
        .get("content")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let role = msg
        .get("role")
        .and_then(|x| x.as_str())
        .unwrap_or("assistant")
        .to_string();
    Some((
        ChatMessage {
            role,
            content,
            tool_call_id: None,
            tool_calls: Some(calls.clone()),
            name: msg
                .get("name")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string()),
        },
        calls,
    ))
}

fn extract_openai_assistant_message(v: &serde_json::Value) -> Option<ChatMessage> {
    let msg = v
        .get("choices")
        .and_then(|x| x.as_array())
        .and_then(|x| x.first())
        .and_then(|x| x.get("message"))?;
    let role = msg
        .get("role")
        .and_then(|x| x.as_str())
        .unwrap_or("assistant")
        .to_string();
    let content = msg
        .get("content")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    Some(ChatMessage {
        role,
        content,
        tool_call_id: None,
        tool_calls: None,
        name: msg
            .get("name")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::McpBudgets;
    use crate::spearlet::execution::runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType};
    use crate::spearlet::mcp::budgets::{
        DEFAULT_MCP_LIST_TOOLS_TIMEOUT_MS, MAX_MCP_LIST_TOOLS_TIMEOUT_MS,
    };
    use crate::spearlet::mcp::task_subset::McpTaskPolicy;
    use crate::spearlet::param_keys::mcp::param as mcp_param_keys;

    fn test_server(
        server_id: &str,
        display_name: &str,
        transport: McpTransport,
    ) -> McpServerRecord {
        McpServerRecord {
            server_id: server_id.to_string(),
            display_name: display_name.to_string(),
            transport: transport as i32,
            ..Default::default()
        }
    }

    #[test]
    fn test_available_mcp_servers_json_filters_by_task_policy() {
        let servers = vec![
            test_server("fs", "Filesystem", McpTransport::Stdio),
            test_server("gitlab", "GitLab", McpTransport::StreamableHttp),
            test_server("hidden", "Hidden", McpTransport::Stdio),
        ];
        let task_policy = McpTaskPolicy {
            enabled: true,
            default_enabled_server_ids: vec!["fs".to_string()],
            allowed_server_ids: vec!["gitlab".to_string(), "fs".to_string()],
        };
        let session = McpSessionParams {
            enabled: true,
            server_ids: vec!["gitlab".to_string()],
        };

        let value = available_mcp_servers_json(true, &servers, Some(&task_policy), &session);

        assert_eq!(value["registry_available"], Value::Bool(true));
        assert_eq!(value["task_policy_applied"], Value::Bool(true));
        assert_eq!(value["session_mcp_enabled"], Value::Bool(true));
        let rows = value["servers"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["server_id"], Value::String("fs".to_string()));
        assert_eq!(rows[0]["is_enabled_by_default"], Value::Bool(true));
        assert_eq!(rows[0]["is_selected"], Value::Bool(false));
        assert_eq!(rows[1]["server_id"], Value::String("gitlab".to_string()));
        assert_eq!(
            rows[1]["transport"],
            Value::String("streamable_http".to_string())
        );
        assert_eq!(rows[1]["is_selected"], Value::Bool(true));
    }

    #[test]
    fn test_clamp_mcp_list_tools_timeout_uses_shared_default_constant() {
        let server = test_server("fs", "Filesystem", McpTransport::Stdio);

        assert_eq!(
            clamp_mcp_list_tools_timeout_ms(server.budgets.as_ref().map(|b| b.tool_timeout_ms)),
            DEFAULT_MCP_LIST_TOOLS_TIMEOUT_MS
        );
    }

    #[test]
    fn test_clamp_mcp_list_tools_timeout_clamps_to_shared_limits() {
        let mut server = test_server("fs", "Filesystem", McpTransport::Stdio);
        server.budgets = Some(McpBudgets {
            tool_timeout_ms: MAX_MCP_LIST_TOOLS_TIMEOUT_MS * 2,
            max_concurrency: 0,
            max_tool_output_bytes: 0,
        });

        assert_eq!(
            clamp_mcp_list_tools_timeout_ms(server.budgets.as_ref().map(|b| b.tool_timeout_ms)),
            MAX_MCP_LIST_TOOLS_TIMEOUT_MS
        );
    }

    #[test]
    fn test_available_mcp_servers_json_without_task_policy_lists_registry() {
        let servers = vec![
            test_server("fs", "Filesystem", McpTransport::Stdio),
            test_server("gitlab", "GitLab", McpTransport::StreamableHttp),
        ];
        let session = McpSessionParams {
            enabled: false,
            server_ids: vec!["fs".to_string()],
        };

        let value = available_mcp_servers_json(true, &servers, None, &session);

        assert_eq!(value["task_policy_applied"], Value::Bool(false));
        let rows = value["servers"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["server_id"], Value::String("fs".to_string()));
        assert_eq!(rows[0]["is_selected"], Value::Bool(true));
        assert_eq!(rows[1]["server_id"], Value::String("gitlab".to_string()));
    }

    #[test]
    fn test_available_mcp_servers_json_task_disabled_returns_empty() {
        let servers = vec![test_server("fs", "Filesystem", McpTransport::Stdio)];
        let task_policy = McpTaskPolicy {
            enabled: false,
            default_enabled_server_ids: vec!["fs".to_string()],
            allowed_server_ids: vec!["fs".to_string()],
        };

        let value =
            available_mcp_servers_json(true, &servers, Some(&task_policy), &Default::default());

        assert_eq!(value["task_policy_applied"], Value::Bool(true));
        assert!(value["servers"].as_array().unwrap().is_empty());
    }

    #[test]
    fn test_parse_and_validate_openai_tool_calls_rejects_unadvertised_tools() {
        let response = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": Value::Null,
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": "mcp__fs__read_file",
                            "arguments": "{}"
                        }
                    }]
                }
            }]
        });

        let error = parse_and_validate_openai_tool_calls(&response, false, "stub-backend")
            .expect_err("tool_calls without advertised tools must be rejected");

        assert_eq!(
            error["error"]["code"],
            Value::String("unexpected_tool_calls".to_string())
        );
        assert_eq!(
            error["error"]["details"]["backend"],
            Value::String("stub-backend".to_string())
        );
        assert_eq!(
            error["error"]["details"]["tool_names"][0],
            Value::String("mcp__fs__read_file".to_string())
        );
    }

    #[test]
    fn test_parse_and_validate_openai_tool_calls_accepts_advertised_tools() {
        let response = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": Value::Null,
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {
                            "name": "mcp__fs__read_file",
                            "arguments": "{}"
                        }
                    }]
                }
            }]
        });

        let parsed = parse_and_validate_openai_tool_calls(&response, true, "stub-backend")
            .expect("advertised tools should remain valid")
            .expect("tool_calls should still parse");

        assert_eq!(parsed.1.len(), 1);
        assert_eq!(parsed.1[0].function.name, "mcp__fs__read_file");
    }

    #[test]
    fn test_builtin_core_tools_remain_visible_when_external_mcp_is_disabled() {
        let api = DefaultHostApi::new(RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            resource_pool: ResourcePoolConfig::default(),
        })
        .with_instance_id("instance-1".to_string());
        let fd = api.cchat_create();
        assert!(fd > 0);
        assert_eq!(
            api.cchat_ctl_set_param(fd, mcp_param_keys::ENABLED.to_string(), Value::Bool(false),),
            0
        );

        let snapshot = api.cchat_snapshot(fd).expect("snapshot");
        assert!(!snapshot.mcp.enabled);

        let mut mcp_client = ScopedMcpClient::new();
        let injected = api.cchat_inject_mcp_tools(&snapshot, &mut mcp_client, true);
        let tool_names = injected
            .snapshot
            .tools
            .iter()
            .filter_map(|(_, raw)| serde_json::from_str::<Value>(raw).ok())
            .filter_map(|value| {
                value
                    .get("function")
                    .and_then(|function| function.get("name"))
                    .or_else(|| value.get("name"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .collect::<Vec<_>>();

        let resolved_mailbox_state = tool_names.iter().find_map(|name| {
            injected.mcp_tool_catalog.resolve(name).filter(|target| {
                target.server_id == "core" && target.tool_name == "mailbox.get_state"
            })
        });
        assert!(
            resolved_mailbox_state.is_some(),
            "expected builtin mailbox.get_state tool in injected tools, got {tool_names:?}"
        );
    }

    #[test]
    fn test_tool_call_routing_continuation_pins_first_backend_for_follow_up_rounds() {
        let mut continuation = ToolCallRoutingContinuation::default();
        continuation.observe_backend(true, "openai-prod");

        let mut req = CanonicalRequestEnvelope {
            version: 1,
            request_id: "r1".to_string(),
            operation: crate::spearlet::execution::ai::ir::Operation::ChatCompletions,
            meta: HashMap::new(),
            routing: crate::spearlet::execution::ai::ir::RoutingHints::default(),
            requirements: crate::spearlet::execution::ai::ir::Requirements::default(),
            timeout_ms: None,
            payload: Payload::ChatCompletions(
                crate::spearlet::execution::ai::ir::ChatCompletionsPayload {
                    model: "gpt-test".to_string(),
                    messages: Vec::new(),
                    tools: Vec::new(),
                    params: HashMap::new(),
                },
            ),
            extra: HashMap::new(),
        };

        continuation.apply(&mut req);
        assert_eq!(req.routing.pinned_backend.as_deref(), Some("openai-prod"));
    }

    #[test]
    fn test_tool_call_routing_continuation_keeps_explicit_backend_authoritative() {
        let mut continuation = ToolCallRoutingContinuation::default();
        continuation.observe_backend(true, "openai-prod");

        let mut req = CanonicalRequestEnvelope {
            version: 1,
            request_id: "r1".to_string(),
            operation: crate::spearlet::execution::ai::ir::Operation::ChatCompletions,
            meta: HashMap::new(),
            routing: crate::spearlet::execution::ai::ir::RoutingHints {
                backend: Some("ollama".to_string()),
                pinned_backend: None,
                allowlist: Vec::new(),
                denylist: Vec::new(),
            },
            requirements: crate::spearlet::execution::ai::ir::Requirements::default(),
            timeout_ms: None,
            payload: Payload::ChatCompletions(
                crate::spearlet::execution::ai::ir::ChatCompletionsPayload {
                    model: "gpt-test".to_string(),
                    messages: Vec::new(),
                    tools: Vec::new(),
                    params: HashMap::new(),
                },
            ),
            extra: HashMap::new(),
        };

        continuation.apply(&mut req);
        assert_eq!(req.routing.backend.as_deref(), Some("ollama"));
        assert!(req.routing.pinned_backend.is_none());
    }
}
