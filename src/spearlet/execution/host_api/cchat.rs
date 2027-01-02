use super::errno::{EACCES, EBADF, EINVAL, EIO};
use crate::proto::sms::{McpServerRecord, McpTransport};
use crate::spearlet::execution::ai::ir::{AiRequest, BackendResponseMetadata, Payload};
use crate::spearlet::execution::ai::ir::{ChatMessage, ToolCall};
use crate::spearlet::execution::host_api::DefaultHostApi;
use crate::spearlet::execution::hostcall::types::{
    ChatSessionState, FdEntry, FdFlags, FdInner, FdKind, PollEvents,
};
#[cfg(test)]
use crate::spearlet::mcp::budgets::clamp_mcp_list_tools_timeout_ms;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use crate::spearlet::mcp::policy::McpSessionParams;
use crate::spearlet::mcp::task_subset::{task_default_session_params, McpTaskPolicy};
use crate::spearlet::param_keys::{chat as chat_keys, mcp as mcp_keys};

pub(super) fn redact_canonical_request_for_log(req: &AiRequest) -> AiRequest {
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
        .filter(|server| !crate::mcp_catalog::is_builtin(&server.server_id))
        .map(|server| {
            json!({
                "server_id": server.server_id,
                "display_name": server.display_name,
                "kind": "external",
                "transport": mcp_transport_name(server.transport),
                "is_available": true,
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
pub(super) fn attach_response_metadata(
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
        self.cchat_append_message(
            fd,
            ChatMessage {
                role,
                content: serde_json::Value::String(content),
                tool_call_id: None,
                tool_calls: None,
                name: None,
            },
        )
    }

    /// Append one chat message whose content is already structured JSON.
    /// 追加一条 content 已经是结构化 JSON 的 chat message。
    pub fn cchat_write_json_msg(&self, fd: i32, role: String, content: serde_json::Value) -> i32 {
        self.cchat_append_message(
            fd,
            ChatMessage {
                role,
                content,
                tool_call_id: None,
                tool_calls: None,
                name: None,
            },
        )
    }

    pub fn cchat_append_message(&self, fd: i32, msg: ChatMessage) -> i32 {
        self.cchat_append_messages(fd, vec![msg])
            .map(|_| 0)
            .unwrap_or_else(|errno| errno)
    }

    /// Publish complete tool rounds atomically; snapshots never see missing tool results.
    /// 原子发布完整工具轮次，快照不会观察到缺少工具结果的半轮历史。
    pub(super) fn cchat_append_messages(
        &self,
        fd: i32,
        messages: Vec<ChatMessage>,
    ) -> Result<(), i32> {
        let Some(entry) = self.fd_table.get(fd) else {
            return Err(-EBADF);
        };
        let mut e = match entry.lock() {
            Ok(v) => v,
            Err(_) => return Err(-EIO),
        };
        if e.closed {
            return Err(-EBADF);
        }
        let FdInner::ChatSession(s) = &mut e.inner else {
            return Err(-EBADF);
        };
        s.messages.extend(messages);
        Ok(())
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
        let result = r.result.lock().map_err(|_| -EIO)?;
        let Some(response) = result.as_ref() else {
            return Err(-libc::EAGAIN);
        };
        if response.metrics_bytes.is_empty() {
            Ok(b"{}".to_vec())
        } else {
            Ok(response.metrics_bytes.clone())
        }
    }

    /// Return one policy-filtered catalog of builtin and external capabilities.
    /// 返回经过统一策略过滤的内建与外部能力目录。
    pub fn cchat_ctl_get_available_mcp_servers(&self, fd: i32) -> Result<Vec<u8>, i32> {
        let snapshot = self.cchat_get_session_snapshot(fd)?;
        let mut payload = match self.mcp_registry.as_ref() {
            Some(cache) => {
                let registry = cache.snapshot();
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
        // Apply the same task allowlist to both kinds; selection never grants access.
        // 对两类能力使用相同 Task 白名单；选择本身不授予访问权限。
        let servers = payload["servers"].as_array_mut().ok_or(-EIO)?;
        for mut provider in self
            .builtin_mcp_registry
            .discovery(&self.builtin_tool_context())
        {
            let id = provider["server_id"].as_str().ok_or(-EIO)?.to_string();
            let Some(policy) = self.mcp_task_policy.as_deref() else {
                continue;
            };
            if !policy.enabled || !policy.allowed_server_ids.contains(&id) {
                continue;
            }
            provider["is_enabled_by_default"] =
                Value::Bool(policy.default_enabled_server_ids.contains(&id));
            provider["is_selected"] = Value::Bool(snapshot.mcp.server_ids.contains(&id));
            servers.push(provider);
        }
        servers.sort_by(|a, b| a["server_id"].as_str().cmp(&b["server_id"].as_str()));
        serde_json::to_vec(&payload).map_err(|_| -EIO)
    }

    pub fn cchat_send(&self, fd: i32, flags: i32) -> Result<i32, i32> {
        use crate::spearlet::execution::hostcall::response::{ResponsePublisher, ResponseState};

        if let Some(stop) = self.read_wasm_termination_request() {
            return Err(stop.errno);
        }
        let snapshot = self.cchat_get_session_snapshot(fd)?;
        let timeout = snapshot
            .params
            .get(chat_keys::TIMEOUT_MS)
            .and_then(Value::as_u64)
            .map(Duration::from_millis);
        let invocation = super::cchat_invocation::ChatInvocation {
            engine: self.ai_engine_holder.get(),
            snapshot,
            registry: self.mcp_registry.as_ref().map(|cache| cache.snapshot()),
            capture: super::cchat_capture::ChatCapture::new(self),
            metrics_enabled: (flags & 1) != 0,
        };
        let state = Arc::new(ResponseState::default());
        let resp_fd = self.alloc_execution_fd(FdEntry {
            kind: FdKind::ChatResponse,
            flags: FdFlags::default(),
            poll_mask: PollEvents::default(),
            watchers: HashSet::new(),
            closed: false,
            inner: FdInner::ChatResponse(state.clone()),
        })?;
        let publisher = ResponsePublisher::new(&self.fd_table, resp_fd, state.clone());
        let cancelled = self.execution_cancellation(state.cancel.clone());
        // Discovery, routing, model I/O and capture all belong to the tracked invocation.
        // 工具发现、路由、模型 I/O 与归档都属于被跟踪的调用。
        let accepted = self.execution_scope.read().tasks.spawn_with_context(
            &self.task_runtime,
            cancelled,
            timeout,
            move |context| async move {
                let (response, failed) = invocation.run(context).await;
                publisher.complete(response, failed);
            },
        );
        if !accepted {
            self.fd_table.close(resp_fd);
            return Err(-libc::ECANCELED);
        }
        Ok(resp_fd)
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
        if e.closed {
            return Err(-EBADF);
        }
        let state = r.clone();
        let nonblocking = e.flags.contains(FdFlags::O_NONBLOCK);
        drop(e);
        state
            .recv(nonblocking, || {
                self.read_wasm_termination_request().map(|stop| stop.errno)
            })
            .map(|response| response.bytes)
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
}

pub(super) fn build_tool_name_to_offset(tools: &[(i32, String)]) -> HashMap<String, i32> {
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
pub(super) fn parse_and_validate_openai_tool_calls(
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

pub(super) fn extract_openai_assistant_message(v: &serde_json::Value) -> Option<ChatMessage> {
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
    use super::super::{cchat_mcp::ScopedMcpClient, cchat_tool_loop::BackendAffinity};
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
    fn test_builtin_core_tools_are_hidden_when_mcp_is_disabled() {
        // The global MCP switch now applies to builtins as well.
        // MCP 总开关现在也约束内建能力。
        let mut config = HashMap::new();
        crate::mcp_catalog::apply_creation_defaults(&mut config);
        let api = DefaultHostApi::new(RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: ResourcePoolConfig::default(),
        })
        .with_instance_id("instance-1".to_string())
        .with_task_policy(
            "task-1".into(),
            Arc::new(crate::spearlet::mcp::task_subset::parse_task_config(
                &config,
            )),
        );
        let fd = api.cchat_create();
        assert!(fd > 0);
        assert_eq!(
            api.cchat_ctl_set_param(fd, mcp_param_keys::ENABLED.to_string(), Value::Bool(false),),
            0
        );

        let snapshot = api.cchat_snapshot(fd).expect("snapshot");
        assert!(!snapshot.mcp.enabled);

        let mut mcp_client = ScopedMcpClient::new();
        let injected = api.block_on(api.cchat_inject_mcp_tools(&snapshot, &mut mcp_client));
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
            resolved_mailbox_state.is_none(),
            "disabled MCP must not advertise builtin tools, got {tool_names:?}"
        );
        assert!(tool_names.is_empty());
    }

    #[test]
    fn test_backend_affinity_pins_first_backend_for_follow_up_rounds() {
        let mut affinity = BackendAffinity::default();
        affinity.observe_backend(true, "openai-prod");

        let mut req = AiRequest {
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

        affinity.apply(&mut req);
        assert_eq!(req.routing.pinned_backend.as_deref(), Some("openai-prod"));
    }

    #[test]
    fn test_backend_affinity_keeps_explicit_backend_authoritative() {
        let mut affinity = BackendAffinity::default();
        affinity.observe_backend(true, "openai-prod");

        let mut req = AiRequest {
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

        affinity.apply(&mut req);
        assert_eq!(req.routing.backend.as_deref(), Some("ollama"));
        assert!(req.routing.pinned_backend.is_none());
    }
}
