//! Wasmi backend implementation.
//! Wasmi 后端实现。

mod lifecycle;

use super::super::{WasmExecutionConfig, WasmInstanceHandle, WasmRuntime, WasmWasiStdioMode};
use crate::spearlet::execution::instance::TaskInstance;
use crate::spearlet::execution::runtime::wasm::shared_file_abi;
use crate::spearlet::execution::runtime::wasm::{host_abi_surface, shared_host_abi};
use crate::spearlet::execution::{ExecutionError, ExecutionResult};
use std::io::Cursor;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::RwLock as StdRwLock;
use std::time::{Duration, Instant};
use wasi_common::pipe::WritePipe;
use wasmi::{
    Caller, CompilationMode as WasmiCompilationMode, Config as WasmiConfig, Engine as WasmiEngine,
    Extern, Linker, Module as WasmiModule, Store, Table, TypedFunc, TypedResumableCall,
    WasmResults,
};
use wasmi_wasi::{sync as wasmi_wasi_sync, WasiCtx as WasmiWasiCtx};

/// Store state shared by Wasmi hostcalls and optional WASI bindings.
/// 供 Wasmi hostcall 与可选 WASI 绑定共享的 store 状态。
#[derive(Clone)]
struct WasmiStoreData {
    /// Existing spear host API surface. / 现有 spear host API 能力面。
    host_api: crate::spearlet::execution::host_api::DefaultHostApi,
    /// Optional WASI context enabled by runtime config. / 由运行时配置启用的可选 WASI 上下文。
    wasi_ctx: WasmiWasiCtx,
    /// Captured WASI stdio buffers for post-execution flushing. / 用于执行后刷新的 WASI stdio 捕获缓冲区。
    wasi_stdio_capture: WasmiCapturedStdio,
}

/// Shared writer buffer used by WASI `WritePipe`.
/// 被 WASI `WritePipe` 共享使用的 writer 缓冲区。
type SharedWriteBuffer = Arc<StdRwLock<Cursor<Vec<u8>>>>;

/// Captured WASI stdio handles for one Wasmi execution.
/// 单次 Wasmi 执行的 WASI stdio 捕获句柄。
#[derive(Clone, Default)]
struct WasmiCapturedStdio {
    stdout: Option<SharedWriteBuffer>,
    stderr: Option<SharedWriteBuffer>,
}

/// Built WASI context plus any capture handles needed after execution.
/// 构建完成的 WASI 上下文，以及执行结束后需要读取的 capture 句柄。
struct BuiltWasmiWasiCtx {
    wasi_ctx: WasmiWasiCtx,
    captured_stdio: WasmiCapturedStdio,
}

impl Deref for WasmiStoreData {
    type Target = crate::spearlet::execution::host_api::DefaultHostApi;

    fn deref(&self) -> &Self::Target {
        &self.host_api
    }
}

impl DerefMut for WasmiStoreData {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.host_api
    }
}

/// Wasmi execution budget / Wasmi 执行预算
#[derive(Debug, Clone, Copy)]
struct WasmiExecutionBudget {
    /// Absolute deadline if timeout is configured. / 配置超时时的绝对截止时间。
    deadline: Option<Instant>,
    /// Total fuel budget for one execution; `None` means unlimited.
    /// 单次执行的总 fuel 预算；`None` 表示不限制总预算。
    total_fuel_budget: Option<u64>,
    /// Fuel granted to each resumable slice. / 每个可恢复分片授予的 fuel 数量。
    fuel_per_slice: u64,
    /// Safety cap for resume attempts; `None` means unlimited.
    /// 恢复执行次数的安全上限；`None` 表示不限制。
    max_resume_steps: Option<u32>,
}

/// Build the Wasmi engine used for guest execution.
/// 构建用于 guest 执行的 Wasmi engine。
fn build_execution_engine(enable_fuel: bool) -> WasmiEngine {
    let mut cfg = WasmiConfig::default();
    if enable_fuel {
        cfg.consume_fuel(true);
        // Use eager compilation so translation fuel is paid before execution slices begin.
        // 使用预编译模式，避免 lazy translation 的 fuel 计入执行分片并干扰 resumable 调度。
        cfg.compilation_mode(WasmiCompilationMode::Eager);
    }
    WasmiEngine::new(&cfg)
}

/// Resumable Wasmi call state that can be scheduled for the next quantum.
/// 可被调度到下一个执行量子的 Wasmi 可恢复调用状态。
struct WasmiTypedCallContinuation<Results> {
    /// Stored resumable call returned by Wasmi after fuel exhaustion.
    /// Wasmi 在 fuel 耗尽后返回并缓存的可恢复调用。
    resumable: TypedResumableCall<Results>,
    /// Remaining total fuel budget that future quanta may still consume.
    /// `None` means the execution has no total budget ceiling.
    /// 后续量子仍可继续消耗的剩余总 fuel 预算；`None` 表示本次执行不限制总预算。
    remaining_total_budget: Option<u64>,
    /// Resume steps already authorized for this call.
    /// 当前调用已经授权的 resume 次数。
    resume_steps: u32,
}

/// Result of executing a single Wasmi quantum.
/// 执行一个 Wasmi 量子后的结果。
enum WasmiQuantumOutcome<Results> {
    /// Call completed within the current quantum.
    /// 调用在当前量子内完成。
    Finished(Results),
    /// Call yielded and should be resumed by a later quantum.
    /// 调用让出了执行权，需要由后续量子恢复。
    Yielded(WasmiTypedCallContinuation<Results>),
}

/// Preflight the artifact against the current Wasmi host ABI surface.
/// 根据当前 Wasmi host ABI 能力对制品做预检。
pub(crate) fn precheck_host_abi(
    module_bytes: &[u8],
    enable_wasi: bool,
    backend_supports_wasi: bool,
) -> ExecutionResult<()> {
    let engine = WasmiEngine::default();
    let module =
        WasmiModule::new(&engine, module_bytes).map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmi module error: {}", error),
        })?;

    let required_spear_imports = module
        .imports()
        .filter(|import| import.module() == "spear")
        .map(|import| import.name().to_string())
        .collect::<Vec<_>>();
    host_abi_surface::validate_spear_imports("wasmi", &required_spear_imports)?;

    let wasi_imports = module
        .imports()
        .filter(|import| import.module().starts_with("wasi"))
        .map(|import| format!("{}::{}", import.module(), import.name()))
        .collect::<Vec<_>>();
    let unsupported_non_spear = module
        .imports()
        .filter(|import| {
            import.module() != "spear"
                && (!enable_wasi || !backend_supports_wasi || !import.module().starts_with("wasi"))
        })
        .map(|import| format!("{}::{}", import.module(), import.name()))
        .collect::<Vec<_>>();

    host_abi_surface::validate_wasi_imports(
        "wasmi",
        &wasi_imports,
        enable_wasi,
        backend_supports_wasi,
    )?;
    host_abi_surface::validate_non_spear_imports("wasmi", &unsupported_non_spear)?;

    Ok(())
}

