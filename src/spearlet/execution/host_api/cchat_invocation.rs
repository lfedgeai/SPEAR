//! Single-turn chat work owns immutable inputs, not the host or its descriptor table.
//! 单轮聊天工作持有不可变输入，不持有 host 或描述符表。

use super::{
    cchat::{attach_response_metadata, parse_and_validate_openai_tool_calls, ChatSessionSnapshot},
    cchat_capture::{CapturedRequest, ChatCapture},
    cchat_mcp::ScopedMcpClient,
    cchat_response::{encode, task_error},
};
use crate::spearlet::{
    execution::{
        ai::{
            ir::{Payload, ResultPayload},
            normalize::chat::normalize_cchat_session,
            AiEngine,
        },
        hostcall::types::ChatResponse,
        runtime::task_scope::TaskContext,
    },
    mcp::registry_sync::McpRegistrySnapshot,
};
use serde_json::json;
#[cfg(test)]
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

#[cfg(test)]
mod tests;

pub(super) struct ChatInvocation {
    pub engine: Arc<AiEngine>,
    pub snapshot: ChatSessionSnapshot,
    pub registry: Option<Arc<McpRegistrySnapshot>>,
    pub capture: ChatCapture,
    pub metrics_enabled: bool,
}

impl ChatInvocation {
    pub async fn run(self, context: TaskContext) -> (ChatResponse, bool) {
        // Borrow the client inside cancellable work so cleanup survives dropping that future.
        // 可取消工作只借用 client，丢弃该 future 后所有者仍能执行清理。
        let mut mcp = ScopedMcpClient::new();
        let outcome = context.run(self.invoke(&mut mcp)).await;
        mcp.shutdown().await;
        outcome.unwrap_or_else(|failure| encode(task_error(failure), self.metrics_enabled, None))
    }

    async fn invoke(&self, mcp: &mut ScopedMcpClient) -> (ChatResponse, bool) {
        let injected = mcp
            .inject_tools(&self.snapshot, self.registry.as_deref(), vec![])
            .await;
        let request = CapturedRequest::new(normalize_cchat_session(&injected.snapshot));
        let req = &request.0;
        let metadata = HashMap::from([("mode".into(), "single".into())]);
        let response = match self.engine.invoke(req).await {
            Ok(response) => response,
            Err(error) => {
                self.capture
                    .cchat_persist_error_capture_layers(req, &error.to_string(), metadata)
                    .await;
                return encode(json!({"error": error}), self.metrics_enabled, None);
            }
        };
        self.capture
            .cchat_persist_success_capture_layers(
                req,
                &response.backend,
                response.backend_meta.as_ref(),
                &response.result,
                metadata,
            )
            .await;
        let model = match &req.payload {
            Payload::ChatCompletions(payload) => payload.model.as_str(),
            _ => "",
        };
        let value = match response.result {
            ResultPayload::Payload(value) => {
                match parse_and_validate_openai_tool_calls(
                    &value,
                    !injected.snapshot.tools.is_empty(),
                    &response.backend,
                ) {
                    Ok(_) => attach_response_metadata(
                        value,
                        &response.backend,
                        model,
                        response.backend_meta.as_ref(),
                    ),
                    Err(error) => error,
                }
            }
            ResultPayload::Error(error) => json!({"error": error}),
        };
        encode(
            value,
            self.metrics_enabled,
            Some(self.snapshot.messages.len()),
        )
    }
}
