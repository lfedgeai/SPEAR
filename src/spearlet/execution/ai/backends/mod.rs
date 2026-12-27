pub mod asr_openai_http;
pub mod asr_qwen_http;
pub mod asr_transport;
pub mod chat_http;
pub mod http_json;
pub mod ollama_chat;
mod qwen_temporary_upload;
pub mod rt_asr_openai_ws;
pub mod rt_asr_qwen_ws;
pub mod stub;

// Share canonical profile names without backend-kind aliases.
// 共享规范 profile 名称，不保留 backend-kind 别名。
pub use crate::ai_backend_types::{
    API_PROFILE_INTERNAL_STUB, API_PROFILE_OLLAMA_CHAT_HTTP, API_PROFILE_OPENAI_CHAT_HTTP,
    API_PROFILE_OPENAI_REALTIME_ASR_WS, API_PROFILE_QWEN_REALTIME_ASR_WS,
};

use crate::spearlet::execution::ai::ir::{AiRequest, AiResponse, CanonicalError};
use crate::spearlet::execution::ai::streaming::StreamingPlan;

/// Dropping an invocation cancels its local network work, not an upstream job.
/// 丢弃调用会取消本地网络工作，但不代表取消上游任务。
pub type InvocationFuture<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<AiResponse, CanonicalError>> + Send + 'a>,
>;

pub trait BackendAdapter: Send + Sync {
    fn name(&self) -> &str;

    /// Refine routing when operation/transport alone cannot describe input constraints.
    /// operation/transport 不足以表达输入约束时，进一步筛选路由。
    fn supports_request(&self, _req: &AiRequest) -> bool {
        true
    }

    /// Return work without choosing its executor or spawning a task.
    /// 返回待执行工作，不选择执行器，也不自行启动任务。
    fn invoke<'a>(&'a self, req: &'a AiRequest) -> InvocationFuture<'a> {
        Box::pin(async move {
            Err(CanonicalError {
                code: "unsupported_operation".into(),
                message: "single-result invocation is not supported".into(),
                retryable: false,
                operation: Some(req.operation.clone()),
            })
        })
    }

    fn streaming_plan(&self, req: &AiRequest) -> Result<StreamingPlan, CanonicalError> {
        Err(CanonicalError {
            code: "unsupported_streaming".to_string(),
            message: "streaming not supported".to_string(),
            retryable: false,
            operation: Some(req.operation.clone()),
        })
    }
}
