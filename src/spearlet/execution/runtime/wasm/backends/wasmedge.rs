//! WasmEdge backend implementation.
//! WasmEdge 后端实现。

use super::super::{WasmInstanceHandle, WasmRuntime, WasmWorkerRequest};
use super::wasmedge_hostcalls_impl::{build_spear_import, build_spear_import_from_host};
use crate::spearlet::execution::host_api::{
    create_host_execution_scope_handle, DefaultHostApi, HostExecutionScopeHandle,
};
use crate::spearlet::execution::instance::TaskInstance;
use crate::spearlet::execution::runtime::wasm::host_abi_surface;
use crate::spearlet::execution::runtime::{
    ExecutionCompletionEvent, ExecutionStatus, InstanceLifecycleEvent, InstanceLifecycleState,
};
use crate::spearlet::execution::{ExecutionError, ExecutionResult};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use wasmedge_sdk::config::{CommonConfigOptions, Config, ConfigBuilder};
use wasmedge_sdk::{params, vm::SyncInst, Module, Store, Vm};

mod wasi;
use wasi::build_wasi_module;

#[cfg(test)]
mod cleanup_tests;
#[cfg(test)]
mod wasi_tests;

/// Catch VM unwind before draining the host owner, never from a destructor.
/// 先捕获 VM unwind，再等待 host 所有者清理，不在析构函数中等待。
fn catch_and_drain_host<R>(
    host: &DefaultHostApi,
    run: impl FnOnce() -> R,
) -> std::thread::Result<R> {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    tokio::runtime::Handle::current().block_on(host.shutdown());
    result
}

/// Convert a panic payload into a readable string.
/// 将 panic 载荷转换为可读字符串。
fn panic_payload_to_string(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "wasm worker panicked".to_string()
}

/// Run a host ABI preflight before the instance is exposed to the manager.
/// 在实例暴露给 manager 之前执行一次 host ABI 预检。
pub(crate) fn precheck_host_abi(
    module_bytes: &[u8],
    enable_wasi: bool,
    wasi_allowed_dirs: &[String],
    wasi_env_vars: &HashMap<String, String>,
) -> ExecutionResult<()> {
    let config = ConfigBuilder::new(CommonConfigOptions::default().threads(true))
        .build()
        .map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmedge config error: {}", error),
        })?;
    let module =
        Module::from_bytes(None, module_bytes).map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmedge module error: {}", error),
        })?;
    let required_spear_imports: Vec<String> = module
        .imports()
        .into_iter()
        .filter(|import| import.module_name().as_ref() == "spear")
        .map(|import| import.name().into_owned())
        .collect();
    let required_wasi_imports: Vec<String> = module
        .imports()
        .into_iter()
        .filter(|import| import.module_name().as_ref().starts_with("wasi"))
        .map(|import| {
            format!(
                "{}::{}",
                import.module_name().as_ref(),
                import.name().as_ref()
            )
        })
        .collect();
    let unsupported_non_spear_imports: Vec<String> = module
        .imports()
        .into_iter()
        .filter(|import| {
            import.module_name().as_ref() != "spear"
                && (!enable_wasi || !import.module_name().as_ref().starts_with("wasi"))
        })
        .map(|import| {
            format!(
                "{}::{}",
                import.module_name().as_ref(),
                import.name().as_ref()
            )
        })
        .collect();

    host_abi_surface::validate_spear_imports("wasmedge", &required_spear_imports)?;
    host_abi_surface::validate_wasi_imports("wasmedge", &required_wasi_imports, enable_wasi, true)?;
    host_abi_surface::validate_non_spear_imports("wasmedge", &unsupported_non_spear_imports)?;

    let mut instances: HashMap<String, &mut dyn SyncInst> = HashMap::new();
    let mut maybe_wasi_module = if enable_wasi {
        Some(build_wasi_module(wasi_allowed_dirs, wasi_env_vars)?)
    } else {
        None
    };
    if let Some(wasi_module) = maybe_wasi_module.as_mut() {
        instances.insert(wasi_module.name().to_string(), wasi_module.as_mut());
    }
    let mut spear_import = build_spear_import()?;
    instances.insert("spear".to_string(), &mut spear_import);

    let store =
        Store::new(Some(&config), instances).map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmedge store error: {}", error),
        })?;
    let mut vm = Vm::new(store);

    vm.register_module(Some("abi_preflight"), module)
        .map_err(|error| ExecutionError::InvalidConfiguration {
            message: format!(
                "WASM host ABI precheck failed: {}. The artifact likely expects unsupported host imports. {}{}",
                error,
                if required_spear_imports.is_empty() {
                    "No `spear` imports were declared in the module.".to_string()
                } else {
                    format!(
                        "Required `spear` imports: {}.",
                        required_spear_imports.join(", ")
                    )
                },
                if required_wasi_imports.is_empty() {
                    String::new()
                } else {
                    format!(" Required WASI imports: {}.", required_wasi_imports.join(", "))
                }
            ),
        })?;
    Ok(())
}

