//! Borrowed guest-tool orchestration: async I/O, one synchronous ABI boundary, no spawned VM.
//! 借用 guest 的工具编排：异步 I/O、单一同步 ABI 边界，不启动后台 VM。

use super::{
    cchat::{
        attach_response_metadata, build_tool_name_to_offset, extract_openai_assistant_message,
        parse_and_validate_openai_tool_calls, redact_canonical_request_for_log,
        ChatSessionSnapshot,
    },
    cchat_capture::{CapturedRequest, ChatCapture},
    cchat_mcp::{InjectedMcpToolsSnapshot, ScopedMcpClient},
    cchat_response::{encode, task_error},
    DefaultHostApi,
};
use crate::spearlet::{
    execution::{
        ai::{
            ir::{AiRequest, AiResponse, ChatMessage, Payload, ResultPayload, ToolCall},
            normalize::chat::normalize_cchat_session,
            AiEngine,
        },
        hostcall::{
            response::{ResponsePublisher, ResponseState},
            types::{FdEntry, FdFlags, FdInner, FdKind, PollEvents},
        },
    },
    param_keys::{chat as chat_keys, mcp as mcp_keys},
};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc, time::Duration};

const DEFAULT_MAX_ITERATIONS: u64 = 32;
type LoopResult = Result<(Value, Option<usize>), i32>;

enum ToolTurn {
    Complete(Value),
    Calls(ChatMessage, Vec<ToolCall>),
}

#[derive(Default)]
pub(super) struct BackendAffinity {
    pinned_backend: Option<String>,
}

impl BackendAffinity {
    /// Keep affinity inside this invocation, without overriding explicit caller routing.
    /// 亲和性仅限本次调用，不覆盖调用者显式指定的路由。
    pub(super) fn apply(&self, request: &mut AiRequest) {
        if request.routing.backend.is_none() && request.routing.pinned_backend.is_none() {
            request.routing.pinned_backend = self.pinned_backend.clone();
        }
    }

    pub(super) fn observe_backend(&mut self, has_tools: bool, backend: &str) {
        if has_tools && self.pinned_backend.is_none() && !backend.trim().is_empty() {
            self.pinned_backend = Some(backend.into());
        }
    }
}

impl DefaultHostApi {
    pub fn cchat_send_with_tools<F>(&self, fd: i32, flags: i32, tool_exec: F) -> Result<i32, i32>
    where
        F: FnMut(i32, &str) -> Result<String, i32>,
    {
        if flags & 2 == 0 {
            return self.cchat_send(fd, flags);
        }
        if let Some(stop) = self.read_wasm_termination_request() {
            return Err(stop.errno);
        }
        let snapshot = self.cchat_snapshot(fd)?;
        let timeout = snapshot
            .params
            .get(chat_keys::TIMEOUT_MS)
            .and_then(Value::as_u64)
            .map(Duration::from_millis);
        let state = Arc::new(ResponseState::default());
        let response_fd = self.alloc_execution_fd(FdEntry {
            kind: FdKind::ChatResponse,
            flags: FdFlags::EMPTY,
            poll_mask: PollEvents::EMPTY,
            watchers: Default::default(),
            closed: false,
            inner: FdInner::ChatResponse(state.clone()),
        })?;
        let host_tasks = self.execution_scope.read().tasks.clone();
        let cancelled = self.execution_cancellation(state.cancel.clone());
        let mut runner = ToolLoop {
            host: self,
            fd,
            tool_exec,
            engine: self.ai_engine_holder.get(),
            capture: ChatCapture::new(self),
            backend_affinity: Default::default(),
            iteration: 0,
            total_calls: 0,
        };
        // No host/FD lock is held while polling work or calling back into the borrowed VM.
        // 轮询工作或回调借用的 VM 时，不持有 host/FD 锁。
        let result = self.block_on(host_tasks.run_inline(cancelled, timeout, |context| async {
            let mut mcp = ScopedMcpClient::new();
            let outcome = context.run(runner.run(&mut mcp)).await;
            mcp.shutdown().await;
            outcome
        }));
        let (value, count) = match result {
            Ok(Ok(Ok(output))) => output,
            Ok(Ok(Err(errno))) => {
                self.fd_table.close(response_fd);
                return Err(errno);
            }
            Ok(Err(failure)) | Err(failure) => (task_error(failure), None),
        };
        let (response, failed) = encode(value, flags & 1 != 0, count);
        ResponsePublisher::new(&self.fd_table, response_fd, state).complete(response, failed);
        Ok(response_fd)
    }
}

struct ToolLoop<'a, F> {
    host: &'a DefaultHostApi,
    fd: i32,
    tool_exec: F,
    engine: Arc<AiEngine>,
    capture: ChatCapture,
    backend_affinity: BackendAffinity,
    iteration: u32,
    total_calls: u32,
}