/// Create one shared capture pipe plus its backing buffer.
/// 创建一个共享 capture pipe 以及它背后的缓冲区。
fn new_capture_pipe() -> (WritePipe<Cursor<Vec<u8>>>, SharedWriteBuffer) {
    let shared = Arc::new(StdRwLock::new(Cursor::new(Vec::new())));
    (WritePipe::from_shared(shared.clone()), shared)
}

/// Read one captured stdio buffer into lossy UTF-8 text.
/// 将一个捕获到的 stdio 缓冲区读取为宽容的 UTF-8 文本。
fn read_captured_buffer(buffer: &SharedWriteBuffer) -> Option<String> {
    let guard = buffer.read().ok()?;
    let bytes = guard.get_ref();
    if bytes.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// Flush captured WASI stdio back into the existing wasm log pipeline.
/// 将捕获到的 WASI stdio 刷回现有 wasm 日志链路。
fn flush_captured_wasi_stdio(store: &mut Store<WasmiStoreData>) {
    let (stdout, stderr) = {
        let capture = store.data().wasi_stdio_capture.clone();
        (
            capture.stdout.as_ref().and_then(read_captured_buffer),
            capture.stderr.as_ref().and_then(read_captured_buffer),
        )
    };

    if let Some(stdout) = stdout {
        for line in stdout.lines() {
            if !line.is_empty() {
                store
                    .data_mut()
                    .wasm_log_write("info", &format!("[wasi stdout] {}", line));
            }
        }
    }
    if let Some(stderr) = stderr {
        for line in stderr.lines() {
            if !line.is_empty() {
                store
                    .data_mut()
                    .wasm_log_write("warn", &format!("[wasi stderr] {}", line));
            }
        }
    }
}

/// Build one minimal WASI context for the Wasmi backend.
/// 为 Wasmi backend 构建一个最小可用的 WASI 上下文。
fn build_wasi_ctx(execution_config: &WasmExecutionConfig) -> ExecutionResult<BuiltWasmiWasiCtx> {
    let mut builder = wasmi_wasi_sync::WasiCtxBuilder::new();
    let mut captured_stdio = WasmiCapturedStdio::default();
    builder.inherit_stdin();
    match execution_config.wasi_stdio_mode {
        WasmWasiStdioMode::Inherit => {
            builder.inherit_stdout().inherit_stderr();
        }
        WasmWasiStdioMode::Capture => {
            let (stdout_pipe, stdout_buffer) = new_capture_pipe();
            let (stderr_pipe, stderr_buffer) = new_capture_pipe();
            builder.stdout(Box::new(stdout_pipe));
            builder.stderr(Box::new(stderr_pipe));
            captured_stdio.stdout = Some(stdout_buffer);
            captured_stdio.stderr = Some(stderr_buffer);
        }
        WasmWasiStdioMode::Discard => {
            builder.stdout(Box::new(WritePipe::new(std::io::sink())));
            builder.stderr(Box::new(WritePipe::new(std::io::sink())));
        }
    }

    for (key, value) in &execution_config.wasi_env_vars {
        builder
            .env(key, value)
            .map_err(|error| ExecutionError::InvalidConfiguration {
                message: format!("invalid wasmi WASI env '{}': {}", key, error),
            })?;
    }

    for guest_dir in &execution_config.wasi_allowed_dirs {
        let dir =
            wasmi_wasi_sync::Dir::open_ambient_dir(guest_dir, wasmi_wasi_sync::ambient_authority())
                .map_err(|error| ExecutionError::InvalidConfiguration {
                    message: format!("open wasmi WASI dir '{}' error: {}", guest_dir, error),
                })?;
        builder.preopened_dir(dir, guest_dir).map_err(|error| {
            ExecutionError::InvalidConfiguration {
                message: format!(
                    "register wasmi WASI preopened dir '{}' error: {}",
                    guest_dir, error
                ),
            }
        })?;
    }

    Ok(BuiltWasmiWasiCtx {
        wasi_ctx: builder.build(),
        captured_stdio,
    })
}

/// Execute one Wasmi export on demand without a dedicated worker thread.
/// 在没有专用 worker 线程的前提下按需执行一个 Wasmi 导出函数。
pub(crate) async fn execute_function(
    runtime: &WasmRuntime,
    instance: &Arc<TaskInstance>,
    instance_handle: &WasmInstanceHandle,
    execution_id: &str,
    function_name: &str,
    timeout_ms: Option<u64>,
) -> ExecutionResult<Vec<u8>> {
    let exec_guard = match instance_handle.exec_lock.clone().try_lock_owned() {
        Ok(guard) => guard,
        Err(_) => {
            return Err(ExecutionError::InvalidRequest {
                message: "another execution already in progress".to_string(),
            });
        }
    };
    // Bind the same trusted identity and MCP policy as WasmEdge / 与 WasmEdge 绑定相同的可信身份及 MCP 策略。
    let task_policy = Arc::new(crate::spearlet::mcp::task_subset::parse_task_config(
        &instance.config.task_config,
    ));
    let mut host_api =
        crate::spearlet::execution::host_api::DefaultHostApi::new(runtime.runtime_config.clone())
            .with_task_policy(instance.task_id.clone(), task_policy)
            .with_instance_id(instance.id().to_string());
    host_api.set_execution_id(Some(execution_id.to_string()));
    if let Some(archive_writer) = runtime.archive_writer.read().clone() {
        host_api = host_api.with_archive_writer(archive_writer);
    }
    let built_wasi_ctx = build_wasi_ctx(&runtime.config.execution_config)?;
    let budget = build_execution_budget(runtime, timeout_ms);

    let engine = build_execution_engine(runtime.config.security_config.enable_fuel);
    let module = WasmiModule::new(&engine, &instance_handle.module_handle.module_bytes).map_err(
        |error| ExecutionError::RuntimeError {
            message: format!("wasmi module error: {}", error),
        },
    )?;
    let linker = build_linker(&engine, &runtime.config.execution_config)?;
    {
        let mut state = instance_handle.state.lock().await;
        state.last_execution_time = Some(std::time::SystemTime::now());
        state.is_running = true;
        state.current_function = Some(function_name.to_string());
    }
    let lifecycle = lifecycle::Invocation::new(host_api.clone(), execution_id);
    let _waiter = lifecycle::InvocationWaiter(lifecycle.clone());
    let mut store = Store::new(
        &engine,
        WasmiStoreData {
            host_api,
            wasi_ctx: built_wasi_ctx.wasi_ctx,
            wasi_stdio_capture: built_wasi_ctx.captured_stdio,
        },
    );
    let function_name = function_name.to_string();
    let instance_id = instance.id().to_string();
    let execution_id_for_run = execution_id.to_string();
    let runtime = runtime.clone();

    let instantiate = move || -> ExecutionResult<Vec<u8>> {
        check_deadline(&budget, timeout_ms)?;
        let result = (|| -> ExecutionResult<Vec<u8>> {
            let instance = linker
                .instantiate_and_start(&mut store, &module)
                .map_err(|error| ExecutionError::RuntimeError {
                    message: format!("wasmi instantiate error: {}", error),
                })?;

            if let Ok(func) = instance.get_typed_func::<(), ()>(&store, &function_name) {
                return drive_typed_call(
                    &runtime,
                    &mut store,
                    func,
                    budget,
                    &instance_id,
                    &execution_id_for_run,
                    timeout_ms,
                    |_| Vec::new(),
                );
            }

            if let Ok(func) = instance.get_typed_func::<(), i32>(&store, &function_name) {
                return drive_typed_call(
                    &runtime,
                    &mut store,
                    func,
                    budget,
                    &instance_id,
                    &execution_id_for_run,
                    timeout_ms,
                    |value| format!("[{}]", value).into_bytes(),
                );
            }

            if let Ok(func) = instance.get_typed_func::<(), i64>(&store, &function_name) {
                return drive_typed_call(
                    &runtime,
                    &mut store,
                    func,
                    budget,
                    &instance_id,
                    &execution_id_for_run,
                    timeout_ms,
                    |value| format!("[{}]", value).into_bytes(),
                );
            }

            Err(ExecutionError::InvalidRequest {
            message: format!(
                "wasmi currently supports only zero-argument exports returning (), i32, or i64; unsupported function '{}'",
                function_name
            ),
        })
        })();
        flush_captured_wasi_stdio(&mut store);
        result
    };

    let worker_lifecycle = lifecycle.clone();
    let worker_state = instance_handle.state.clone();
    let worker = move || {
        // The worker retains exclusive VM ownership until its host work has drained.
        // worker 在宿主工作清理完成前持续持有 VM 排他归属。
        let _exec_guard = exec_guard;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(instantiate))
            .unwrap_or_else(|panic| {
                let message = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_string()))
                    .unwrap_or_else(|| "non-string panic payload".into());
                Err(ExecutionError::RuntimeError {
                    message: format!("wasmi worker panicked: {message}"),
                })
            });
        worker_lifecycle.finish();
        {
            let mut state = worker_state.blocking_lock();
            state.is_running = false;
            state.current_function = None;
        }
        result
    };
    let result = async {
        match timeout_ms {
            Some(timeout_ms) if timeout_ms > 0 => tokio::time::timeout(
                std::time::Duration::from_millis(timeout_ms),
                tokio::task::spawn_blocking(worker),
            )
            .await
            .map_err(|_| ExecutionError::ExecutionTimeout { timeout_ms })?
            .map_err(|error| ExecutionError::RuntimeError {
                message: format!("wasmi task join error: {}", error),
            })?,
            _ => tokio::task::spawn_blocking(worker).await.map_err(|error| {
                ExecutionError::RuntimeError {
                    message: format!("wasmi task join error: {}", error),
                }
            })?,
        }
    }
    .await;

    // On timeout, close host waits now; the worker alone clears termination after it exits.
    // 超时时立即关闭宿主等待；只有 worker 在退出后清理终止状态。
    if matches!(&result, Err(ExecutionError::ExecutionTimeout { .. })) {
        lifecycle.cancel();
        lifecycle.drain().await;
    }
    result
}

