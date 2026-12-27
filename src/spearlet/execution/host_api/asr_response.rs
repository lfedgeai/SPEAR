//! Guest-facing ASR response encoding, independent of scheduling and FD storage.
//! 面向 guest 的 ASR 响应编码，独立于调度和 FD 存储。

use crate::spearlet::execution::ai::{
    audio::asr_error,
    ir::{AiResponse, CanonicalError, ResultPayload},
};
use crate::spearlet::execution::runtime::task_scope::TaskFailure;
use serde_json::json;

pub(super) fn encode(
    result: Result<Result<AiResponse, CanonicalError>, TaskFailure>,
) -> (Vec<u8>, bool) {
    let result = result.unwrap_or_else(|error| {
        Err(match error {
            TaskFailure::Cancelled => asr_error("cancelled", "execution terminated", false),
            TaskFailure::Timeout => asr_error(
                "timeout",
                "ASR deadline exceeded; an upstream job may still be running",
                false,
            ),
            TaskFailure::Panicked => asr_error("runtime_error", "invocation task panicked", false),
        })
    });
    let value = match result {
        Ok(response) => match response.result {
            ResultPayload::Payload(mut value) => {
                value["_backend"] = serde_json::to_value(response.backend_meta).unwrap_or_default();
                value
            }
            ResultPayload::Error(error) => json!({"error": error}),
        },
        Err(error) => json!({"error": error}),
    };
    let failed = value.get("error").is_some();
    let bytes = serde_json::to_vec(&value)
        .unwrap_or_else(|_| br#"{"error":{"code":"serialization_failed"}}"#.to_vec());
    (bytes, failed)
}