impl<F: FnMut(i32, &str) -> Result<String, i32>> ToolLoop<'_, F> {
    async fn run(&mut self, mcp: &mut ScopedMcpClient) -> LoopResult {
        loop {
            // Even immediately-ready adapters/callbacks must let cancellation win between steps.
            // 即使 adapter/回调立即完成，也要在步骤间让取消信号有机会生效。
            tokio::task::yield_now().await;
            let snapshot = self.host.cchat_snapshot(self.fd)?;
            let max_iterations = snapshot
                .params
                .get(chat_keys::MAX_ITERATIONS)
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_MAX_ITERATIONS)
                .min(128) as u32;
            let max_calls = snapshot
                .params
                .get(chat_keys::MAX_TOTAL_TOOL_CALLS)
                .or_else(|| snapshot.params.get(chat_keys::MAX_TOOL_CALLS))
                .and_then(Value::as_u64)
                .unwrap_or(32)
                .min(10_000) as u32;
            if self.iteration >= max_iterations {
                return Ok((limit_error("exceeded max_iterations"), None));
            }
            if self.total_calls > max_calls {
                return Ok((limit_error("exceeded max_total_tool_calls"), None));
            }
            let injected = self.host.cchat_inject_mcp_tools(&snapshot, mcp).await;
            let (assistant, calls) = match self.next_turn(&injected.snapshot).await {
                Ok(ToolTurn::Calls(assistant, calls)) => (assistant, calls),
                Ok(ToolTurn::Complete(value)) => {
                    if let Some(message) = extract_openai_assistant_message(&value) {
                        self.host.cchat_append_messages(self.fd, vec![message])?;
                    }
                    return Ok((value, Some(snapshot.messages.len())));
                }
                Err(error) => return Ok((error, None)),
            };
            // Reject an oversized round before any side effect or partial history is committed.
            // 在执行副作用或提交部分历史前拒绝超预算的整轮调用。
            if calls.len() > max_calls.saturating_sub(self.total_calls) as usize {
                return Ok((limit_error("exceeded max_total_tool_calls"), None));
            }
            let mut messages = vec![assistant];
            let offsets = build_tool_name_to_offset(&snapshot.tools);
            for call in &calls {
                tokio::task::yield_now().await;
                let output = self
                    .execute_tool(
                        &snapshot,
                        &injected,
                        mcp,
                        call,
                        offsets.get(&call.function.name).copied(),
                    )
                    .await;
                tracing::debug!(chat_fd = self.fd, iteration = self.iteration,
                    tool_name = %call.function.name, tool_call_id = %call.id,
                    output_len = output.len(), "chat tool execution completed");
                self.total_calls += 1;
                messages.push(ChatMessage {
                    role: "tool".into(),
                    content: Value::String(output),
                    tool_call_id: Some(call.id.clone()),
                    tool_calls: None,
                    name: None,
                });
            }
            self.host.cchat_append_messages(self.fd, messages)?;
            self.iteration += 1;
        }
    }

    async fn next_turn(&mut self, snapshot: &ChatSessionSnapshot) -> Result<ToolTurn, Value> {
        let mut request = normalize_cchat_session(snapshot);
        self.backend_affinity.apply(&mut request);
        let request = CapturedRequest::new(request);
        let response = self.invoke(&request.0).await?;
        let has_tools = !snapshot.tools.is_empty();
        self.backend_affinity
            .observe_backend(has_tools, &response.backend);
        let value = match response.result {
            ResultPayload::Payload(value) => value,
            ResultPayload::Error(error) => return Err(json!({"error":error})),
        };
        if let Some((assistant, calls)) =
            parse_and_validate_openai_tool_calls(&value, has_tools, &response.backend)?
        {
            return Ok(ToolTurn::Calls(assistant, calls));
        }
        let model = match &request.0.payload {
            Payload::ChatCompletions(payload) => payload.model.as_str(),
            _ => "",
        };
        Ok(ToolTurn::Complete(attach_response_metadata(
            value,
            &response.backend,
            model,
            response.backend_meta.as_ref(),
        )))
    }

    async fn invoke(&self, request: &AiRequest) -> Result<AiResponse, Value> {
        tracing::debug!(chat_fd = self.fd, iteration = self.iteration, total_calls = self.total_calls,
            request = ?redact_canonical_request_for_log(request), "chat tool-loop invocation");
        let metadata = HashMap::from([
            ("loop_iteration".into(), self.iteration.to_string()),
            ("mode".into(), "tool_loop".into()),
        ]);
        match self.engine.invoke(request).await {
            Ok(response) => {
                self.capture
                    .cchat_persist_success_capture_layers(
                        request,
                        &response.backend,
                        response.backend_meta.as_ref(),
                        &response.result,
                        metadata,
                    )
                    .await;
                Ok(response)
            }
            Err(error) => {
                self.capture
                    .cchat_persist_error_capture_layers(request, &error.to_string(), metadata)
                    .await;
                Err(json!({"error":error}))
            }
        }
    }

    async fn execute_tool(
        &mut self,
        snapshot: &ChatSessionSnapshot,
        injected: &InjectedMcpToolsSnapshot,
        mcp: &mut ScopedMcpClient,
        call: &ToolCall,
        offset: Option<i32>,
    ) -> String {
        let name = &call.function.name;
        let args = &call.function.arguments;
        if let Some(offset) = offset {
            return (self.tool_exec)(offset, args).unwrap_or_else(|errno|
                json!({"error":{"code":"tool_exec_failed","message":format!("tool rc: {errno}")}}).to_string());
        }
        if injected.mcp_tool_catalog.resolve(name).is_some()
            || name.starts_with(mcp_keys::tool::NAMESPACE_PREFIX_DOT)
            || name.starts_with(mcp_keys::tool::NAMESPACE_PREFIX_DBL_UNDERSCORE)
        {
            return self
                .host
                .cchat_exec_mcp_tool(snapshot, mcp, &injected.mcp_tool_catalog, name, args)
                .await
                .unwrap_or_else(|message| {
                    json!({"error":{"code":"mcp_tool_failed","message":message}}).to_string()
                });
        }
        json!({"error":{"code":"unknown_tool","message":format!("unknown tool: {name}")}})
            .to_string()
    }
}

fn limit_error(message: &str) -> Value {
    json!({"error":{"code":"tool_call_limit","message":message}})
}