struct WasmiGuestRuntime<'a, 'b> {
    caller: &'a mut Caller<'b, WasmiStoreData>,
}

const GUEST_INVALID_PTR_ERRNO: i32 = -14;
const GUEST_INVALID_ARG_ERRNO: i32 = -crate::spearlet::execution::host_api::errno::SPEAR_EINVAL;
const GUEST_INVALID_JSON_ERRNO: i32 = -5;
const GUEST_INTERNAL_ERRNO: i32 = -5;

impl shared_host_abi::GuestMemory for WasmiGuestRuntime<'_, '_> {
    fn read(&mut self, ptr: i32, len: i32) -> Result<Vec<u8>, i32> {
        if ptr < 0 || len < 0 {
            return Err(GUEST_INVALID_PTR_ERRNO);
        }
        let memory = self
            .caller
            .get_export("memory")
            .and_then(Extern::into_memory)
            .ok_or(GUEST_INVALID_PTR_ERRNO)?;
        let mut bytes = vec![0_u8; len as usize];
        memory
            .read(&mut *self.caller, ptr as usize, &mut bytes)
            .map_err(|_| GUEST_INVALID_PTR_ERRNO)?;
        Ok(bytes)
    }

    fn write(&mut self, ptr: i32, data: &[u8]) -> Result<(), i32> {
        if ptr < 0 {
            return Err(GUEST_INVALID_PTR_ERRNO);
        }
        let memory = self
            .caller
            .get_export("memory")
            .and_then(Extern::into_memory)
            .ok_or(GUEST_INVALID_PTR_ERRNO)?;
        memory
            .write(&mut *self.caller, ptr as usize, data)
            .map_err(|_| GUEST_INVALID_PTR_ERRNO)
    }
}

impl shared_host_abi::GuestToolRuntime for WasmiGuestRuntime<'_, '_> {
    fn invoke_tool(
        &mut self,
        fn_offset: i32,
        args_ptr: i32,
        args_len: i32,
        out_ptr: i32,
        out_len_ptr: i32,
    ) -> Result<i32, i32> {
        if fn_offset < 0 {
            return Err(GUEST_INVALID_PTR_ERRNO);
        }

        let table = exported_table(self.caller).ok_or(GUEST_INTERNAL_ERRNO)?;
        let func = match table.get(&*self.caller, fn_offset as u64) {
            Some(wasmi::Ref::Func(wasmi::Nullable::Val(func))) => func,
            _ => return Err(GUEST_INTERNAL_ERRNO),
        };
        let typed = func
            .typed::<(i32, i32, i32, i32), i32>(&*self.caller)
            .map_err(|_| GUEST_INTERNAL_ERRNO)?;
        typed
            .call(
                &mut *self.caller,
                (args_ptr, args_len, out_ptr, out_len_ptr),
            )
            .map_err(|_| GUEST_INTERNAL_ERRNO)
    }
}

/// Abort one Wasmi hostcall when the runtime has already requested termination.
/// 当运行时已经发出终止请求时，中止当前 Wasmi hostcall。
fn abort_on_termination_request(caller: &Caller<'_, WasmiStoreData>) -> Result<(), wasmi::Error> {
    if let Some(message) = shared_host_abi::termination_message(caller.data()) {
        caller.data().wasm_log_write("warn", &message);
        return Err(wasmi::Error::new(message));
    }
    Ok(())
}