/// Worker startup context cloned before the blocking thread begins.
/// 在阻塞线程启动前克隆好的 worker 启动上下文。
struct WasmEdgeWorkerContext {
    host_api: DefaultHostApi,
    state: Arc<tokio::sync::Mutex<super::super::WasmInstanceState>>,
    wasi_enabled: bool,
    wasi_allowed_dirs: Vec<String>,
    wasi_env_vars: HashMap<String, String>,
    module_name: String,
    module_bytes: Vec<u8>,
    instance_id: String,
    execution_scope: HostExecutionScopeHandle,
    lifecycle_sender: Option<tokio::sync::mpsc::UnboundedSender<InstanceLifecycleEvent>>,
    // Do not retain the instance that owns this worker's request sender.
    // 不持有拥有此 worker 请求发送端的实例，避免循环引用。
    instance: std::sync::Weak<TaskInstance>,
}

impl WasmEdgeWorkerContext {
    fn emit_lifecycle(&self, state: InstanceLifecycleState, reason: Option<String>, source: &str) {
        if let Some(instance) = self.instance.upgrade() {
            WasmRuntime::emit_instance_lifecycle_event(
                self.lifecycle_sender.as_ref(),
                &instance,
                state,
                reason,
                Some(source),
                HashMap::new(),
            );
        }
    }
}

/// Scope guard that exposes one execution id to long-lived WasmEdge hostcalls.
/// 将单次 execution id 暴露给长生命周期 WasmEdge hostcall 的作用域守卫。
struct WasmEdgeExecutionScopeGuard {
    execution_scope: Option<HostExecutionScopeHandle>,
    execution_id: String,
}

impl WasmEdgeExecutionScopeGuard {
    /// Enter one invoke-scoped execution context.
    /// 进入一次 invoke 作用域的 execution 上下文。
    fn enter(execution_scope: &HostExecutionScopeHandle, execution_id: &str) -> Self {
        {
            let mut scope = execution_scope.write();
            scope.begin(Some(execution_id.to_string()));
        }
        Self {
            execution_scope: Some(execution_scope.clone()),
            execution_id: execution_id.into(),
        }
    }

    fn finish(mut self) {
        let scope = self.execution_scope.take().unwrap();
        let tasks = scope.write().finish();
        // Only the blocking VM worker waits here, outside any scope/FD lock.
        // 仅阻塞 VM worker 在此等待，且不持有 scope/FD 锁。
        tokio::runtime::Handle::current().block_on(tasks.shutdown());
    }
}

impl Drop for WasmEdgeExecutionScopeGuard {
    fn drop(&mut self) {
        // Unwinding only signals cancellation; never block in Drop.
        // unwind 只发送取消信号，不在 Drop 内阻塞。
        if let Some(scope) = self.execution_scope.take() {
            scope.write().finish();
        }
        crate::spearlet::execution::host_api::termination::clear_execution_termination_request(
            &self.execution_id,
        );
    }
}

