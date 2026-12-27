//! Worker dispatch, runtime selection and execution.
//! 工作任务分发、运行时选择与执行。
use super::invocation::ExecutionWorkItem;
use super::outcome::StartedInvocation;
use super::*;

impl TaskExecutionManager {
    /// Main execution loop / 主执行循环
    pub(super) async fn run_execution_work_loop(
        &self,
        mut work_receiver: mpsc::UnboundedReceiver<ExecutionWorkItem>,
    ) -> Result<(), tokio::task::JoinError> {
        info!("Starting execution loop");
        let mut requests = tokio::task::JoinSet::new();
        let mut failure = None;
        loop {
            tokio::select! {
                next = work_receiver.recv() => {
                    let Some(request) = next else { break };
                    let manager = self.clone();
                    requests.spawn(async move { manager.process_execution_work_item(request).await });
                }
                Some(result) = requests.join_next(), if !requests.is_empty() => {
                    if let Err(error) = result { failure.get_or_insert(error); }
                }
            }
        }
        while let Some(result) = requests.join_next().await {
            if let Err(error) = result {
                failure.get_or_insert(error);
            }
        }
        failure.map_or(Ok(()), Err)
    }

    async fn process_execution_work_item(&self, request: ExecutionWorkItem) {
        let start_time = Instant::now();
        let execution_id = request.execution_context.execution_id.clone();
        debug!(execution_id = %execution_id, "Execution request received");

        // Update statistics / 更新统计信息
        {
            let mut stats = self.statistics.write();
            stats.total_executions += 1;
        }

        // A queued cancellation must not enter the runtime after a permit becomes free.
        // 排队期间取消的执行不能在取得许可后进入运行时。
        let result = match self.execution_semaphore.clone().acquire_owned().await {
            Ok(permit) => match self.executions.start(&execution_id, None) {
                Ok(()) => {
                    self.execute_existing_task_invocation(
                        request.invocation_id,
                        request.task_id,
                        request.execution_context,
                        permit,
                    )
                    .await
                }
                Err(err) => Err(err),
            },
            Err(_) => Err(ExecutionError::ExecutionTerminated {
                message: "Execution workers stopped before dispatch".into(),
            }),
        };
        let execution_time = start_time.elapsed();
        let execution_time_ms = execution_time.as_millis() as u64;
        match &result {
            Ok(resp) => {
                debug!(execution_id = %execution_id, status = %resp.status, duration_ms = execution_time_ms, "Execution finished");
            }
            Err(e) => {
                warn!(execution_id = %execution_id, error = %e.to_string(), duration_ms = execution_time_ms, "Execution failed");
            }
        }

        match &result {
            Ok(response) => {
                self.executions.worker_result(response.clone());
                if response.is_completed() {
                    self.record_terminal_result(response);
                }
            }
            Err(error) => {
                if let Some(response) =
                    self.executions
                        .worker_error(&execution_id, error, execution_time_ms)
                {
                    self.record_terminal_result(&response);
                }
            }
        }

        // Send response / 发送响应
        let _ = request.response_sender.send(result);
    }

    /// Resolve the task locally, fetching it on a cache miss. / 优先使用本地 Task，缺失时拉取。
    async fn ensure_local_task_for_invocation(&self, task_id: &str) -> ExecutionResult<Arc<Task>> {
        if let Some(task) = self.tasks.get(task_id) {
            Ok(task.clone())
        } else {
            self.fetch_and_materialize_local_task_by_id(task_id).await
        }
    }

    async fn execute_existing_task_invocation(
        &self,
        invocation_id: String,
        task_id: String,
        execution_context: ExecutionContext,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> ExecutionResult<crate::spearlet::execution::ExecutionResponse> {
        let task = self.ensure_local_task_for_invocation(&task_id).await?;

        let instance = self
            .scheduler
            .select_instance(&task)
            .await?
            .ok_or_else(|| ExecutionError::SchedulingError {
                message: format!("No ready instances available for task {}", task.id()),
            })?;

        let function_name = execution_context.function_name.clone();
        let runtime = self
            .runtime_manager
            .get_runtime(&task.spec.runtime_type)
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: format!("Runtime not found for type: {:?}", task.spec.runtime_type),
            })?;
        let execution_id = execution_context.execution_id.clone();
        let started_at_ms = chrono::Utc::now().timestamp_millis();
        let mut log_next_seq: u64 = 1;

        self.prepare_runtime_logs(&instance, &execution_id)
            .await;

        self.begin_execution_tracking(
            &instance,
            &invocation_id,
            &function_name,
            &execution_id,
            started_at_ms,
            &mut log_next_seq,
        )
        .await?;

        let started = StartedInvocation {
            execution_id,
            invocation_id,
            task_id,
            function_name,
            instance,
            started_at_ms,
            log_next_seq,
        };
        let runtime_response = match runtime.execute(&started.instance, execution_context).await {
            Ok(r) => r,
            Err(e) => {
                self.finish_after_runtime_error(started, &e).await;
                return Err(e);
            }
        };

        debug!(
            execution_id = %started.execution_id,
            invocation_id = %started.invocation_id,
            instance_id = %started.instance.id(),
            runtime_type = ?started.instance.config.runtime_type,
            runtime_execution_mode = ?runtime_response.execution_mode,
            runtime_execution_status = ?runtime_response.execution_status,
            runtime_duration_ms = runtime_response.duration_ms,
            "runtime.execute.returned"
        );

        Ok(match runtime_response.execution_status {
            RuntimeExecutionStatus::Running => {
                let metadata = stringify_runtime_metadata(runtime_response.metadata);
                self.handle_running_response(started, metadata, permit)
                    .await
            }
            _ => {
                self.finish_immediate_response(started, runtime_response)
                    .await
            }
        })
    }
}
