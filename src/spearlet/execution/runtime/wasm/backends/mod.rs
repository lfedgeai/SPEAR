//! Backend-specific WASM runtime implementations.
//! 后端专属的 WASM 运行时实现。

#[cfg(feature = "wasmedge")]
use super::WasmWorkerRequest;
use super::{WasmInstanceHandle, WasmRuntime};
use crate::spearlet::execution::instance::TaskInstance;
use crate::spearlet::execution::runtime::ExecutionContext;
#[cfg(feature = "wasmedge")]
use crate::spearlet::execution::runtime::InstanceLifecycleState;
use crate::spearlet::execution::ExecutionResult;
#[cfg(feature = "wasmedge")]
use crate::spearlet::execution::{ExecutionError, InstanceStatus};
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(test)]
mod tests_hostcall_contracts;
#[cfg(test)]
mod tests_hostcall_registry;
#[cfg(test)]
mod tests_sample_artifacts;
#[cfg(all(test, feature = "wasmedge"))]
mod tests_wasmedge;
#[cfg(all(test, feature = "wasmi"))]
mod tests_wasmi;
#[cfg(feature = "wasmedge")]
pub(super) mod wasmedge;
#[cfg(feature = "wasmedge")]
pub(super) mod wasmedge_hostcalls_impl;
#[cfg(feature = "wasmi")]
pub(super) mod wasmi;

/// Return the compile-time selected backend name.
/// 返回当前编译期选中的 backend 名称。
pub(super) fn selected_backend_name() -> &'static str {
    #[cfg(feature = "wasmedge")]
    {
        "wasmedge"
    }
    #[cfg(feature = "wasmi")]
    {
        "wasmi"
    }
}

#[cfg(feature = "wasmi")]
/// Return whether the compile-time selected backend currently supports WASI wiring.
/// 返回当前编译期选中 backend 是否已支持 WASI 接线。
pub(super) fn selected_backend_supports_wasi() -> bool {
    true
}

/// Preflight the artifact against the compile-time selected backend host ABI surface.
/// 根据编译期选中的 backend host ABI 能力对制品做预检。
pub(super) fn precheck_host_abi(runtime: &WasmRuntime, module_bytes: &[u8]) -> ExecutionResult<()> {
    #[cfg(feature = "wasmedge")]
    {
        wasmedge::precheck_host_abi(
            module_bytes,
            runtime.config.execution_config.enable_wasi,
            &runtime.config.execution_config.wasi_allowed_dirs,
            &runtime.config.execution_config.wasi_env_vars,
        )
    }
    #[cfg(feature = "wasmi")]
    {
        wasmi::precheck_host_abi(
            module_bytes,
            runtime.config.execution_config.enable_wasi,
            selected_backend_supports_wasi(),
        )
    }
}

/// Execute one export through the compile-time selected backend.
/// 通过编译期选中的 backend 执行一个导出函数。
pub(super) async fn execute_function(
    runtime: &WasmRuntime,
    instance: &Arc<TaskInstance>,
    instance_handle: &WasmInstanceHandle,
    execution_id: &str,
    function_name: &str,
    timeout_ms: Option<u64>,
    context_data: &HashMap<String, serde_json::Value>,
) -> ExecutionResult<Vec<u8>> {
    #[cfg(feature = "wasmedge")]
    {
        let _ = runtime;
        let _ = instance;
        wasmedge::execute_function(
            instance_handle,
            execution_id,
            function_name,
            timeout_ms,
            context_data,
        )
        .await
    }
    #[cfg(feature = "wasmi")]
    {
        let _ = context_data;
        wasmi::execute_function(
            runtime,
            instance,
            instance_handle,
            execution_id,
            function_name,
            timeout_ms,
        )
        .await
    }
}

/// Ensure the selected backend has started whatever per-instance machinery it requires.
/// 确保当前选中的 backend 已启动该实例所需的专属运行机制。
pub(super) async fn ensure_instance_started(
    runtime: &WasmRuntime,
    instance: &Arc<TaskInstance>,
    wasm_handle: &Arc<WasmInstanceHandle>,
) -> ExecutionResult<()> {
    #[cfg(feature = "wasmedge")]
    {
        wasmedge::maybe_start_worker(runtime, instance, wasm_handle).await
    }
    #[cfg(feature = "wasmi")]
    {
        let _ = runtime;
        let _ = instance;
        let _ = wasm_handle;
        Ok(())
    }
}