/// Fail worker startup, emit lifecycle, and notify the startup waiter once.
/// 失败时发出生命周期事件，并且只向启动等待方回传一次错误。
fn fail_worker_startup(
    worker_context: &WasmEdgeWorkerContext,
    startup_tx: &mut Option<std::sync::mpsc::Sender<ExecutionResult<()>>>,
    error: ExecutionError,
) {
    let reason = error.to_string();
    worker_context.emit_lifecycle(InstanceLifecycleState::FatalExit, Some(reason), "start");
    if let Some(tx) = startup_tx.take() {
        let _ = tx.send(Err(error));
    }
}

/// Build the WasmEdge VM and run one closure while its borrowed imports are alive.
/// 构建 WasmEdge VM，并在 import 借用仍然有效时执行一个闭包。
fn with_worker_vm<R>(
    config: &Config,
    worker_context: &WasmEdgeWorkerContext,
    run: impl FnOnce(&mut Vm<'_, dyn SyncInst>) -> R,
) -> ExecutionResult<R> {
    let mut instances: HashMap<String, &mut dyn SyncInst> = HashMap::new();
    let mut maybe_wasi_module = if worker_context.wasi_enabled {
        Some(build_wasi_module(
            &worker_context.wasi_allowed_dirs,
            &worker_context.wasi_env_vars,
        )?)
    } else {
        None
    };
    if let Some(wasi_module) = maybe_wasi_module.as_mut() {
        instances.insert(wasi_module.name().to_string(), wasi_module.as_mut());
    }

    let mut spear_import = build_spear_import_from_host(worker_context.host_api.clone())?;
    instances.insert("spear".to_string(), &mut spear_import);

    let store =
        Store::new(Some(config), instances).map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmedge store error: {}", error),
        })?;
    let mut vm = Vm::new(store);
    let module = Module::from_bytes(None, &worker_context.module_bytes).map_err(|error| {
        ExecutionError::RuntimeError {
            message: format!("wasmedge module error: {}", error),
        }
    })?;
    vm.register_module(Some(&worker_context.module_name), module)
        .map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmedge register module error: {}", error),
        })?;
    Ok(run(&mut vm))
}

/// Map one WasmEdge execution failure into the runtime error taxonomy.
/// 将一次 WasmEdge 执行失败映射到运行时错误类型。
fn map_worker_invoke_error(
    instance_id: &str,
    execution_id: &str,
    error: Box<wasmedge_sdk::error::WasmEdgeError>,
) -> ExecutionError {
    if let Some(state) =
        crate::spearlet::execution::host_api::termination::instance_termination_registry()
            .read_termination_request(instance_id)
    {
        ExecutionError::InstanceDestroyed {
            message: state
                .message
                .unwrap_or_else(|| "instance destroyed".to_string()),
        }
    } else if let Some(state) =
        crate::spearlet::execution::host_api::termination::execution_termination_registry()
            .read_termination_request(execution_id)
    {
        ExecutionError::ExecutionTerminated {
            message: state
                .message
                .unwrap_or_else(|| "execution terminated".to_string()),
        }
    } else {
        ExecutionError::RuntimeError {
            message: format!("wasmedge exec error: {}", error),
        }
    }
}

