//! Rendezvous between runtime notification and the invocation returning Running.
//! 将运行时完成通知与调用返回 Running 两个时点配对。
use super::{
    enrich_final_metadata, observed_instance_status_to_sms, stringify_runtime_metadata,
    ExecutionCompletionEvent, ExecutionPublicStatus, FinalExecutionState, InflightAsyncExecution,
    TaskExecutionManager,
};
use dashmap::{mapref::entry::Entry, DashMap};
use std::{collections::HashMap, time::SystemTime};
use tracing::info;

/// Only unpaired executions are present; removing a pair claims its finalization.
/// 仅保存尚未配对的执行；取走配对的双方即取得收尾权。
#[derive(Default)]
pub(super) struct PendingCompletions(DashMap<String, Awaiting>);
enum Awaiting {
    Both,
    Context(ExecutionCompletionEvent),
    Event(InflightAsyncExecution),
}
type Claimed = (InflightAsyncExecution, ExecutionCompletionEvent);

impl PendingCompletions {
    pub(super) fn begin(&self, id: &str) {
        self.0.insert(id.to_owned(), Awaiting::Both);
    }
    pub(super) fn discard(&self, id: &str) {
        self.0.remove(id);
    }
    pub(super) fn register_context(
        &self,
        id: &str,
        context: InflightAsyncExecution,
    ) -> Option<Claimed> {
        let Entry::Occupied(mut slot) = self.0.entry(id.to_owned()) else {
            return None;
        };
        match slot.get() {
            Awaiting::Both => {
                slot.insert(Awaiting::Event(context));
                None
            }
            Awaiting::Context(_) => {
                let Awaiting::Context(event) = slot.remove() else {
                    unreachable!()
                };
                Some((context, event))
            }
            Awaiting::Event(_) => None,
        }
    }
    pub(super) fn record_completion(&self, event: ExecutionCompletionEvent) -> Option<Claimed> {
        let Entry::Occupied(mut slot) = self.0.entry(event.execution_id.clone()) else {
            return None;
        };
        match slot.get() {
            Awaiting::Both => {
                slot.insert(Awaiting::Context(event));
                None
            }
            Awaiting::Context(_) => None,
            Awaiting::Event(_) => {
                let Awaiting::Event(context) = slot.remove() else {
                    unreachable!()
                };
                Some((context, event))
            }
        }
    }
}

impl TaskExecutionManager {
    /// Close streams and detach this execution from its instance. / 关闭流并解除本次执行与实例的绑定。
    async fn release_runtime_bindings(
        &self,
        execution_id: &str,
        inflight_execution: &InflightAsyncExecution,
    ) {
        crate::spearlet::execution::host_api::user_stream::map_ws_close_to_channels(execution_id);

        let instance = &inflight_execution.instance;
        if instance.config.runtime_type == crate::spearlet::execution::RuntimeType::Wasm {
            if let Some(wasm_handle) = instance
                    .get_runtime_handle::<crate::spearlet::execution::runtime::wasm::WasmInstanceHandle>(
                    )
                {
                    let mut state = wasm_handle.state.lock().await;
                    if instance.current_execution_id().as_deref() == Some(execution_id) {
                        state.is_running = false;
                        state.current_function = None;
                    }
                }
        }
        instance.clear_execution_if_current(execution_id);
        self.executions.unbind(instance.id(), execution_id);
    }

    /// Flush buffered runtime logs before sealing the archive. / 封口归档前先刷出运行时缓冲日志。
    async fn seal_async_logs(
        &self,
        inflight_execution: &InflightAsyncExecution,
        ev: &ExecutionCompletionEvent,
        final_state: FinalExecutionState,
    ) {
        let completed_at_ms = ev.completed_at_ms;
        let mut log_next_seq = inflight_execution.log_next_seq;
        let mut runtime_log_cursor = inflight_execution.runtime_log_cursor;
        // A removed instance is no longer schedulable but may still have buffered logs.
        // 已摘除的实例不能再被调度，但仍可能有需要刷出的日志。
        self.flush_runtime_logs(
            &inflight_execution.instance,
            &ev.execution_id,
            &mut log_next_seq,
            &mut runtime_log_cursor,
        )
        .await;

        self.seal_execution_logs(
            &ev.execution_id,
            completed_at_ms,
            final_state,
            ev.duration_ms,
            &mut log_next_seq,
        )
        .await;
    }