/// Stop backend-specific per-instance machinery before the shared stopped epilogue.
/// 在统一 stopped 收尾前先停止 backend 专属的实例机制。
pub(super) async fn stop_instance(
    runtime: &WasmRuntime,
    instance: &Arc<TaskInstance>,
    wasm_handle: &Arc<WasmInstanceHandle>,
) -> ExecutionResult<()> {
    #[cfg(feature = "wasmedge")]
    {
        let mut rx_guard = wasm_handle.req_rx.lock().await;
        if rx_guard.is_some() {
            let _ = rx_guard.take();
            drop(rx_guard);
            {
                let mut state = wasm_handle.state.lock().await;
                state.is_running = false;
                state.current_function = None;
            }
            instance.set_status(InstanceStatus::Stopped);
            WasmRuntime::emit_instance_lifecycle_event(
                runtime.lifecycle_sender().as_ref(),
                instance,
                InstanceLifecycleState::Stopped,
                None,
                Some("stop"),
                HashMap::new(),
            );
            return Ok(());
        }
        drop(rx_guard);

        let _g = wasm_handle.exec_lock.lock().await;
        let (tx, rx) = std::sync::mpsc::channel::<ExecutionResult<Vec<u8>>>();
        let req = WasmWorkerRequest::Stop { reply_tx: tx };
        if let Err(error) = wasm_handle.req_tx.send(req) {
            tracing::warn!(
                instance_id = %instance.id(),
                error = %error,
                "wasm worker already unavailable during stop; treating as stopped"
            );
        } else {
            let _ = tokio::task::spawn_blocking(move || rx.recv()).await;
        }
        // A closed reply channel can precede panic cleanup; join the actual owner as well.
        // 回复通道可能在 panic 清理前关闭，因此还必须等待真正的资源所有者退出。
        let mut worker = wasm_handle.worker_task.lock().await;
        if let Some(task) = worker.as_mut() {
            task.await.map_err(|error| ExecutionError::RuntimeError {
                message: format!("wasm worker shutdown failed: {error}"),
            })?;
        }
        worker.take();
        drop(worker);
        {
            let mut state = wasm_handle.state.lock().await;
            state.is_running = false;
            state.current_function = None;
        }
        Ok(())
    }
    #[cfg(feature = "wasmi")]
    {
        let _ = runtime;
        let _ = instance;
        // The worker releases this lock only after its invocation host has drained.
        // worker 仅在调用 host 完成清理后释放此锁。
        let _worker_finished = wasm_handle.exec_lock.lock().await;
        Ok(())
    }
}

/// Dispatch one no-wait execution using the selected backend's async model.
/// 使用当前选中 backend 的异步模型分发一条 no-wait 执行请求。
pub(super) fn dispatch_async_execution(
    runtime: &WasmRuntime,
    instance: &Arc<TaskInstance>,
    wasm_handle: &Arc<WasmInstanceHandle>,
    context: &ExecutionContext,
    function_name: &str,
) -> ExecutionResult<()> {
    #[cfg(feature = "wasmedge")]
    {
        let _ = runtime;
        let _ = instance;
        let (tx, _rx) = std::sync::mpsc::channel::<ExecutionResult<Vec<u8>>>();
        let req = WasmWorkerRequest::Invoke {
            execution_id: context.execution_id.clone(),
            function_name: function_name.to_string(),
            timeout_ms: if context.timeout_ms > 0 {
                Some(context.timeout_ms)
            } else {
                None
            },
            context_data: context.context_data.clone(),
            completion_tx: context.completion_tx.clone(),
            reply_tx: tx,
        };
        wasm_handle
            .req_tx
            .send(req)
            .map_err(|error| ExecutionError::RuntimeError {
                message: error.to_string(),
            })?;
        Ok(())
    }
    #[cfg(feature = "wasmi")]
    {
        let runtime = runtime.clone();
        let instance = instance.clone();
        let wasm_handle = wasm_handle.clone();
        let context = context.clone();
        let function_name = function_name.to_string();
        tokio::spawn(async move {
            let started_at = std::time::Instant::now();
            let timeout_ms = if context.timeout_ms > 0 {
                Some(context.timeout_ms)
            } else {
                None
            };
            let result = runtime
                .execute_wasm_function(
                    &instance,
                    &wasm_handle,
                    &context.execution_id,
                    &function_name,
                    timeout_ms,
                    &context.context_data,
                    &context.payload,
                )
                .await;
            let duration_ms = started_at.elapsed().as_millis() as u64;
            if let Some(tx) = context.completion_tx {
                let (execution_status, output, error_message) = match result {
                    Ok(output) => (
                        crate::spearlet::execution::runtime::ExecutionStatus::Completed,
                        output,
                        None,
                    ),
                    Err(error) => (
                        crate::spearlet::execution::runtime::ExecutionStatus::Failed,
                        Vec::new(),
                        Some(error.to_string()),
                    ),
                };
                let _ = tx.send(
                    crate::spearlet::execution::runtime::ExecutionCompletionEvent {
                        execution_id: context.execution_id,
                        execution_status,
                        completed_at_ms: chrono::Utc::now().timestamp_millis(),
                        duration_ms,
                        output,
                        error_message,
                        runtime_metadata: HashMap::new(),
                    },
                );
            }
        });
        Ok(())
    }
}