/// Execute one invoke request inside the long-lived WasmEdge worker.
/// 在长生命周期 WasmEdge worker 内执行一次调用请求。
fn handle_worker_invoke(
    vm: &mut Vm<'_, dyn SyncInst>,
    worker_context: &WasmEdgeWorkerContext,
    execution_id: String,
    function_name: String,
    timeout_ms: Option<u64>,
    context_data: HashMap<String, serde_json::Value>,
    completion_tx: Option<tokio::sync::mpsc::UnboundedSender<ExecutionCompletionEvent>>,
    reply_tx: std::sync::mpsc::Sender<ExecutionResult<Vec<u8>>>,
) {
    let start = std::time::Instant::now();
    {
        let mut state = worker_context.state.blocking_lock();
        state.last_execution_time = Some(std::time::SystemTime::now());
        state.is_running = true;
        state.current_function = Some(function_name.clone());
    }
    let ctx_key_preview = context_data.keys().take(10).cloned().collect::<Vec<_>>();
    tracing::debug!(
        instance_id = %worker_context.instance_id,
        module_name = %worker_context.module_name,
        function_name = %function_name,
        timeout_ms = timeout_ms.unwrap_or(0),
        ctx_keys_len = context_data.len(),
        ctx_keys = ?ctx_key_preview,
        "wasm.worker.invoke.start"
    );
    let _execution_scope_guard =
        WasmEdgeExecutionScopeGuard::enter(&worker_context.execution_scope, &execution_id);
    let result = {
        let invoke_result = if let Some(timeout_ms) = timeout_ms {
            #[cfg(all(target_os = "linux", not(target_env = "musl")))]
            {
                vm.run_func_with_timeout(
                    Some(&worker_context.module_name),
                    &function_name,
                    params!(),
                    std::time::Duration::from_millis(timeout_ms),
                )
            }
            #[cfg(not(all(target_os = "linux", not(target_env = "musl"))))]
            {
                let _ = timeout_ms;
                vm.run_func(Some(&worker_context.module_name), &function_name, params!())
            }
        } else {
            vm.run_func(Some(&worker_context.module_name), &function_name, params!())
        };

        match invoke_result {
            Ok(values) => Ok(format!("{:?}", values).into_bytes()),
            Err(error) => Err(map_worker_invoke_error(
                &worker_context.instance_id,
                &execution_id,
                error,
            )),
        }
    };
    let elapsed_ms = start.elapsed().as_millis() as u64;
    tracing::debug!(
        execution_id = %execution_id,
        instance_id = %worker_context.instance_id,
        module_name = %worker_context.module_name,
        function_name = %function_name,
        elapsed_ms = elapsed_ms,
        ok = result.is_ok(),
        "wasm.worker.invoke.done"
    );
    _execution_scope_guard.finish();
    {
        let mut state = worker_context.state.blocking_lock();
        state.is_running = false;
        state.current_function = None;
    }
    if let Some(tx) = completion_tx {
        let (status, output, error_message) = match &result {
            Ok(output) => (ExecutionStatus::Completed, output.clone(), None),
            Err(error) => (ExecutionStatus::Failed, Vec::new(), Some(error.to_string())),
        };
        let _ = tx.send(ExecutionCompletionEvent {
            execution_id: execution_id.clone(),
            execution_status: status,
            completed_at_ms: chrono::Utc::now().timestamp_millis(),
            duration_ms: elapsed_ms,
            output,
            error_message,
            runtime_metadata: HashMap::new(),
        });
    }
    let _ = reply_tx.send(result);
}

/// Run the long-lived request loop after the WasmEdge worker becomes ready.
/// 在 WasmEdge worker 就绪后运行长生命周期请求循环。
fn run_worker_loop(
    req_rx: std::sync::mpsc::Receiver<WasmWorkerRequest>,
    worker_context: &WasmEdgeWorkerContext,
    vm: &mut Vm<'_, dyn SyncInst>,
) -> Option<std::sync::mpsc::Sender<ExecutionResult<Vec<u8>>>> {
    while let Ok(request) = req_rx.recv() {
        match request {
            WasmWorkerRequest::Stop { reply_tx } => {
                // Acknowledge only after the VM and all host work have been released.
                // 仅在 VM 和所有宿主工作已释放后确认停止。
                return Some(reply_tx);
            }
            WasmWorkerRequest::Invoke {
                execution_id,
                function_name,
                timeout_ms,
                context_data,
                completion_tx,
                reply_tx,
            } => {
                handle_worker_invoke(
                    vm,
                    worker_context,
                    execution_id,
                    function_name,
                    timeout_ms,
                    context_data,
                    completion_tx,
                    reply_tx,
                );
            }
        }
    }
    None
}