/// Resolve the exported guest function table used for indirect tool callbacks.
/// 解析用于间接 tool callback 的已导出 guest 函数表。
fn exported_table(caller: &mut Caller<'_, WasmiStoreData>) -> Option<Table> {
    ["__indirect_function_table", "table"]
        .iter()
        .find_map(|name| caller.get_export(name).and_then(Extern::into_table))
}

/// Canonical hostcall names explicitly registered by the Wasmi backend.
/// Wasmi backend 显式注册的标准 hostcall 名称。
macro_rules! for_each_wasmi_hostcall {
    ($callback:ident, $ctx:expr) => {
        // File semantics live in one shared ABI layer / 文件语义统一位于共享 ABI 层
        $callback!($ctx, "fs_list", |mut caller: Caller<'_, WasmiStoreData>,
                                     ptr: i32,
                                     len: i32,
                                     after_ptr: i32,
                                     after_len: i32,
                                     limit: i32,
                                     out: i32,
                                     cap: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::list(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                ptr,
                len,
                after_ptr,
                after_len,
                limit,
                out,
                cap,
            ))
        });
        $callback!($ctx, "fs_stat", |mut caller: Caller<'_, WasmiStoreData>,
                                     ptr: i32,
                                     len: i32,
                                     out: i32,
                                     cap: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::stat(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                ptr,
                len,
                out,
                cap,
            ))
        });
        $callback!($ctx, "fs_open", |mut caller: Caller<'_, WasmiStoreData>,
                                     ptr: i32,
                                     len: i32,
                                     flags: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::open(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                ptr,
                len,
                flags,
            ))
        });
        $callback!($ctx, "fs_read", |mut caller: Caller<'_, WasmiStoreData>,
                                     fd: i32,
                                     out: i32,
                                     len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::read(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                fd,
                out,
                len,
                None,
            ))
        });
        $callback!($ctx, "fs_pread", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                      fd: i32,
                                      out: i32,
                                      len: i32,
                                      offset: i64|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::read(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                fd,
                out,
                len,
                Some(offset),
            ))
        });
        $callback!($ctx, "fs_seek", |caller: Caller<'_, WasmiStoreData>,
                                     fd: i32,
                                     offset: i64,
                                     whence: i32|
         -> Result<i64, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller
                .data()
                .fs_seek(fd, offset, whence)
                .unwrap_or_else(|e| e as i64))
        });
        $callback!($ctx, "fs_close", |caller: Caller<'_, WasmiStoreData>,
                                      fd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().fs_close(fd))
        });
        $callback!($ctx, "fs_abort", |caller: Caller<'_, WasmiStoreData>,
                                      fd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().fs_abort(fd))
        });
        $callback!($ctx, "fs_write", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                      fd: i32,
                                      ptr: i32,
                                      len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::write(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                fd,
                ptr,
                len,
            ))
        });
        $callback!($ctx, "fs_mkdir", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                      ptr: i32,
                                      len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::mkdir(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                ptr,
                len,
            ))
        });
        $callback!($ctx, "fs_remove", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                       ptr: i32,
                                       len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::remove(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                ptr,
                len,
            ))
        });
        $callback!($ctx, "fs_move", |mut caller: Caller<'_, WasmiStoreData>,
                                     ptr: i32,
                                     len: i32,
                                     dest: i32,
                                     dest_len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            Ok(shared_file_abi::move_entry(
                &host,
                &mut WasmiGuestRuntime {
                    caller: &mut caller,
                },
                ptr,
                len,
                dest,
                dest_len,
            ))
        });
        $callback!(
            $ctx,
            "time_now_ms",
            |caller: Caller<'_, WasmiStoreData>| -> Result<i64, wasmi::Error> {
                abort_on_termination_request(&caller)?;
                Ok(shared_host_abi::host_time_now_ms(caller.data()))
            }
        );
        $callback!(
            $ctx,
            "wall_time_s",
            |caller: Caller<'_, WasmiStoreData>| -> Result<i64, wasmi::Error> {
                abort_on_termination_request(&caller)?;
                Ok(shared_host_abi::host_wall_time_s())
            }
        );
        $callback!(
            $ctx,
            "random_i64",
            |caller: Caller<'_, WasmiStoreData>| -> Result<i64, wasmi::Error> {
                abort_on_termination_request(&caller)?;
                Ok(shared_host_abi::host_random_i64())
            }
        );
        $callback!($ctx, "random_bytes", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                          out_ptr: i32,
                                          len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_random_bytes(
                &host_api,
                &mut memory,
                out_ptr,
                len,
                GUEST_INVALID_ARG_ERRNO,
            ))
        });
        $callback!($ctx, "sleep_ms", |caller: Caller<'_, WasmiStoreData>,
                                      ms: i32|
         -> Result<(), wasmi::Error> {
            abort_on_termination_request(&caller)?;
            shared_host_abi::host_sleep_ms(caller.data(), ms).map_err(wasmi::Error::new)?;
            Ok(())
        });
        $callback!($ctx, "log", move |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                      level: i32,
                                      ptr: i32,
                                      len: i32|
              -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            match shared_host_abi::host_log(&host_api, &mut memory, level, ptr, len) {
                Ok(status) => Ok(status),
                Err(error_code) => Ok(error_code),
            }
        });
        $callback!($ctx, "user_stream_open", |caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                              stream_id: i32,
                                              direction: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().user_stream_open(stream_id, direction))
        });
        $callback!($ctx, "user_stream_read", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                              fd: i32,
                                              out_ptr: i32,
                                              out_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_user_stream_read(
                &host_api,
                &mut memory,
                fd,
                out_ptr,
                out_len_ptr,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "user_stream_write", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                               fd: i32,
                                               buf_ptr: i32,
                                               buf_len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_user_stream_write(
                &host_api,
                &mut memory,
                fd,
                buf_ptr,
                buf_len,
            ))
        });
        $callback!($ctx, "user_stream_close", |caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                               fd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().user_stream_close(fd))
        });
        $callback!($ctx, "user_stream_ctl_open", |caller: Caller<
            '_,
            WasmiStoreData,
        >|
         -> Result<
            i32,
            wasmi::Error,
        > {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().user_stream_ctl_open())
        });
        $callback!($ctx, "user_stream_ctl_read", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                                  fd: i32,
                                                  out_ptr: i32,
                                                  out_len_ptr: i32|
         -> Result<
            i32,
            wasmi::Error,
        > {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_user_stream_ctl_read(
                &host_api,
                &mut memory,
                fd,
                out_ptr,
                out_len_ptr,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "spear_epoll_create", |caller: Caller<
            '_,
            WasmiStoreData,
        >|
         -> Result<
            i32,
            wasmi::Error,
        > {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().spear_ep_create())
        });
        $callback!($ctx, "spear_epoll_ctl", |caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                             epfd: i32,
                                             op: i32,
                                             fd: i32,
                                             events: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().spear_ep_ctl(epfd, op, fd, events))
        });
        $callback!($ctx, "spear_epoll_wait", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                              epfd: i32,
                                              out_ptr: i32,
                                              out_len_ptr: i32,
                                              timeout_ms: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_spear_epoll_wait(
                &host_api,
                &mut memory,
                epfd,
                out_ptr,
                out_len_ptr,
                timeout_ms,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "spear_epoll_close", |caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                               epfd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().spear_ep_close(epfd))
        });
        $callback!($ctx, "spear_fd_ctl", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                          fd: i32,
                                          cmd: i32,
                                          arg_ptr: i32,
                                          arg_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_spear_fd_ctl(
                &host_api,
                &mut memory,
                fd,
                cmd,
                arg_ptr,
                arg_len_ptr,
                -crate::spearlet::execution::host_api::errno::SPEAR_EINVAL,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "rtasr_create", |caller: Caller<
            '_,
            WasmiStoreData,
        >|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().rtasr_create())
        });
        $callback!($ctx, "rtasr_ctl", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                       fd: i32,
                                       cmd: i32,
                                       arg_ptr: i32,
                                       arg_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_rtasr_ctl(
                &host_api,
                &mut memory,
                fd,
                cmd,
                arg_ptr,
                arg_len_ptr,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "rtasr_write", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                         fd: i32,
                                         buf_ptr: i32,
                                         buf_len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_rtasr_write(
                &host_api,
                &mut memory,
                fd,
                buf_ptr,
                buf_len,
            ))
        });
        $callback!($ctx, "rtasr_read", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                        fd: i32,
                                        out_ptr: i32,
                                        out_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_rtasr_read(
                &host_api,
                &mut memory,
                fd,
                out_ptr,
                out_len_ptr,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "rtasr_close", |caller: Caller<'_, WasmiStoreData>,
                                         fd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().rtasr_close(fd))
        });
        $callback!(
            $ctx,
            "mic_create",
            |caller: Caller<'_, WasmiStoreData>| -> Result<i32, wasmi::Error> {
                abort_on_termination_request(&caller)?;
                Ok(caller.data().mic_create())
            }
        );
        $callback!($ctx, "mic_ctl", |mut caller: Caller<'_, WasmiStoreData>,
                                     fd: i32,
                                     cmd: i32,
                                     arg_ptr: i32,
                                     arg_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_mic_ctl(
                &host_api,
                &mut memory,
                fd,
                cmd,
                arg_ptr,
                arg_len_ptr,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "mic_read", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                      fd: i32,
                                      out_ptr: i32,
                                      out_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_mic_read(
                &host_api,
                &mut memory,
                fd,
                out_ptr,
                out_len_ptr,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "mic_close", |caller: Caller<'_, WasmiStoreData>,
                                       fd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().mic_close(fd))
        });
        $callback!($ctx, "cchat_create", |caller: Caller<
            '_,
            WasmiStoreData,
        >|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().cchat_create())
        });
        $callback!($ctx, "cchat_write_msg", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                             fd: i32,
                                             role_ptr: i32,
                                             role_len: i32,
                                             content_ptr: i32,
                                             content_len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_cchat_write_msg(
                &host_api,
                &mut memory,
                fd,
                role_ptr,
                role_len,
                content_ptr,
                content_len,
            ))
        });
        $callback!($ctx, "cchat_write_json_msg", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                                  fd: i32,
                                                  role_ptr: i32,
                                                  role_len: i32,
                                                  content_ptr: i32,
                                                  content_len: i32|
         -> Result<
            i32,
            wasmi::Error,
        > {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_cchat_write_json_msg(
                &host_api,
                &mut memory,
                fd,
                role_ptr,
                role_len,
                content_ptr,
                content_len,
                GUEST_INVALID_JSON_ERRNO,
            ))
        });
        $callback!($ctx, "cchat_write_fn", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                            fd: i32,
                                            fn_offset: i32,
                                            fn_ptr: i32,
                                            fn_len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_cchat_write_fn(
                &host_api,
                &mut memory,
                fd,
                fn_offset,
                fn_ptr,
                fn_len,
            ))
        });
        $callback!($ctx, "cchat_ctl", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                       fd: i32,
                                       cmd: i32,
                                       arg_ptr: i32,
                                       arg_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_cchat_ctl(
                &host_api,
                &mut memory,
                fd,
                cmd,
                arg_ptr,
                arg_len_ptr,
                -crate::spearlet::execution::host_api::errno::SPEAR_EINVAL,
                GUEST_INVALID_JSON_ERRNO,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        $callback!($ctx, "cchat_send", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                        fd: i32,
                                        flags: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut runtime = WasmiGuestRuntime {
                caller: &mut caller,
            };
            match shared_host_abi::host_cchat_send(
                &host_api,
                &mut runtime,
                fd,
                flags,
                GUEST_INTERNAL_ERRNO,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ) {
                Ok(response_fd) => Ok(response_fd),
                Err(error) => Ok(error),
            }
        });
        $callback!($ctx, "cchat_recv", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                        response_fd: i32,
                                        out_ptr: i32,
                                        out_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host_api = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_cchat_recv(
                &host_api,
                &mut memory,
                response_fd,
                out_ptr,
                out_len_ptr,
                GUEST_INVALID_PTR_ERRNO,
                -crate::spearlet::execution::host_api::errno::SPEAR_ENOSPC,
            ))
        });
        // File ASR shares the ABI implementation with WasmEdge.
        // 文件 ASR 与 WasmEdge 共用 ABI 实现。
        $callback!(
            $ctx,
            "asr_create",
            |caller: Caller<'_, WasmiStoreData>| -> Result<i32, wasmi::Error> {
                abort_on_termination_request(&caller)?;
                Ok(caller.data().asr_create())
            }
        );
        $callback!($ctx, "asr_send", |caller: Caller<'_, WasmiStoreData>,
                                      fd: i32,
                                      flags: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller
                .data()
                .asr_send(fd, flags)
                .unwrap_or_else(|error| error))
        });
        $callback!($ctx, "asr_write", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                       fd: i32,
                                       ptr: i32,
                                       len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_asr_write(
                &host,
                &mut memory,
                fd,
                ptr,
                len,
            ))
        });
        $callback!($ctx, "asr_ctl", |mut caller: Caller<'_, WasmiStoreData>,
                                     fd: i32,
                                     cmd: i32,
                                     ptr: i32,
                                     len: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_asr_ctl(
                &host,
                &mut memory,
                fd,
                cmd,
                ptr,
                len,
            ))
        });
        $callback!($ctx, "asr_recv", |mut caller: Caller<
            '_,
            WasmiStoreData,
        >,
                                      fd: i32,
                                      out_ptr: i32,
                                      out_len_ptr: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            let host = caller.data().clone();
            let mut memory = WasmiGuestRuntime {
                caller: &mut caller,
            };
            Ok(shared_host_abi::host_asr_recv(
                &host,
                &mut memory,
                fd,
                out_ptr,
                out_len_ptr,
            ))
        });
        $callback!($ctx, "asr_close", |caller: Caller<'_, WasmiStoreData>,
                                       fd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().asr_close(fd))
        });
        $callback!($ctx, "cchat_close", |caller: Caller<'_, WasmiStoreData>,
                                         fd: i32|
         -> Result<i32, wasmi::Error> {
            abort_on_termination_request(&caller)?;
            Ok(caller.data().cchat_close(fd))
        });
    };
}

