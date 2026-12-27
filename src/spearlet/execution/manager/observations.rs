//! Runtime logs, execution accounting and SMS observations.
//! 运行时日志、执行统计与 SMS 观测上报。
use super::*;

impl TaskExecutionManager {
    /// Count and publish a terminal result, never a Running acknowledgement.
    /// 只统计并发布终态，不将 Running 确认误计为完成。
    pub(super) fn record_terminal_result(
        &self,
        response: &crate::spearlet::execution::ExecutionResponse,
    ) {
        {
            let mut stats = self.statistics.write();
            stats.completed_executions += 1;
            stats.total_execution_time_ms += response.execution_time_ms;
            stats.average_execution_time_ms =
                stats.total_execution_time_ms as f64 / stats.completed_executions as f64;
            if response.is_successful() {
                stats.successful_executions += 1;
            } else {
                stats.failed_executions += 1;
            }
        }
        if !response.task_id.is_empty() {
            let mut meta = enrich_final_metadata(
                response.metadata.clone(),
                response.execution_time_ms,
                response.error_message.as_deref(),
            );
            meta.insert("execution_id".into(), response.execution_id.clone());
            self.sms_reporter.update_task_result(
                &response.task_id,
                String::new(),
                response.status.clone(),
                chrono::Utc::now().timestamp(),
                meta,
            );
        }
    }

    /// Mark execution as started in local runtime and SMS. / 在本地运行时与 SMS 中标记执行已开始。
    pub(super) async fn begin_execution_tracking(
        &self,
        instance: &Arc<TaskInstance>,
        invocation_id: &str,
        function_name: &str,
        execution_id: &str,
        started_at_ms: i64,
        log_next_seq: &mut u64,
    ) -> ExecutionResult<()> {
        self.bind_running_instance(instance, execution_id).await?;
        self.sms_reporter.report_instance(
            instance.task_id.clone(),
            instance.id().to_string(),
            execution_id.to_string(),
            started_at_ms,
            observed_instance_status_to_sms(&instance.status(), true) as i32,
            instance.is_bootstrapped(),
        );
        self.sms_reporter.report_execution(
            invocation_id.to_string(),
            instance.task_id.clone(),
            function_name.to_string(),
            instance.id().to_string(),
            execution_id.to_string(),
            runtime_execution_status_to_sms(RuntimeExecutionStatus::Running) as i32,
            started_at_ms,
            0,
            std::collections::HashMap::new(),
        );
        self.append_archive_logs(
            execution_id,
            log_next_seq,
            vec![ArchiveLogLine {
                ts_ms: Some(started_at_ms as u64),
                stream: Some("system".to_string()),
                level: Some("info".to_string()),
                message: format!(
                    "execution_started invocation_id={} task_id={} instance_id={} function_name={}",
                    invocation_id,
                    instance.task_id.clone(),
                    instance.id(),
                    function_name
                ),
            }],
        )
        .await;
        Ok(())
    }

    /// Let the selected runtime prepare execution-scoped log state before start.
    /// 让当前 runtime 在执行开始前准备 execution 作用域日志状态。
    pub(super) async fn prepare_runtime_logs(
        &self,
        instance: &Arc<TaskInstance>,
        execution_id: &str,
    ) {
        let Some(runtime) = self
            .runtime_manager
            .get_runtime(&instance.config.runtime_type)
        else {
            return;
        };
        let _ = runtime.prepare_execution_logs(instance, execution_id).await;
    }

    /// Let the selected runtime flush any execution-scoped logs it still owns.
    /// 让当前 runtime 刷新其仍持有的 execution 作用域日志。
    pub(super) async fn flush_runtime_logs(
        &self,
        instance: &Arc<TaskInstance>,
        execution_id: &str,
        log_next_seq: &mut u64,
        runtime_log_cursor: &mut u64,
    ) {
        let Some(runtime) = self
            .runtime_manager
            .get_runtime(&instance.config.runtime_type)
        else {
            return;
        };
        let _ = runtime
            .flush_execution_logs(
                instance,
                execution_id,
                runtime_log_cursor,
                log_next_seq,
                self.archive_writer.as_ref(),
            )
            .await;
    }

    /// Write the final completion log line and finalize log ingestion. / 写入最终完成日志并结束日志摄取。
    pub(super) async fn seal_execution_logs(
        &self,
        execution_id: &str,
        completed_at_ms: i64,
        final_state: FinalExecutionState,
        duration_ms: u64,
        log_next_seq: &mut u64,
    ) {
        self.append_archive_logs(
            execution_id,
            log_next_seq,
            vec![build_completion_log_line(
                completed_at_ms,
                final_state,
                duration_ms,
            )],
        )
        .await;
        let _ = self.archive_writer.finalize(execution_id).await;
    }

    /// Report the final execution and instance state after completion. / 在完成后上报最终执行态与实例态。
    pub(super) fn report_final_execution_state(
        &self,
        invocation_id: &str,
        task_id: &str,
        function_name: &str,
        instance_id: &str,
        execution_id: &str,
        final_state: FinalExecutionState,
        started_at_ms: i64,
        completed_at_ms: i64,
        current_execution_id: &str,
        instance_status: i32,
        instance_bootstrapped: bool,
        metadata: std::collections::HashMap<String, String>,
    ) {
        self.sms_reporter.report_execution(
            invocation_id.to_string(),
            task_id.to_string(),
            function_name.to_string(),
            instance_id.to_string(),
            execution_id.to_string(),
            final_state.sms_status,
            started_at_ms,
            completed_at_ms,
            metadata,
        );
        self.sms_reporter.report_instance(
            task_id.to_string(),
            instance_id.to_string(),
            current_execution_id.to_string(),
            completed_at_ms,
            instance_status,
            instance_bootstrapped,
        );
    }

    /// Append execution log lines through the configured archive backend.
    /// 通过当前配置的 archive backend 追加 execution 日志行。
    pub(super) async fn append_archive_logs(
        &self,
        execution_id: &str,
        next_seq: &mut u64,
        lines: Vec<ArchiveLogLine>,
    ) {
        let Ok(result) = self
            .archive_writer
            .append_logs(execution_id, *next_seq, lines)
            .await
        else {
            return;
        };
        if result.next_seq > 0 {
            *next_seq = (*next_seq).max(result.next_seq);
        }
    }
}