/// Execute the full WasmEdge worker lifecycle inside the blocking thread.
/// 在阻塞线程内执行完整的 WasmEdge worker 生命周期。
fn run_worker_main(
    config: Config,
    req_rx: std::sync::mpsc::Receiver<WasmWorkerRequest>,
    worker_context: WasmEdgeWorkerContext,
    mut startup_tx: Option<std::sync::mpsc::Sender<ExecutionResult<()>>>,
) {
    let worker_result = catch_and_drain_host(&worker_context.host_api, || {
        worker_context.emit_lifecycle(InstanceLifecycleState::Starting, None, "start");

        with_worker_vm(&config, &worker_context, |vm| {
            worker_context.emit_lifecycle(InstanceLifecycleState::Ready, None, "start");
            if let Some(tx) = startup_tx.take() {
                let _ = tx.send(Ok(()));
            }
            run_worker_loop(req_rx, &worker_context, vm)
        })
    });

    {
        let mut state = worker_context.state.blocking_lock();
        state.is_running = false;
        state.current_function = None;
    }
    match worker_result {
        Ok(Ok(stop_reply)) => {
            let terminal_state = if stop_reply.is_some() {
                InstanceLifecycleState::Stopped
            } else {
                InstanceLifecycleState::FatalExit
            };
            let terminal_reason = if stop_reply.is_some() {
                None
            } else {
                Some("wasm worker channel closed".to_string())
            };
            worker_context.emit_lifecycle(terminal_state, terminal_reason, "worker_loop");
            if let Some(reply) = stop_reply {
                let _ = reply.send(Ok(Vec::new()));
            }
        }
        Ok(Err(error)) => fail_worker_startup(&worker_context, &mut startup_tx, error),
        Err(panic_payload) => {
            let reason = panic_payload_to_string(panic_payload);
            worker_context.emit_lifecycle(
                InstanceLifecycleState::FatalExit,
                Some(reason.clone()),
                "worker_panic",
            );
            if let Some(tx) = startup_tx.take() {
                let _ = tx.send(Err(ExecutionError::RuntimeError { message: reason }));
            }
        }
    }
}