/// Return the hostcall names explicitly registered by the Wasmi backend.
/// 返回 Wasmi backend 显式注册的 hostcall 名称。
#[cfg(test)]
pub(super) fn registered_hostcall_names() -> Vec<&'static str> {
    macro_rules! push_wasmi_hostcall_name {
        ($names:expr, $name:literal, $func:expr) => {
            $names.push($name);
        };
    }

    let mut names = Vec::new();
    for_each_wasmi_hostcall!(push_wasmi_hostcall_name, names);
    names
}

/// Register one `spear` hostcall into the Wasmi linker with consistent error mapping.
/// 以统一错误映射方式向 Wasmi linker 注册一个 `spear` hostcall。
macro_rules! register_wasmi_hostcall {
    ($linker:expr, $name:literal, $func:expr) => {
        $linker
            .func_wrap("spear", $name, $func)
            .map_err(|error| ExecutionError::RuntimeError {
                message: format!("add wasmi {} function error: {}", $name, error),
            })?;
    };
}

macro_rules! register_wasmi_hostcall_entry {
    ($linker:expr, $name:literal, $func:expr) => {
        register_wasmi_hostcall!($linker, $name, $func);
    };
}

/// Build the minimal `spear` linker surface for the Wasmi backend.
/// 为 Wasmi backend 构建最小 `spear` linker 能力面。
fn build_linker(
    engine: &WasmiEngine,
    execution_config: &WasmExecutionConfig,
) -> ExecutionResult<Linker<WasmiStoreData>> {
    let mut linker = Linker::new(engine);

    if execution_config.enable_wasi {
        wasmi_wasi_sync::add_to_linker(&mut linker, |state: &mut WasmiStoreData| {
            &mut state.wasi_ctx
        })
        .map_err(|error| ExecutionError::RuntimeError {
            message: format!("add wasmi wasi linker error: {}", error),
        })?;
    }

    for_each_wasmi_hostcall!(register_wasmi_hostcall_entry, linker);

    Ok(linker)
}