    /// Report the final instance and execution state to SMS. / 向 SMS 上报实例与执行的最终状态。
    fn report_async_outcome(
        &self,
        inflight_execution: &InflightAsyncExecution,
        ev: &ExecutionCompletionEvent,
        final_state: FinalExecutionState,
    ) -> HashMap<String, String> {
        let metadata = enrich_final_metadata(
            stringify_runtime_metadata(ev.runtime_metadata.clone()),
            ev.duration_ms,
            ev.error_message.as_deref(),
        );
        let (instance_status, instance_bootstrapped) = self
            .instances
            .get(inflight_execution.instance.id())
            .map(|instance| {
                if ExecutionPublicStatus::from_public_str(final_state.public_status).is_successful()
                    && inflight_execution.function_name
                        == crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME
                {
                    instance.set_bootstrapped(true);
                }
                (
                    observed_instance_status_to_sms(&instance.status(), false) as i32,
                    instance.is_bootstrapped(),
                )
            })
            .unwrap_or((crate::proto::sms::InstanceStatus::Unknown as i32, false));
        self.report_final_execution_state(
            &inflight_execution.invocation_id,
            &inflight_execution.task_id,
            &inflight_execution.function_name,
            inflight_execution.instance.id(),
            &ev.execution_id,
            final_state,
            inflight_execution.started_at_ms,
            ev.completed_at_ms,
            "",
            instance_status,
            instance_bootstrapped,
            metadata.clone(),
        );
        metadata
    }

    /// Persist the final async execution response in the in-memory execution index. / 将最终异步执行响应写入内存执行索引。
    fn record_final_response(
        &self,
        inflight_execution: InflightAsyncExecution,
        ev: ExecutionCompletionEvent,
        final_state: FinalExecutionState,
        metadata: HashMap<String, String>,
    ) {
        let response = crate::spearlet::execution::ExecutionResponse {
            execution_id: ev.execution_id,
            invocation_id: inflight_execution.invocation_id,
            task_id: inflight_execution.task_id,
            function_name: inflight_execution.function_name,
            instance_id: inflight_execution.instance.id().to_owned(),
            output_data: ev.output,
            status: final_state.public_status.to_string(),
            error_message: ev.error_message,
            execution_time_ms: ev.duration_ms,
            metadata,
            timestamp: SystemTime::now(),
        };
        self.record_terminal_result(&response);
        self.executions.runtime_result(response);
    }

    /// Both completion orders converge here with the permit still held.
    /// 两种完成顺序在此汇合，此时仍持有并发许可。
    pub(super) async fn finish_async_execution(
        &self,
        inflight_execution: InflightAsyncExecution,
        mut ev: ExecutionCompletionEvent,
    ) {
        info!(
            execution_id = %ev.execution_id,
            status = ?ev.execution_status,
            duration_ms = ev.duration_ms,
            error_message = %ev.error_message.clone().unwrap_or_default(),
            "async execution completed; closing user stream channels"
        );

        let final_state =
            self.executions
                .settle(&ev.execution_id, ev.execution_status, &mut ev.error_message);
        self.release_runtime_bindings(&ev.execution_id, &inflight_execution)
            .await;
        let successful =
            ExecutionPublicStatus::from_public_str(final_state.public_status).is_successful();
        inflight_execution
            .instance
            .record_request_completion(successful, ev.duration_ms as f64);
        self.seal_async_logs(&inflight_execution, &ev, final_state)
            .await;
        let metadata = self.report_async_outcome(&inflight_execution, &ev, final_state);
        crate::spearlet::execution::host_api::clear_wasm_logs_by_execution(&ev.execution_id);
        self.record_final_response(inflight_execution, ev, final_state, metadata);
    }

    pub(super) async fn run_async_completion_loop(
        &self,
        mut receiver: tokio::sync::mpsc::UnboundedReceiver<ExecutionCompletionEvent>,
        stop: tokio_util::sync::CancellationToken,
    ) {
        while let Some(ev) = super::workers::next_event(&mut receiver, &stop).await {
            if let Some((context, event)) = self.pending_completions.record_completion(ev) {
                self.finish_async_execution(context, event).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_event_does_not_recreate_a_discarded_slot() {
        let pending = PendingCompletions::default();
        let event = || ExecutionCompletionEvent {
            execution_id: "discarded".into(),
            execution_status: crate::spearlet::execution::runtime::ExecutionStatus::Cancelled,
            completed_at_ms: 2,
            duration_ms: 1,
            output: Vec::new(),
            error_message: None,
            runtime_metadata: Default::default(),
        };
        pending.begin("discarded");
        assert!(pending.record_completion(event()).is_none());
        pending.discard("discarded");
        // None alone could also mean the event was stored. / 单凭 None 无法排除事件被重新暂存。
        assert!(pending.record_completion(event()).is_none());
        assert!(pending.0.is_empty());
    }
}
