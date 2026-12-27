//! Shared guest result encoding for single-turn and tool-loop chat.
//! 单轮聊天与工具循环共用的 guest 结果编码。

use crate::spearlet::execution::{hostcall::types::ChatResponse, runtime::task_scope::TaskFailure};
use serde_json::{json, Value};

pub(super) fn task_error(failure: TaskFailure) -> Value {
    let (code, message) = match failure {
        TaskFailure::Cancelled => ("cancelled", "chat execution terminated"),
        TaskFailure::Timeout => ("timeout", "chat invocation deadline exceeded"),
        TaskFailure::Panicked => ("runtime_error", "chat invocation task panicked"),
    };
    json!({"error": {"code": code, "message": message, "retryable": false}})
}

pub(super) fn encode(
    value: Value,
    metrics_enabled: bool,
    message_count: Option<usize>,
) -> (ChatResponse, bool) {
    let failed = value.get("error").is_some();
    // Preserve the existing metrics contract; provider usage remains in the payload.
    // 保留既有 metrics 契约；厂商 usage 仍位于 payload 中。
    let metrics = message_count
        .map(|count| {
            json!({
                "prompt_tokens": count, "completion_tokens": 1, "total_tokens": count + 1,
            })
        })
        .unwrap_or_else(|| json!({}));
    (
        ChatResponse {
            bytes: value.to_string().into_bytes(),
            metrics_bytes: if metrics_enabled {
                metrics.to_string().into_bytes()
            } else {
                vec![]
            },
        },
        failed,
    )
}