/// Build the per-execution budget for the Wasmi backend.
/// 为 Wasmi backend 构建单次执行预算。
fn build_execution_budget(runtime: &WasmRuntime, timeout_ms: Option<u64>) -> WasmiExecutionBudget {
    let configured_total_fuel_budget = runtime.config.security_config.fuel_limit;
    let total_fuel_budget = if configured_total_fuel_budget == 0 {
        None
    } else {
        Some(configured_total_fuel_budget)
    };
    let fuel_per_slice = total_fuel_budget.unwrap_or(10_000).min(10_000).max(1);
    let max_resume_steps = match runtime.config.security_config.max_resume_steps {
        0 => None,
        limit => Some(limit),
    };
    let deadline = timeout_ms
        .filter(|timeout_ms| *timeout_ms > 0)
        .map(|timeout_ms| Instant::now() + Duration::from_millis(timeout_ms));

    WasmiExecutionBudget {
        deadline,
        total_fuel_budget,
        fuel_per_slice,
        max_resume_steps,
    }
}

/// Check the current Wasmi execution deadline.
/// 检查当前 Wasmi 执行是否已经超时。
fn check_deadline(budget: &WasmiExecutionBudget, timeout_ms: Option<u64>) -> ExecutionResult<()> {
    if let Some(deadline) = budget.deadline {
        if Instant::now() >= deadline {
            return Err(ExecutionError::ExecutionTimeout {
                timeout_ms: timeout_ms.unwrap_or_default(),
            });
        }
    }
    Ok(())
}

/// Observe cancellation even when guest code makes no further hostcalls.
/// 即使 guest 不再调用宿主函数，也能观察到取消信号。
fn check_termination(instance_id: &str, execution_id: &str) -> ExecutionResult<()> {
    if let Some(snapshot) =
        crate::spearlet::execution::host_api::termination::instance_termination_registry()
            .read_termination_request(instance_id)
    {
        return Err(ExecutionError::InstanceDestroyed {
            message: snapshot
                .message
                .unwrap_or_else(|| "wasmi instance destroyed".to_string()),
        });
    }

    if let Some(snapshot) =
        crate::spearlet::execution::host_api::termination::execution_termination_registry()
            .read_termination_request(execution_id)
    {
        return Err(ExecutionError::ExecutionTerminated {
            message: snapshot
                .message
                .unwrap_or_else(|| "wasmi execution terminated".to_string()),
        });
    }

    Ok(())
}

/// Map a Wasmi execution error into the runtime's error surface.
/// 将 Wasmi 执行错误映射到运行时统一错误类型。
fn map_execution_error(
    instance_id: &str,
    execution_id: &str,
    error: wasmi::Error,
) -> ExecutionError {
    check_termination(instance_id, execution_id)
        .err()
        .unwrap_or_else(|| ExecutionError::RuntimeError {
            message: format!("wasmi exec error: {}", error),
        })
}

/// Grant one new Wasmi fuel slice to the current store.
/// 给当前 store 发放一个新的 Wasmi fuel 分片。
fn prepare_fuel_slice(
    store: &mut Store<WasmiStoreData>,
    remaining_total_budget: Option<u64>,
    budget: &WasmiExecutionBudget,
) -> ExecutionResult<u64> {
    let granted = remaining_total_budget
        .unwrap_or(budget.fuel_per_slice)
        .min(budget.fuel_per_slice)
        .max(1);
    store
        .set_fuel(granted)
        .map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmi set fuel error: {}", error),
        })?;
    Ok(granted)
}

/// Deduct the full granted slice from the remaining total budget.
/// 从剩余总预算中扣减整个已发放的分片预算。
fn spend_fully_consumed_slice(remaining_total_budget: &mut Option<u64>, granted: u64) {
    if let Some(remaining) = remaining_total_budget.as_mut() {
        *remaining = remaining.saturating_sub(granted);
    }
}

