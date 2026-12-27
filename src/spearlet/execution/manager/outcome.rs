//! Handle runtime return values and hand off asynchronous completions.
//! 处理运行时返回值并移交异步完成上下文。
use super::*;
use crate::spearlet::execution::runtime::RuntimeExecutionResponse;

/// Tracking data shared by the three outcomes of runtime.execute.
/// runtime.execute 三种返回路径共用的执行登记信息。
pub(super) struct StartedInvocation {
    pub(super) execution_id: String,
    pub(super) invocation_id: String,
    pub(super) task_id: String,
    pub(super) function_name: String,
    pub(super) instance: Arc<TaskInstance>,
    pub(super) started_at_ms: i64,
    pub(super) log_next_seq: u64,
}

impl TaskExecutionManager {
    /// Store an inflight async execution context and return the public running response.
    /// 保存进行中的异步执行上下文，并返回对外 running 响应。
    pub(super) async fn handle_running_response(
        &self,
        started: StartedInvocation,
        metadata: std::collections::HashMap<String, String>,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> crate::spearlet::execution::ExecutionResponse {
        let StartedInvocation {
            execution_id,
            invocation_id,
            task_id,
            function_name,
            instance,
            started_at_ms,
            log_next_seq,
        } = started;
        let instance_id = instance.id().to_owned();
        if let Some((ctx, event)) = self.pending_completions.register_context(
            &execution_id,
            InflightAsyncExecution {
                _permit: permit,
                invocation_id: invocation_id.clone(),
                task_id: task_id.clone(),
                function_name: function_name.clone(),
                instance,
                started_at_ms,
                log_next_seq,
                runtime_log_cursor: 0,
            },
        ) {
            self.finish_async_execution(ctx, event).await;
        }

        crate::spearlet::execution::ExecutionResponse {
            execution_id,
            invocation_id,
            task_id,
            function_name,
            instance_id,
            status: "running".to_string(),
            output_data: Vec::new(),
            execution_time_ms: 0,
            error_message: None,
            metadata,
            timestamp: SystemTime::now(),
        }
    }

    /// Settle an immediate response without handing the permit to the pending completion table.
    /// 立即返回的结果在此收尾，不向待配对表移交许可。
    pub(super) async fn finish_immediate_response(
        &self,
        started: StartedInvocation,
        response: RuntimeExecutionResponse,
    ) -> crate::spearlet::execution::ExecutionResponse {
        let StartedInvocation {
            execution_id,
            invocation_id,
            task_id,
            function_name,
            instance,
            started_at_ms,
            mut log_next_seq,
        } = started;
        let mut error_message = response.error.as_ref().map(Self::extract_error_message);
        let metadata = stringify_runtime_metadata(response.metadata);
        let completed_at_ms = chrono::Utc::now().timestamp_millis();
        self.pending_completions.discard(&execution_id);
        let status = match response.execution_status {
            RuntimeExecutionStatus::Completed if error_message.is_some() => {
                RuntimeExecutionStatus::Failed
            }
            RuntimeExecutionStatus::Pending | RuntimeExecutionStatus::Unknown => {
                RuntimeExecutionStatus::Failed
            }
            status => status,
        };
        let final_state = self
            .executions
            .settle(&execution_id, status, &mut error_message);
        // Only the SMS report gets enriched metadata. / 仅 SMS 上报使用补充后的元数据。
        let final_meta = enrich_final_metadata(
            metadata.clone(),
            response.duration_ms,
            error_message.as_deref(),
        );
        if final_state.public_status == "completed"
            && function_name == crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME
        {
            instance.set_bootstrapped(true);
        }
        instance.clear_execution_if_current(&execution_id);
        self.executions.unbind(instance.id(), &execution_id);
        let mut cursor = 0;
        self.flush_runtime_logs(&instance, &execution_id, &mut log_next_seq, &mut cursor)
            .await;
        debug!(execution_id = %execution_id, invocation_id = %invocation_id, instance_id = %instance.id(), final_status = final_state.sms_status, "manager.logs.finalize.plan");
        self.seal_execution_logs(
            &execution_id,
            completed_at_ms,
            final_state,
            response.duration_ms,
            &mut log_next_seq,
        )
        .await;
        self.report_final_execution_state(
            &invocation_id,
            &instance.task_id,
            &function_name,
            instance.id(),
            &execution_id,
            final_state,
            started_at_ms,
            completed_at_ms,
            "",
            observed_instance_status_to_sms(&instance.status(), false) as i32,
            instance.is_bootstrapped(),
            final_meta,
        );
        crate::spearlet::execution::ExecutionResponse {
            execution_id,
            invocation_id,
            task_id,
            function_name,
            instance_id: instance.id().to_owned(),
            output_data: response.data,
            status: final_state.public_status.to_string(),
            error_message,
            execution_time_ms: response.duration_ms,
            metadata,
            timestamp: SystemTime::now(),
        }
    }

    /// Handle a runtime execution error after start bookkeeping has already happened. / 处理运行时执行报错，此时启动期记账已经完成。
    pub(super) async fn finish_after_runtime_error(
        &self,
        mut started: StartedInvocation,
        error: &ExecutionError,
    ) {
        let instance = &started.instance;
        let execution_id = started.execution_id.as_str();
        self.pending_completions.discard(execution_id);
        let completed_at_ms = chrono::Utc::now().timestamp_millis();
        let mut reason = Some(error.to_string());
        let final_state = self.executions.settle(
            execution_id,
            crate::spearlet::execution::execution_finalize::error_status(error),
            &mut reason,
        );
        let duration_ms = completed_at_ms.saturating_sub(started.started_at_ms).max(0) as u64;
        let mut cursor = 0;
        self.flush_runtime_logs(
            instance,
            execution_id,
            &mut started.log_next_seq,
            &mut cursor,
        )
        .await;
        self.seal_execution_logs(
            execution_id,
            completed_at_ms,
            final_state,
            duration_ms,
            &mut started.log_next_seq,
        )
        .await;

        let metadata = enrich_final_metadata(Default::default(), duration_ms, reason.as_deref());
        instance.clear_execution_if_current(execution_id);
        self.executions.unbind(instance.id(), execution_id);
        self.report_final_execution_state(
            &started.invocation_id,
            &instance.task_id,
            &started.function_name,
            instance.id(),
            execution_id,
            final_state,
            started.started_at_ms,
            completed_at_ms,
            "",
            observed_instance_status_to_sms(&instance.status(), false) as i32,
            instance.is_bootstrapped(),
            metadata,
        );
    }
}
