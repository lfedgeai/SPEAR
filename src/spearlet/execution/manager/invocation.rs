//! Invocation admission and the direct submission handle.
//! 调用准入与直接提交句柄。
use super::{
    ExecutionCompletionEvent, ExecutionContext, ExecutionError, ExecutionResult, ExecutionState,
    DEFAULT_ENTRY_FUNCTION_NAME,
};
use crate::proto::spearlet::{ExecutionMode as ProtoExecutionMode, InvokeRequest};
use crate::spearlet::execution::{runtime::ExecutionMode, ExecutionResponse};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::SystemTime;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug)]
pub(super) struct ExecutionWorkItem {
    /// Invocation ID / 调用 ID
    pub invocation_id: String,
    /// Task ID / 任务 ID
    pub task_id: String,
    /// Execution context / 执行上下文
    pub execution_context: ExecutionContext,
    /// Response sender / 响应发送器
    pub response_sender: oneshot::Sender<ExecutionResult<ExecutionResponse>>,
}

/// Submission does not own runtime workers or their lifecycle.
/// 提交句柄不负责运行时工作任务或其生命周期。
#[derive(Clone)]
pub struct Invocation {
    request_counter: Arc<AtomicU64>,
    work_sender: Arc<parking_lot::RwLock<Option<mpsc::UnboundedSender<ExecutionWorkItem>>>>,
    executions: Arc<ExecutionState>,
    completion_sender: mpsc::UnboundedSender<ExecutionCompletionEvent>,
}
impl Invocation {
    pub(super) fn new(
        executions: Arc<ExecutionState>,
        completion_sender: mpsc::UnboundedSender<ExecutionCompletionEvent>,
    ) -> Self {
        Self {
            request_counter: Arc::default(),
            work_sender: Arc::default(),
            executions,
            completion_sender,
        }
    }

    pub(super) fn open(&self) -> mpsc::UnboundedReceiver<ExecutionWorkItem> {
        let (tx, rx) = mpsc::unbounded_channel();
        *self.work_sender.write() = Some(tx);
        rx
    }

    pub(super) fn close(&self) {
        self.work_sender.write().take();
    }
    /// Admit an existing-task request and await the worker's first response.
    /// 接纳已有任务的调用并等待工作任务的首次响应。
    pub async fn submit(&self, request: InvokeRequest) -> ExecutionResult<ExecutionResponse> {
        let (response_sender, response_receiver) = oneshot::channel();
        let item = self.prepare(request, response_sender)?;
        // Keep a sender only through enqueue. Closing admission then drains accepted work.
        // 发送端仅保留至入队，关闭准入后仍能排空已接纳的请求。
        let sender =
            self.work_sender
                .read()
                .clone()
                .ok_or_else(|| ExecutionError::RuntimeError {
                    message: "Execution workers are not accepting requests".into(),
                })?;
        let context = &item.execution_context;
        self.executions.admit(ExecutionResponse {
            execution_id: context.execution_id.clone(),
            invocation_id: item.invocation_id.clone(),
            task_id: item.task_id.clone(),
            function_name: context.function_name.clone(),
            instance_id: String::new(),
            output_data: Vec::new(),
            status: "pending".into(),
            error_message: None,
            execution_time_ms: 0,
            metadata: Default::default(),
            timestamp: SystemTime::now(),
        })?;
        if let Err(rejected) = sender.send(item) {
            let err = ExecutionError::RuntimeError {
                message: "Failed to submit execution request".into(),
            };
            self.executions
                .worker_error(&rejected.0.execution_context.execution_id, &err, 0);
            return Err(err);
        }
        drop(sender);
        response_receiver
            .await
            .map_err(|_| ExecutionError::RuntimeError {
                message: "Execution request was cancelled".into(),
            })?
    }

    fn prepare(
        &self,
        request: InvokeRequest,
        response_sender: oneshot::Sender<ExecutionResult<ExecutionResponse>>,
    ) -> ExecutionResult<ExecutionWorkItem> {
        if request.task_id.is_empty() {
            return Err(ExecutionError::InvalidRequest {
                message: "Missing task_id".to_string(),
            });
        }

        let execution_id = if request.execution_id.is_empty() {
            format!(
                "req-{}",
                self.request_counter.fetch_add(1, Ordering::SeqCst)
            )
        } else {
            request.execution_id
        };

        let invocation_id = if request.invocation_id.is_empty() {
            execution_id.clone()
        } else {
            request.invocation_id
        };

        let mode =
            ProtoExecutionMode::try_from(request.mode).unwrap_or(ProtoExecutionMode::Unspecified);
        let execution_mode = match mode {
            ProtoExecutionMode::Async => ExecutionMode::Async,
            ProtoExecutionMode::Sync | ProtoExecutionMode::Unspecified => ExecutionMode::Sync,
        };

        let wait = matches!(execution_mode, ExecutionMode::Sync);

        let input = request.input.unwrap_or_default();
        let function_name = if request.function_name.is_empty() {
            DEFAULT_ENTRY_FUNCTION_NAME.to_string()
        } else {
            request.function_name
        };

        let mut context_data = std::collections::HashMap::new();
        for (k, v) in request.metadata {
            context_data.insert(k, serde_json::Value::String(v));
        }

        let execution_context = ExecutionContext {
            execution_id,
            function_name,
            payload: input.data,
            headers: request.headers,
            timeout_ms: request.timeout_ms,
            execution_mode,
            wait,
            context_data,
            completion_tx: Some(self.completion_sender.clone()),
        };

        Ok(ExecutionWorkItem {
            invocation_id,
            task_id: request.task_id,
            execution_context,
            response_sender,
        })
    }
}