/// Deduct the fuel consumed by the latest Wasmi slice.
/// 扣减最近一个 Wasmi 分片实际消耗的 fuel。
fn settle_fuel_slice(
    store: &Store<WasmiStoreData>,
    granted: u64,
    remaining_total_budget: &mut Option<u64>,
) -> ExecutionResult<()> {
    let remaining_in_slice = store
        .get_fuel()
        .map_err(|error| ExecutionError::RuntimeError {
            message: format!("wasmi get fuel error: {}", error),
        })?;
    let consumed = granted.saturating_sub(remaining_in_slice);
    if let Some(remaining) = remaining_total_budget.as_mut() {
        *remaining = remaining.saturating_sub(consumed);
    }
    Ok(())
}

/// Convert one out-of-fuel event into a yielded continuation for a later quantum.
/// 将一次缺 fuel 事件转换为供后续量子恢复的 continuation。
fn yield_after_out_of_fuel<Results>(
    budget: &WasmiExecutionBudget,
    timeout_ms: Option<u64>,
    remaining_total_budget: Option<u64>,
    resume_steps: u32,
    resumable: TypedResumableCall<Results>,
) -> ExecutionResult<WasmiQuantumOutcome<Results>>
where
    Results: WasmResults,
{
    check_deadline(budget, timeout_ms)?;
    if matches!(remaining_total_budget, Some(0)) {
        return Err(ExecutionError::ResourceExhausted {
            message: "wasmi execution exhausted its total fuel budget".to_string(),
        });
    }
    if matches!(budget.max_resume_steps, Some(limit) if resume_steps >= limit) {
        return Err(ExecutionError::ResourceExhausted {
            message: "wasmi execution exceeded the resumable slice limit".to_string(),
        });
    }
    Ok(WasmiQuantumOutcome::Yielded(WasmiTypedCallContinuation {
        resumable,
        remaining_total_budget,
        resume_steps: resume_steps + 1,
    }))
}

/// Start a resumable Wasmi call and execute its first quantum.
/// 启动一个可恢复 Wasmi 调用并执行它的首个量子。
fn start_typed_call<Results>(
    store: &mut Store<WasmiStoreData>,
    func: TypedFunc<(), Results>,
    budget: &WasmiExecutionBudget,
    instance_id: &str,
    execution_id: &str,
    timeout_ms: Option<u64>,
) -> ExecutionResult<WasmiQuantumOutcome<Results>>
where
    Results: WasmResults,
{
    let mut remaining_total_budget = budget.total_fuel_budget;
    check_termination(instance_id, execution_id)?;
    check_deadline(budget, timeout_ms)?;
    let current_grant = prepare_fuel_slice(store, remaining_total_budget, budget)?;
    let resumable = func
        .call_resumable(&mut *store, ())
        .map_err(|error| map_execution_error(instance_id, execution_id, error))?;
    match resumable {
        TypedResumableCall::Finished(results) => {
            settle_fuel_slice(store, current_grant, &mut remaining_total_budget)?;
            Ok(WasmiQuantumOutcome::Finished(results))
        }
        TypedResumableCall::HostTrap(_) => {
            settle_fuel_slice(store, current_grant, &mut remaining_total_budget)?;
            Err(ExecutionError::RuntimeError {
                message: "wasmi resumable host trap is not supported yet".to_string(),
            })
        }
        TypedResumableCall::OutOfFuel(invocation) => {
            spend_fully_consumed_slice(&mut remaining_total_budget, current_grant);
            yield_after_out_of_fuel(
                budget,
                timeout_ms,
                remaining_total_budget,
                0,
                TypedResumableCall::OutOfFuel(invocation),
            )
        }
    }
}

/// Resume one stored Wasmi continuation for a single execution quantum.
/// 恢复一次已保存的 Wasmi continuation，并推进一个执行量子。
fn run_one_quantum<Results>(
    store: &mut Store<WasmiStoreData>,
    continuation: WasmiTypedCallContinuation<Results>,
    budget: &WasmiExecutionBudget,
    instance_id: &str,
    execution_id: &str,
    timeout_ms: Option<u64>,
) -> ExecutionResult<WasmiQuantumOutcome<Results>>
where
    Results: WasmResults,
{
    check_termination(instance_id, execution_id)?;
    check_deadline(budget, timeout_ms)?;
    match continuation.resumable {
        TypedResumableCall::Finished(results) => Ok(WasmiQuantumOutcome::Finished(results)),
        TypedResumableCall::HostTrap(_) => Err(ExecutionError::RuntimeError {
            message: "wasmi resumable host trap is not supported yet".to_string(),
        }),
        TypedResumableCall::OutOfFuel(invocation) => {
            let mut remaining_total_budget = continuation.remaining_total_budget;
            let current_grant = prepare_fuel_slice(store, remaining_total_budget, budget)?;
            let resumable = invocation
                .resume(&mut *store)
                .map_err(|error| map_execution_error(instance_id, execution_id, error))?;
            match resumable {
                TypedResumableCall::Finished(results) => {
                    settle_fuel_slice(store, current_grant, &mut remaining_total_budget)?;
                    Ok(WasmiQuantumOutcome::Finished(results))
                }
                TypedResumableCall::HostTrap(_) => {
                    settle_fuel_slice(store, current_grant, &mut remaining_total_budget)?;
                    Err(ExecutionError::RuntimeError {
                        message: "wasmi resumable host trap is not supported yet".to_string(),
                    })
                }
                TypedResumableCall::OutOfFuel(next_invocation) => {
                    spend_fully_consumed_slice(&mut remaining_total_budget, current_grant);
                    yield_after_out_of_fuel(
                        budget,
                        timeout_ms,
                        remaining_total_budget,
                        continuation.resume_steps,
                        TypedResumableCall::OutOfFuel(next_invocation),
                    )
                }
            }
        }
    }
}