/// Start the dedicated WasmEdge worker for one instance.
/// 为单个实例启动专用 WasmEdge worker。
pub(crate) async fn maybe_start_worker(
    runtime: &WasmRuntime,
    instance: &Arc<TaskInstance>,
    wasm_handle: &Arc<WasmInstanceHandle>,
) -> ExecutionResult<()> {
    let req_rx = wasm_handle.req_rx.lock().await.take();
    let Some(req_rx) = req_rx else {
        return Ok(());
    };

    let c = ConfigBuilder::new(CommonConfigOptions::default().threads(true))
        .build()
        .map_err(|e| ExecutionError::RuntimeError {
            message: format!("wasmedge config error: {}", e),
        })?;

    let bytes = if wasm_handle
        .module_handle
        .module_bytes
        .starts_with(&[0x00, 0x61, 0x73, 0x6d])
    {
        wasm_handle.module_handle.module_bytes.clone()
    } else {
        return Err(ExecutionError::InvalidConfiguration {
            message: "Invalid WASM module format".to_string(),
        });
    };

    let runtime_config = runtime.runtime_config.clone();
    let wasi_enabled = runtime.config.execution_config.enable_wasi;
    let wasi_allowed_dirs = runtime.config.execution_config.wasi_allowed_dirs.clone();
    let wasi_env_vars = runtime.config.execution_config.wasi_env_vars.clone();
    let handle_module_name = wasm_handle.module_handle.module_name.clone();
    let task_id = instance.task_id.clone();
    let instance_id = instance.id().to_string();
    let task_policy = std::sync::Arc::new(crate::spearlet::mcp::task_subset::parse_task_config(
        &instance.config.task_config,
    ));
    let archive_writer = runtime.archive_writer.read().clone();
    let lifecycle_sender = runtime.lifecycle_sender();
    let instance_for_events = Arc::downgrade(instance);
    let startup_wait_ms = runtime
        .runtime_config
        .resource_pool
        .instance_creation_timeout_ms;
    let (startup_tx, startup_rx) = std::sync::mpsc::channel::<ExecutionResult<()>>();
    let execution_scope = create_host_execution_scope_handle();
    let mut host_api = DefaultHostApi::new(runtime_config)
        .with_task_policy(task_id, task_policy)
        .with_instance_id(instance_id.clone())
        .with_execution_scope(execution_scope.clone());
    if let Some(writer) = archive_writer {
        host_api = host_api.with_archive_writer(writer);
    }
    let worker_context = WasmEdgeWorkerContext {
        host_api,
        state: wasm_handle.state.clone(),
        wasi_enabled,
        wasi_allowed_dirs,
        wasi_env_vars,
        module_name: handle_module_name,
        module_bytes: bytes,
        instance_id,
        execution_scope,
        lifecycle_sender,
        instance: instance_for_events,
    };
    let worker = move || run_worker_main(c, req_rx, worker_context, Some(startup_tx));

    let handle =
        tokio::runtime::Handle::try_current().map_err(|_| ExecutionError::RuntimeError {
            message: "tokio runtime is required to start wasm worker".to_string(),
        })?;
    *wasm_handle.worker_task.lock().await = Some(handle.spawn_blocking(worker));
    let startup = tokio::time::timeout(
        Duration::from_millis(startup_wait_ms),
        tokio::task::spawn_blocking(move || startup_rx.recv()),
    )
    .await
    .map_err(|_| ExecutionError::ExecutionTimeout {
        timeout_ms: startup_wait_ms,
    })?
    .map_err(|e| ExecutionError::RuntimeError {
        message: format!("wasm worker startup join error: {}", e),
    })?
    .map_err(|e| ExecutionError::RuntimeError {
        message: format!("wasm worker startup channel error: {}", e),
    })?;
    startup
}

/// Execute one request through the WasmEdge worker.
/// 通过 WasmEdge worker 执行一次请求。
pub(crate) async fn execute_function(
    instance_handle: &WasmInstanceHandle,
    execution_id: &str,
    function_name: &str,
    timeout_ms: Option<u64>,
    context_data: &std::collections::HashMap<String, serde_json::Value>,
) -> ExecutionResult<Vec<u8>> {
    let _exec_guard = match instance_handle.exec_lock.try_lock() {
        Ok(g) => g,
        Err(_) => {
            return Err(ExecutionError::InvalidRequest {
                message: "another execution already in progress".to_string(),
            });
        }
    };
    let (tx, rx) = std::sync::mpsc::channel::<ExecutionResult<Vec<u8>>>();
    let req = WasmWorkerRequest::Invoke {
        execution_id: execution_id.to_string(),
        function_name: function_name.to_string(),
        timeout_ms,
        context_data: context_data.clone(),
        completion_tx: None,
        reply_tx: tx,
    };
    let send_res = instance_handle.req_tx.send(req);
    if send_res.is_err() {
        return Err(ExecutionError::RuntimeError {
            message: "wasm instance thread unavailable".to_string(),
        });
    }
    let join = tokio::task::spawn_blocking(move || rx.recv());
    let recv_res = match timeout_ms {
        None => join.await,
        Some(timeout_ms) => {
            match tokio::time::timeout(Duration::from_millis(timeout_ms), join).await {
                Ok(v) => v,
                Err(_) => return Err(ExecutionError::ExecutionTimeout { timeout_ms }),
            }
        }
    };
    let recv_res = recv_res.map_err(|e| ExecutionError::RuntimeError {
        message: e.to_string(),
    })?;
    match recv_res {
        Ok(Ok(b)) => Ok(b),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(ExecutionError::RuntimeError {
            message: e.to_string(),
        }),
    }
}