/// Drive one zero-argument Wasmi call using resumable out-of-fuel slices.
/// 使用可恢复的缺 fuel 分片机制推进一个零参数 Wasmi 调用。
fn drive_typed_call<Results, Encode>(
    runtime: &WasmRuntime,
    store: &mut Store<WasmiStoreData>,
    func: TypedFunc<(), Results>,
    budget: WasmiExecutionBudget,
    instance_id: &str,
    execution_id: &str,
    timeout_ms: Option<u64>,
    encode: Encode,
) -> ExecutionResult<Vec<u8>>
where
    Results: WasmResults,
    Encode: Fn(Results) -> Vec<u8>,
{
    if !runtime.config.security_config.enable_fuel {
        check_termination(instance_id, execution_id)?;
        let results = func
            .call(store, ())
            .map_err(|error| map_execution_error(instance_id, execution_id, error))?;
        return Ok(encode(results));
    }
    let mut continuation =
        match start_typed_call(store, func, &budget, instance_id, execution_id, timeout_ms)? {
            WasmiQuantumOutcome::Finished(results) => return Ok(encode(results)),
            WasmiQuantumOutcome::Yielded(continuation) => continuation,
        };
    loop {
        continuation = match run_one_quantum(
            store,
            continuation,
            &budget,
            instance_id,
            execution_id,
            timeout_ms,
        )? {
            WasmiQuantumOutcome::Finished(results) => return Ok(encode(results)),
            WasmiQuantumOutcome::Yielded(next) => next,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spearlet::execution::runtime::{RuntimeConfig, RuntimeType};
    use std::collections::HashMap;

    /// Build a minimal runtime config for Wasmi quantum tests.
    /// 为 Wasmi 量子测试构建最小运行时配置。
    fn test_runtime_config() -> RuntimeConfig {
        RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: crate::spearlet::execution::runtime::ResourcePoolConfig::default(),
        }
    }

    /// Create a resumable zero-argument Wasmi function fixture used by quantum tests.
    /// 构建供量子测试复用的零参数 Wasmi 可恢复函数夹具。
    fn make_quantum_fixture(
        wat: &str,
        function_name: &str,
    ) -> (
        WasmRuntime,
        Store<WasmiStoreData>,
        TypedFunc<(), i32>,
        WasmiExecutionBudget,
    ) {
        let runtime = WasmRuntime::new(&test_runtime_config()).expect("valid test runtime");
        let mut host_api = crate::spearlet::execution::host_api::DefaultHostApi::new(
            runtime.runtime_config.clone(),
        )
        .with_instance_id("inst-test".to_string());
        host_api.set_execution_id(Some("exec-test".to_string()));
        let built_wasi_ctx =
            build_wasi_ctx(&runtime.config.execution_config).expect("valid wasi ctx");

        let engine = build_execution_engine(true);
        let module = WasmiModule::new(&engine, &wat::parse_str(wat).expect("valid wat"))
            .expect("valid wasmi module");
        let linker = build_linker(&engine, &runtime.config.execution_config).expect("valid linker");
        let mut store = Store::new(
            &engine,
            WasmiStoreData {
                host_api,
                wasi_ctx: built_wasi_ctx.wasi_ctx,
                wasi_stdio_capture: built_wasi_ctx.captured_stdio,
            },
        );
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .expect("instantiated module");
        let func = instance
            .get_typed_func::<(), i32>(&store, function_name)
            .expect("typed func");
        let budget = WasmiExecutionBudget {
            deadline: None,
            total_fuel_budget: Some(5_000_000),
            fuel_per_slice: 500,
            max_resume_steps: Some(100_000),
        };
        (runtime, store, func, budget)
    }

    #[test]
    fn test_start_typed_call_yields_on_out_of_fuel() {
        let (_runtime, mut store, func, budget) = make_quantum_fixture(
            r#"
            (module
                (func (export "main") (result i32)
                    (local $i i32)
                    (loop $work
                        local.get $i
                        i32.const 30000
                        i32.lt_s
                        if
                            local.get $i
                            i32.const 1
                            i32.add
                            local.set $i
                            br $work
                        end
                    )
                    local.get $i
                )
            )
            "#,
            "main",
        );

        let outcome = start_typed_call(
            &mut store,
            func,
            &budget,
            "inst-test",
            "exec-test",
            Some(30_000),
        )
        .expect("start quantum succeeds");

        match outcome {
            WasmiQuantumOutcome::Yielded(continuation) => {
                assert!(continuation.remaining_total_budget < budget.total_fuel_budget);
                assert_eq!(continuation.resume_steps, 1);
            }
            WasmiQuantumOutcome::Finished(_) => {
                panic!("expected first quantum to yield after out-of-fuel")
            }
        }
    }

    #[test]
    fn test_run_one_quantum_resumes_to_completion() {
        let (_runtime, mut store, func, budget) = make_quantum_fixture(
            r#"
            (module
                (func (export "main") (result i32)
                    (local $i i32)
                    (loop $work
                        local.get $i
                        i32.const 30000
                        i32.lt_s
                        if
                            local.get $i
                            i32.const 1
                            i32.add
                            local.set $i
                            br $work
                        end
                    )
                    local.get $i
                )
            )
            "#,
            "main",
        );

        let mut continuation = match start_typed_call(
            &mut store,
            func,
            &budget,
            "inst-test",
            "exec-test",
            Some(30_000),
        )
        .expect("start quantum succeeds")
        {
            WasmiQuantumOutcome::Yielded(continuation) => continuation,
            WasmiQuantumOutcome::Finished(_) => panic!("expected yielded continuation"),
        };

        for _ in 0..1_000 {
            match run_one_quantum(
                &mut store,
                continuation,
                &budget,
                "inst-test",
                "exec-test",
                Some(30_000),
            )
            .expect("resume quantum succeeds")
            {
                WasmiQuantumOutcome::Finished(result) => {
                    assert_eq!(result, 30_000);
                    return;
                }
                WasmiQuantumOutcome::Yielded(next) => {
                    assert!(next.remaining_total_budget < budget.total_fuel_budget);
                    continuation = next;
                }
            }
        }

        panic!("expected resumed quantums to finish within the iteration bound");
    }

    #[test]
    fn test_build_execution_budget_defaults_resume_steps_to_unlimited() {
        let runtime = WasmRuntime::new(&test_runtime_config()).expect("valid test runtime");
        let budget = build_execution_budget(&runtime, Some(30_000));

        assert_eq!(budget.max_resume_steps, None);
    }

    #[test]
    fn test_execution_engine_uses_eager_compilation_when_fuel_is_enabled() {
        let engine = build_execution_engine(true);
        let module = WasmiModule::new(
            &engine,
            &wat::parse_str(
                r#"
                (module
                    (func (export "main") (result i32)
                        i32.const 1
                        i32.const 2
                        i32.add
                    )
                )
                "#,
            )
            .expect("valid wat"),
        )
        .expect("valid module");
        let linker = Linker::<()>::new(&engine);
        let mut store = Store::new(&engine, ());
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .expect("instantiated module");
        let func = instance
            .get_typed_func::<(), i32>(&store, "main")
            .expect("typed func");

        store.set_fuel(100).expect("fuel metering enabled");
        let result = func.call(&mut store, ()).expect("function call succeeds");

        assert_eq!(result, 3);
        // Eager compilation avoids charging first-call lazy translation fuel here.
        // 预编译模式避免把首次调用的 lazy translation fuel 计入这里的执行切片。
        assert_eq!(store.get_fuel().expect("fuel available"), 96);
    }
}
