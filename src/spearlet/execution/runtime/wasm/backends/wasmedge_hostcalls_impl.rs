use crate::spearlet::execution::host_api::errno::{
    SPEAR_EBADF, SPEAR_EFAULT, SPEAR_EINVAL, SPEAR_EIO, SPEAR_ENOSPC,
};
use crate::spearlet::execution::host_api::{DefaultHostApi, HostExecutionScopeHandle};
use crate::spearlet::execution::runtime::wasm::shared_file_abi;
use crate::spearlet::execution::runtime::wasm::shared_host_abi;
use crate::spearlet::execution::runtime::{ResourcePoolConfig, RuntimeConfig};
use crate::spearlet::execution::ExecutionError;
use crate::spearlet::execution::RuntimeType;
use crate::spearlet::mcp::task_subset::McpTaskPolicy;
use tracing::debug;
use wasmedge_sdk::{
    error::CoreError, AsInstance, CallingFrame, ImportObject, ImportObjectBuilder, Instance,
    ValType, WasmValue,
};
use wasmedge_sys::ffi;
use wasmedge_sys::instance::function::AsFunc;
use wasmedge_sys::{Executor, Function};

const SPEAR_ERR_INVALID_FD: i32 = -SPEAR_EBADF;
const SPEAR_ERR_INVALID_PTR: i32 = -SPEAR_EFAULT;
const SPEAR_ERR_BUFFER_TOO_SMALL: i32 = -SPEAR_ENOSPC;
const SPEAR_ERR_INVALID_CMD: i32 = -SPEAR_EINVAL;
const SPEAR_ERR_INVALID_ARG: i32 = -SPEAR_EINVAL;
const SPEAR_ERR_INVALID_JSON: i32 = -SPEAR_EIO;
const SPEAR_ERR_INTERNAL: i32 = -SPEAR_EIO;

fn abort_on_termination_request(host_data: &DefaultHostApi) -> Result<(), CoreError> {
    if let Some(msg) = shared_host_abi::termination_message(host_data) {
        host_data.wasm_log_write("warn", &msg);
        return Err(CoreError::Common(
            wasmedge_sdk::error::CoreCommonError::UserDefError,
        ));
    }
    Ok(())
}

macro_rules! guarded {
    ($f:ident) => {
        |host_data: &mut DefaultHostApi,
         instance: &mut Instance,
         frame: &mut CallingFrame,
         input: Vec<WasmValue>|
         -> Result<Vec<WasmValue>, CoreError> {
            abort_on_termination_request(host_data)?;
            $f(host_data, instance, frame, input)
        }
    };
}

/// Register one WasmEdge hostcall with consistent error mapping.
/// 以统一错误映射方式注册一个 WasmEdge hostcall。
macro_rules! register_wasmedge_hostcall {
    ($builder:expr, $name:literal, $args:ty, $ret:ty, $func:expr) => {
        $builder
            .with_func::<$args, $ret>($name, $func)
            .map_err(|e| ExecutionError::RuntimeError {
                message: format!("add {} function error: {}", $name, e),
            })?;
    };
}

/// Enumerate the canonical WasmEdge hostcall surface once and reuse it for
/// backend-local registration and parity metadata.
/// 以单一列表枚举标准 WasmEdge hostcall 能力面，供 backend 本地注册与对齐元数据复用。
macro_rules! for_each_wasmedge_hostcall {
    ($callback:ident, $ctx:expr) => {
        // Same file-handle ABI as Wasmi / 与 Wasmi 相同的文件句柄 ABI。
        $callback!(
            $ctx,
            "fs_list",
            (i32, i32, i32, i32, i32, i32, i32),
            i32,
            guarded!(fs_list),
            fs_list
        );
        $callback!(
            $ctx,
            "fs_stat",
            (i32, i32, i32, i32),
            i32,
            guarded!(fs_stat),
            fs_stat
        );
        $callback!(
            $ctx,
            "fs_open",
            (i32, i32, i32),
            i32,
            guarded!(fs_open),
            fs_open
        );
        $callback!(
            $ctx,
            "fs_read",
            (i32, i32, i32),
            i32,
            guarded!(fs_read),
            fs_read
        );
        $callback!(
            $ctx,
            "fs_pread",
            (i32, i32, i32, i64),
            i32,
            guarded!(fs_pread),
            fs_pread
        );
        $callback!(
            $ctx,
            "fs_seek",
            (i32, i64, i32),
            i64,
            guarded!(fs_seek),
            guarded!(fs_seek)
        );
        $callback!(
            $ctx,
            "fs_close",
            i32,
            i32,
            guarded!(fs_close),
            guarded!(fs_close)
        );
        $callback!(
            $ctx,
            "fs_write",
            (i32, i32, i32),
            i32,
            guarded!(fs_write),
            fs_write
        );
        $callback!(
            $ctx,
            "fs_abort",
            i32,
            i32,
            guarded!(fs_abort),
            guarded!(fs_abort)
        );
        $callback!(
            $ctx,
            "fs_mkdir",
            (i32, i32),
            i32,
            guarded!(fs_mkdir),
            fs_mkdir
        );
        $callback!(
            $ctx,
            "fs_remove",
            (i32, i32),
            i32,
            guarded!(fs_remove),
            fs_remove
        );
        $callback!(
            $ctx,
            "fs_move",
            (i32, i32, i32, i32),
            i32,
            guarded!(fs_move),
            fs_move
        );
        $callback!(
            $ctx,
            "time_now_ms",
            (),
            i64,
            guarded!(spear_time_now_ms),
            spear_time_now_ms
        );
        $callback!(
            $ctx,
            "wall_time_s",
            (),
            i64,
            guarded!(spear_wall_time_s),
            spear_wall_time_s
        );
        $callback!(
            $ctx,
            "random_i64",
            (),
            i64,
            guarded!(spear_random_i64),
            spear_random_i64
        );
        $callback!(
            $ctx,
            "random_bytes",
            (i32, i32),
            i32,
            guarded!(spear_random_bytes),
            spear_random_bytes
        );
        $callback!(
            $ctx,
            "log",
            (i32, i32, i32),
            i32,
            guarded!(spear_log),
            spear_log
        );
        $callback!(
            $ctx,
            "sleep_ms",
            i32,
            (),
            guarded!(spear_sleep_ms),
            spear_sleep_ms
        );
        $callback!(
            $ctx,
            "cchat_create",
            (),
            i32,
            guarded!(cchat_create),
            cchat_create
        );
        $callback!(
            $ctx,
            "cchat_write_msg",
            (i32, i32, i32, i32, i32),
            i32,
            guarded!(cchat_write_msg),
            cchat_write_msg
        );
        $callback!(
            $ctx,
            "cchat_write_json_msg",
            (i32, i32, i32, i32, i32),
            i32,
            guarded!(cchat_write_json_msg),
            cchat_write_json_msg
        );
        $callback!(
            $ctx,
            "cchat_write_fn",
            (i32, i32, i32, i32),
            i32,
            guarded!(cchat_write_fn),
            cchat_write_fn
        );
        $callback!(
            $ctx,
            "cchat_ctl",
            (i32, i32, i32, i32),
            i32,
            guarded!(cchat_ctl),
            cchat_ctl
        );
        $callback!(
            $ctx,
            "asr_create",
            (),
            i32,
            guarded!(asr_create),
            guarded!(asr_create)
        );
        $callback!(
            $ctx,
            "asr_write",
            (i32, i32, i32),
            i32,
            guarded!(asr_write),
            asr_write
        );
        $callback!(
            $ctx,
            "asr_ctl",
            (i32, i32, i32, i32),
            i32,
            guarded!(asr_ctl),
            asr_ctl
        );
        $callback!(
            $ctx,
            "asr_send",
            (i32, i32),
            i32,
            guarded!(asr_send),
            guarded!(asr_send)
        );
        $callback!(
            $ctx,
            "asr_recv",
            (i32, i32, i32),
            i32,
            guarded!(asr_recv),
            asr_recv
        );
        $callback!(
            $ctx,
            "asr_close",
            i32,
            i32,
            guarded!(asr_close),
            guarded!(asr_close)
        );
        $callback!(
            $ctx,
            "cchat_send",
            (i32, i32),
            i32,
            guarded!(cchat_send),
            cchat_send
        );
        $callback!(
            $ctx,
            "cchat_recv",
            (i32, i32, i32),
            i32,
            guarded!(cchat_recv),
            cchat_recv
        );
        $callback!(
            $ctx,
            "cchat_close",
            i32,
            i32,
            guarded!(cchat_close),
            guarded!(cchat_close)
        );
        $callback!(
            $ctx,
            "rtasr_create",
            (),
            i32,
            guarded!(rtasr_create),
            guarded!(rtasr_create)
        );
        $callback!(
            $ctx,
            "rtasr_ctl",
            (i32, i32, i32, i32),
            i32,
            guarded!(rtasr_ctl),
            guarded!(rtasr_ctl)
        );
        $callback!(
            $ctx,
            "rtasr_write",
            (i32, i32, i32),
            i32,
            guarded!(rtasr_write),
            guarded!(rtasr_write)
        );
        $callback!(
            $ctx,
            "rtasr_read",
            (i32, i32, i32),
            i32,
            guarded!(rtasr_read),
            guarded!(rtasr_read)
        );
        $callback!(
            $ctx,
            "rtasr_close",
            i32,
            i32,
            guarded!(rtasr_close),
            guarded!(rtasr_close)
        );
        $callback!(
            $ctx,
            "mic_create",
            (),
            i32,
            guarded!(mic_create),
            guarded!(mic_create)
        );
        $callback!(
            $ctx,
            "mic_ctl",
            (i32, i32, i32, i32),
            i32,
            guarded!(mic_ctl),
            guarded!(mic_ctl)
        );
        $callback!(
            $ctx,
            "mic_read",
            (i32, i32, i32),
            i32,
            guarded!(mic_read),
            guarded!(mic_read)
        );
        $callback!(
            $ctx,
            "mic_close",
            i32,
            i32,
            guarded!(mic_close),
            guarded!(mic_close)
        );
        $callback!(
            $ctx,
            "user_stream_open",
            (i32, i32),
            i32,
            guarded!(user_stream_open),
            guarded!(user_stream_open)
        );
        $callback!(
            $ctx,
            "user_stream_read",
            (i32, i32, i32),
            i32,
            guarded!(user_stream_read),
            guarded!(user_stream_read)
        );
        $callback!(
            $ctx,
            "user_stream_write",
            (i32, i32, i32),
            i32,
            guarded!(user_stream_write),
            guarded!(user_stream_write)
        );
        $callback!(
            $ctx,
            "user_stream_close",
            i32,
            i32,
            guarded!(user_stream_close),
            guarded!(user_stream_close)
        );
        $callback!(
            $ctx,
            "user_stream_ctl_open",
            (),
            i32,
            guarded!(user_stream_ctl_open),
            guarded!(user_stream_ctl_open)
        );
        $callback!(
            $ctx,
            "user_stream_ctl_read",
            (i32, i32, i32),
            i32,
            guarded!(user_stream_ctl_read),
            guarded!(user_stream_ctl_read)
        );
        $callback!(
            $ctx,
            "spear_epoll_create",
            (),
            i32,
            guarded!(spear_ep_create),
            guarded!(spear_ep_create)
        );
        $callback!(
            $ctx,
            "spear_epoll_ctl",
            (i32, i32, i32, i32),
            i32,
            guarded!(spear_ep_ctl),
            guarded!(spear_ep_ctl)
        );
        $callback!(
            $ctx,
            "spear_epoll_wait",
            (i32, i32, i32, i32),
            i32,
            guarded!(spear_ep_wait),
            guarded!(spear_ep_wait)
        );
        $callback!(
            $ctx,
            "spear_epoll_close",
            i32,
            i32,
            guarded!(spear_ep_close),
            guarded!(spear_ep_close)
        );
        $callback!(
            $ctx,
            "spear_fd_ctl",
            (i32, i32, i32, i32),
            i32,
            guarded!(spear_fd_ctl),
            guarded!(spear_fd_ctl)
        );
    };
}

macro_rules! register_default_wasmedge_hostcall_entry {
    ($builder:expr, $name:literal, $args:ty, $ret:ty, $default_func:expr, $custom_func:expr) => {
        register_wasmedge_hostcall!($builder, $name, $args, $ret, $default_func);
    };
}

macro_rules! register_custom_wasmedge_hostcall_entry {
    ($builder:expr, $name:literal, $args:ty, $ret:ty, $default_func:expr, $custom_func:expr) => {
        register_wasmedge_hostcall!($builder, $name, $args, $ret, $custom_func);
    };
}

/// Return the hostcall names explicitly registered by the WasmEdge backend.
/// 返回 WasmEdge backend 显式注册的 hostcall 名称。
#[cfg(test)]
pub(super) fn registered_hostcall_names() -> Vec<&'static str> {
    macro_rules! push_wasmedge_hostcall_name {
        ($names:expr, $name:literal, $args:ty, $ret:ty, $default_func:expr, $custom_func:expr) => {
            $names.push($name);
        };
    }

    let mut names = Vec::new();
    for_each_wasmedge_hostcall!(push_wasmedge_hostcall_name, names);
    names
}

fn get_i32_arg(input: &[WasmValue], idx: usize) -> Option<i32> {
    input.get(idx).map(|v| v.to_i32())
}

struct WasmEdgeGuestRuntime<'a> {
    instance: &'a mut Instance,
}

impl shared_host_abi::GuestMemory for WasmEdgeGuestRuntime<'_> {
    fn read(&mut self, ptr: i32, len: i32) -> Result<Vec<u8>, i32> {
        if ptr < 0 || len < 0 {
            return Err(SPEAR_ERR_INVALID_PTR);
        }
        let mem = self
            .instance
            .get_memory_ref("memory")
            .map_err(|_| SPEAR_ERR_INVALID_PTR)?;
        mem.get_data(ptr as u32, len as u32)
            .map_err(|_| SPEAR_ERR_INVALID_PTR)
    }

    fn write(&mut self, ptr: i32, data: &[u8]) -> Result<(), i32> {
        if ptr < 0 {
            return Err(SPEAR_ERR_INVALID_PTR);
        }
        let mut mem = self
            .instance
            .get_memory_mut("memory")
            .map_err(|_| SPEAR_ERR_INVALID_PTR)?;
        mem.set_data(data, ptr as u32)
            .map_err(|_| SPEAR_ERR_INVALID_PTR)
    }
}

impl shared_host_abi::GuestToolRuntime for WasmEdgeGuestRuntime<'_> {
    fn invoke_tool(
        &mut self,
        fn_offset: i32,
        args_ptr: i32,
        args_len: i32,
        out_ptr: i32,
        out_len_ptr: i32,
    ) -> Result<i32, i32> {
        call_wasm_tool_by_offset(
            self.instance,
            fn_offset,
            args_ptr,
            args_len,
            out_ptr,
            out_len_ptr,
        )
    }
}

fn choose_func_table_name(instance: &Instance) -> Option<String> {
    let names = instance.table_names()?;
    if names.is_empty() {
        return None;
    }
    if names.iter().any(|x| x == "__indirect_function_table") {
        return Some("__indirect_function_table".to_string());
    }
    if names.iter().any(|x| x == "table") {
        return Some("table".to_string());
    }
    Some(names[0].clone())
}

fn debug_call_wasm_tool_by_offset(instance: &mut Instance, fn_offset: i32) {
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }

    if fn_offset < 0 {
        debug!(
            fn_offset,
            "cchat_write_fn: skip calling tool (negative offset)"
        );
        return;
    }

    let Some(table_name) = choose_func_table_name(instance) else {
        debug!(fn_offset, "cchat_write_fn: no exported table found");
        return;
    };

    let table = match instance.get_table(&table_name) {
        Ok(t) => t,
        Err(e) => {
            debug!(fn_offset, table_name, err = %e, "cchat_write_fn: get_table failed");
            return;
        }
    };

    let idx = fn_offset as u32;
    let v = match table.get_data(idx) {
        Ok(v) => v,
        Err(e) => {
            debug!(fn_offset, table_name, err = %e, "cchat_write_fn: table.get_data failed");
            return;
        }
    };

    if v.is_null_ref() {
        debug!(fn_offset, table_name, "cchat_write_fn: funcref is null");
        return;
    }

    if v.ty() != ValType::FuncRef {
        debug!(fn_offset, table_name, ty = ?v.ty(), "cchat_write_fn: table entry is not funcref");
        return;
    }

    let raw_func_ctx = unsafe { ffi::WasmEdge_ValueGetFuncRef(v.as_raw()) };
    if raw_func_ctx.is_null() {
        debug!(
            fn_offset,
            table_name, "cchat_write_fn: WasmEdge_ValueGetFuncRef returned null"
        );
        return;
    }

    let func = std::mem::ManuallyDrop::new(unsafe { Function::from_raw(raw_func_ctx as _) });

    let ty = func.ty();
    debug!(fn_offset, table_name, ty = ?ty, "cchat_write_fn: resolved tool function type");

    let Some(ty) = ty else {
        debug!(
            fn_offset,
            table_name, "cchat_write_fn: tool function type unavailable"
        );
        return;
    };

    let param_len = ty.args_len();
    let ret_len = ty.returns_len();
    if !(param_len == 4 && ret_len == 1 && ty.args() == [ValType::I32; 4]) {
        debug!(
            fn_offset,
            table_name,
            param_len,
            ret_len,
            args = ?ty.args(),
            returns = ?ty.returns(),
            "cchat_write_fn: skip calling tool due to signature mismatch"
        );
        return;
    }

    let _ = func;
}

pub fn cchat_create(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if !input.is_empty() {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    Ok(vec![WasmValue::from_i32(host_data.cchat_create())])
}

pub fn cchat_write_msg(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 5 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let role_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let role_len = get_i32_arg(&input, 2).unwrap_or(-1);
    let content_ptr = get_i32_arg(&input, 3).unwrap_or(-1);
    let content_len = get_i32_arg(&input, 4).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_cchat_write_msg(
        host_data,
        &mut memory,
        fd,
        role_ptr,
        role_len,
        content_ptr,
        content_len,
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn cchat_write_json_msg(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 5 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let role_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let role_len = get_i32_arg(&input, 2).unwrap_or(-1);
    let content_ptr = get_i32_arg(&input, 3).unwrap_or(-1);
    let content_len = get_i32_arg(&input, 4).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_cchat_write_json_msg(
        host_data,
        &mut memory,
        fd,
        role_ptr,
        role_len,
        content_ptr,
        content_len,
        SPEAR_ERR_INVALID_JSON,
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn cchat_write_fn(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let fn_offset = get_i32_arg(&input, 1).unwrap_or(-1);
    let fn_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let fn_len = get_i32_arg(&input, 3).unwrap_or(-1);

    debug!(fd, fn_offset, fn_len, "cchat_write_fn: register tool");
    debug_call_wasm_tool_by_offset(instance, fn_offset);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc =
        shared_host_abi::host_cchat_write_fn(host_data, &mut memory, fd, fn_offset, fn_ptr, fn_len);
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn cchat_ctl(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let cmd = get_i32_arg(&input, 1).unwrap_or(SPEAR_ERR_INVALID_CMD);
    let arg_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let arg_len_ptr = get_i32_arg(&input, 3).unwrap_or(-1);

    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_cchat_ctl(
        host_data,
        &mut memory,
        fd,
        cmd,
        arg_ptr,
        arg_len_ptr,
        SPEAR_ERR_INVALID_CMD,
        SPEAR_ERR_INTERNAL,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

/// Shared file-ASR marshalling for the native runtime.
/// 原生运行时使用共享的文件 ASR 参数封送。
pub fn asr_ctl(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(-libc::EINVAL)]);
    }
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_asr_ctl(
        host,
        &mut memory,
        input[0].to_i32(),
        input[1].to_i32(),
        input[2].to_i32(),
        input[3].to_i32(),
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn asr_create(
    host: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    _input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    Ok(vec![WasmValue::from_i32(host.asr_create())])
}

pub fn asr_send(
    host: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if input.len() == 2 {
        host.asr_send(input[0].to_i32(), input[1].to_i32())
            .unwrap_or_else(|e| e)
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

// Thin memory adapters; validation lives in the shared layer / 内存薄适配，校验位于共享层
pub fn fs_list(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 7 {
        shared_file_abi::list(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
            args[2].to_i32(),
            args[3].to_i32(),
            args[4].to_i32(),
            args[5].to_i32(),
            args[6].to_i32(),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_stat(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 4 {
        shared_file_abi::stat(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
            args[2].to_i32(),
            args[3].to_i32(),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_open(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 3 {
        shared_file_abi::open(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
            args[2].to_i32(),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_read(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 3 {
        shared_file_abi::read(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
            args[2].to_i32(),
            None,
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_pread(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 4 {
        shared_file_abi::read(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
            args[2].to_i32(),
            Some(args[3].to_i64()),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_seek(
    host: &mut DefaultHostApi,
    _: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 3 {
        host.fs_seek(args[0].to_i32(), args[1].to_i64(), args[2].to_i32())
            .unwrap_or_else(|e| e as i64)
    } else {
        -libc::EINVAL as i64
    };
    Ok(vec![WasmValue::from_i64(rc)])
}

pub fn fs_close(
    host: &mut DefaultHostApi,
    _: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    Ok(vec![WasmValue::from_i32(if args.len() == 1 {
        host.fs_close(args[0].to_i32())
    } else {
        -libc::EINVAL
    })])
}

pub fn fs_abort(
    host: &mut DefaultHostApi,
    _: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    Ok(vec![WasmValue::from_i32(if args.len() == 1 {
        host.fs_abort(args[0].to_i32())
    } else {
        -libc::EINVAL
    })])
}

pub fn fs_write(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 3 {
        shared_file_abi::write(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
            args[2].to_i32(),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_mkdir(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 2 {
        shared_file_abi::mkdir(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_remove(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 2 {
        shared_file_abi::remove(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn fs_move(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _: &mut CallingFrame,
    args: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = if args.len() == 4 {
        shared_file_abi::move_entry(
            host,
            &mut WasmEdgeGuestRuntime { instance },
            args[0].to_i32(),
            args[1].to_i32(),
            args[2].to_i32(),
            args[3].to_i32(),
        )
    } else {
        -libc::EINVAL
    };
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn asr_write(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(-libc::EINVAL)]);
    }
    let mut memory = WasmEdgeGuestRuntime { instance };
    Ok(vec![WasmValue::from_i32(shared_host_abi::host_asr_write(
        host,
        &mut memory,
        input[0].to_i32(),
        input[1].to_i32(),
        input[2].to_i32(),
    ))])
}

pub fn asr_recv(
    host: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(-libc::EINVAL)]);
    }
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_asr_recv(
        host,
        &mut memory,
        input[0].to_i32(),
        input[1].to_i32(),
        input[2].to_i32(),
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn asr_close(
    host: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let rc = input
        .first()
        .map(|fd| host.asr_close(fd.to_i32()))
        .unwrap_or(-libc::EINVAL);
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn cchat_send(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 2 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let flags = get_i32_arg(&input, 1).unwrap_or(0);

    let mut runtime = WasmEdgeGuestRuntime { instance };
    match shared_host_abi::host_cchat_send(
        host_data,
        &mut runtime,
        fd,
        flags,
        SPEAR_ERR_INTERNAL,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    ) {
        Ok(resp_fd) => Ok(vec![WasmValue::from_i32(resp_fd)]),
        Err(error) => Ok(vec![WasmValue::from_i32(error)]),
    }
}

fn call_wasm_tool_by_offset(
    instance: &Instance,
    fn_offset: i32,
    args_ptr: i32,
    args_len: i32,
    out_ptr: i32,
    out_len_ptr: i32,
) -> Result<i32, i32> {
    let Some(table_name) = choose_func_table_name(instance) else {
        return Err(SPEAR_ERR_INTERNAL);
    };

    let table = instance
        .get_table(&table_name)
        .map_err(|_| SPEAR_ERR_INTERNAL)?;
    let func_ref = table
        .get_data(fn_offset as u32)
        .map_err(|_| SPEAR_ERR_INTERNAL)?;
    if func_ref.is_null_ref() {
        return Err(SPEAR_ERR_INTERNAL);
    }
    if func_ref.ty() != ValType::FuncRef {
        return Err(SPEAR_ERR_INTERNAL);
    }

    let func_ref_ctx = unsafe { ffi::WasmEdge_ValueGetFuncRef(func_ref.as_raw()) };
    if func_ref_ctx.is_null() {
        return Err(SPEAR_ERR_INTERNAL);
    }

    let mut func =
        std::mem::ManuallyDrop::new(unsafe { Function::from_raw(func_ref_ctx as *mut _) });

    let ty = func.ty();
    let Some(ty) = ty else {
        return Err(SPEAR_ERR_INTERNAL);
    };
    let params = ty.args();
    let rets = ty.returns();
    if params.len() != 4
        || rets.len() != 1
        || params[0] != ValType::I32
        || params[1] != ValType::I32
        || params[2] != ValType::I32
        || params[3] != ValType::I32
        || rets[0] != ValType::I32
    {
        return Err(SPEAR_ERR_INTERNAL);
    }

    let mut executor = Executor::create(None, None).map_err(|_| SPEAR_ERR_INTERNAL)?;
    let args = [
        WasmValue::from_i32(args_ptr),
        WasmValue::from_i32(args_len),
        WasmValue::from_i32(out_ptr),
        WasmValue::from_i32(out_len_ptr),
    ];
    let returns = executor
        .call_func(&mut func, args)
        .map_err(|_| SPEAR_ERR_INTERNAL)?;
    Ok(returns
        .first()
        .map(|v| v.to_i32())
        .unwrap_or(SPEAR_ERR_INTERNAL))
}

pub fn cchat_recv(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let response_fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let out_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let out_len_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let wrote = shared_host_abi::host_cchat_recv(
        host_data,
        &mut memory,
        response_fd,
        out_ptr,
        out_len_ptr,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(wrote)])
}

pub fn cchat_close(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 1 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    Ok(vec![WasmValue::from_i32(host_data.cchat_close(fd))])
}

pub fn rtasr_create(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if !input.is_empty() {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    Ok(vec![WasmValue::from_i32(host_data.rtasr_create())])
}

pub fn rtasr_ctl(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let cmd = get_i32_arg(&input, 1).unwrap_or(SPEAR_ERR_INVALID_CMD);
    let arg_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let arg_len_ptr = get_i32_arg(&input, 3).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_rtasr_ctl(
        host_data,
        &mut memory,
        fd,
        cmd,
        arg_ptr,
        arg_len_ptr,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn rtasr_write(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let buf_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let buf_len = get_i32_arg(&input, 2).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_rtasr_write(host_data, &mut memory, fd, buf_ptr, buf_len);
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn rtasr_read(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let out_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let out_len_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let wrote = shared_host_abi::host_rtasr_read(
        host_data,
        &mut memory,
        fd,
        out_ptr,
        out_len_ptr,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(wrote)])
}

pub fn rtasr_close(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 1 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    Ok(vec![WasmValue::from_i32(host_data.rtasr_close(fd))])
}

pub fn mic_create(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if !input.is_empty() {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    Ok(vec![WasmValue::from_i32(host_data.mic_create())])
}

pub fn mic_ctl(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let cmd = get_i32_arg(&input, 1).unwrap_or(SPEAR_ERR_INVALID_CMD);
    let arg_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let arg_len_ptr = get_i32_arg(&input, 3).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_mic_ctl(
        host_data,
        &mut memory,
        fd,
        cmd,
        arg_ptr,
        arg_len_ptr,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn mic_read(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let out_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let out_len_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let wrote = shared_host_abi::host_mic_read(
        host_data,
        &mut memory,
        fd,
        out_ptr,
        out_len_ptr,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(wrote)])
}

pub fn mic_close(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 1 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    Ok(vec![WasmValue::from_i32(host_data.mic_close(fd))])
}

pub fn user_stream_open(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 2 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let stream_id = get_i32_arg(&input, 0).unwrap_or(0);
    let direction = get_i32_arg(&input, 1).unwrap_or(0);
    Ok(vec![WasmValue::from_i32(
        host_data.user_stream_open(stream_id, direction),
    )])
}

pub fn user_stream_read(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let out_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let out_len_ptr = get_i32_arg(&input, 2).unwrap_or(-1);

    let mut memory = WasmEdgeGuestRuntime { instance };
    let wrote = shared_host_abi::host_user_stream_read(
        host_data,
        &mut memory,
        fd,
        out_ptr,
        out_len_ptr,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(wrote)])
}

pub fn user_stream_write(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let buf_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let buf_len = get_i32_arg(&input, 2).unwrap_or(-1);

    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_user_stream_write(host_data, &mut memory, fd, buf_ptr, buf_len);
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn user_stream_close(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 1 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    Ok(vec![WasmValue::from_i32(host_data.user_stream_close(fd))])
}

pub fn user_stream_ctl_open(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if !input.is_empty() {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    Ok(vec![WasmValue::from_i32(host_data.user_stream_ctl_open())])
}

pub fn user_stream_ctl_read(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let out_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let out_len_ptr = get_i32_arg(&input, 2).unwrap_or(-1);

    let mut memory = WasmEdgeGuestRuntime { instance };
    let wrote = shared_host_abi::host_user_stream_ctl_read(
        host_data,
        &mut memory,
        fd,
        out_ptr,
        out_len_ptr,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(wrote)])
}

pub fn spear_ep_create(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if !input.is_empty() {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    Ok(vec![WasmValue::from_i32(host_data.spear_ep_create())])
}

pub fn spear_ep_ctl(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let epfd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let op = get_i32_arg(&input, 1).unwrap_or(SPEAR_ERR_INVALID_CMD);
    let fd = get_i32_arg(&input, 2).unwrap_or(SPEAR_ERR_INVALID_FD);
    let events = get_i32_arg(&input, 3).unwrap_or(0);
    Ok(vec![WasmValue::from_i32(
        host_data.spear_ep_ctl(epfd, op, fd, events),
    )])
}

pub fn spear_ep_wait(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let epfd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let out_ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let out_len_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let timeout_ms = get_i32_arg(&input, 3).unwrap_or(0);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let wrote = shared_host_abi::host_spear_epoll_wait(
        host_data,
        &mut memory,
        epfd,
        out_ptr,
        out_len_ptr,
        timeout_ms,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(wrote)])
}

pub fn spear_ep_close(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 1 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let epfd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    Ok(vec![WasmValue::from_i32(host_data.spear_ep_close(epfd))])
}

pub fn spear_fd_ctl(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 4 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let fd = get_i32_arg(&input, 0).unwrap_or(SPEAR_ERR_INVALID_FD);
    let cmd = get_i32_arg(&input, 1).unwrap_or(SPEAR_ERR_INVALID_CMD);
    let arg_ptr = get_i32_arg(&input, 2).unwrap_or(-1);
    let arg_len_ptr = get_i32_arg(&input, 3).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_spear_fd_ctl(
        host_data,
        &mut memory,
        fd,
        cmd,
        arg_ptr,
        arg_len_ptr,
        SPEAR_ERR_INVALID_CMD,
        SPEAR_ERR_INVALID_PTR,
        SPEAR_ERR_BUFFER_TOO_SMALL,
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn spear_time_now_ms(
    host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    _input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let v = shared_host_abi::host_time_now_ms(host_data);
    Ok(vec![WasmValue::from_i64(v)])
}

pub fn spear_wall_time_s(
    _host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    _input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let v = shared_host_abi::host_wall_time_s();
    Ok(vec![WasmValue::from_i64(v)])
}

pub fn spear_sleep_ms(
    _host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 1 {
        return Err(CoreError::Common(
            wasmedge_sdk::error::CoreCommonError::UserDefError,
        ));
    }
    shared_host_abi::host_sleep_ms(_host_data, input[0].to_i32())
        .map_err(|_| CoreError::Common(wasmedge_sdk::error::CoreCommonError::UserDefError))?;
    Ok(vec![])
}

pub fn spear_random_i64(
    _host_data: &mut DefaultHostApi,
    _instance: &mut Instance,
    _frame: &mut CallingFrame,
    _input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    let acc = shared_host_abi::host_random_i64();
    Ok(vec![WasmValue::from_i64(acc)])
}

/// Fill one guest buffer with host-generated random bytes.
/// 用宿主生成的随机字节填充一段 guest 缓冲区。
pub fn spear_random_bytes(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 2 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }

    let out_ptr = get_i32_arg(&input, 0).unwrap_or(-1);
    let len = get_i32_arg(&input, 1).unwrap_or(-1);
    let mut memory = WasmEdgeGuestRuntime { instance };
    let rc = shared_host_abi::host_random_bytes(
        host_data,
        &mut memory,
        out_ptr,
        len,
        SPEAR_ERR_INVALID_ARG,
    );
    Ok(vec![WasmValue::from_i32(rc)])
}

pub fn spear_log(
    host_data: &mut DefaultHostApi,
    instance: &mut Instance,
    _frame: &mut CallingFrame,
    input: Vec<WasmValue>,
) -> Result<Vec<WasmValue>, CoreError> {
    if input.len() != 3 {
        return Ok(vec![WasmValue::from_i32(SPEAR_ERR_INTERNAL)]);
    }
    let level = get_i32_arg(&input, 0).unwrap_or(2);
    let ptr = get_i32_arg(&input, 1).unwrap_or(-1);
    let len = get_i32_arg(&input, 2).unwrap_or(-1);

    let mut memory = WasmEdgeGuestRuntime { instance };
    match shared_host_abi::host_log(host_data, &mut memory, level, ptr, len) {
        Ok(status) => Ok(vec![WasmValue::from_i32(status)]),
        Err(error_code) => Ok(vec![WasmValue::from_i32(error_code)]),
    }
}

pub fn build_spear_import() -> Result<ImportObject<DefaultHostApi>, ExecutionError> {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: std::collections::HashMap::new(),
        global_environment: std::collections::HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });
    let mut builder =
        ImportObjectBuilder::new("spear", api).map_err(|e| ExecutionError::RuntimeError {
            message: format!("create import builder error: {}", e),
        })?;

    for_each_wasmedge_hostcall!(register_default_wasmedge_hostcall_entry, builder);

    let import = builder.build();
    Ok(import)
}

pub(crate) fn build_spear_import_with_api_and_scope(
    runtime_config: RuntimeConfig,
    task_id: String,
    mcp_task_policy: std::sync::Arc<McpTaskPolicy>,
    instance_id: String,
    archive_writer: Option<
        std::sync::Arc<dyn crate::spearlet::execution::archive::ExecutionArchiveWriter>,
    >,
    execution_scope: HostExecutionScopeHandle,
) -> Result<ImportObject<DefaultHostApi>, ExecutionError> {
    let mut api = DefaultHostApi::new(runtime_config)
        .with_task_policy(task_id, mcp_task_policy)
        .with_instance_id(instance_id)
        .with_execution_scope(execution_scope);
    if let Some(archive_writer) = archive_writer {
        api = api.with_archive_writer(archive_writer);
    }
    build_spear_import_from_host(api)
}

/// Register imports using a host whose lifecycle is owned by the VM worker.
/// 使用由 VM worker 管理生命周期的 host 注册导入函数。
pub(crate) fn build_spear_import_from_host(
    api: DefaultHostApi,
) -> Result<ImportObject<DefaultHostApi>, ExecutionError> {
    let mut builder =
        ImportObjectBuilder::new("spear", api).map_err(|e| ExecutionError::RuntimeError {
            message: format!("create import builder error: {}", e),
        })?;

    for_each_wasmedge_hostcall!(register_custom_wasmedge_hostcall_entry, builder);

    let import = builder.build();
    Ok(import)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spearlet::execution::host_api::create_host_execution_scope_handle;

    #[cfg(feature = "wasmedge")]
    #[test]
    fn test_call_cchat_write_fn() {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("spear_next=debug"));
            let _ = tracing_subscriber::fmt()
                .with_env_filter(env_filter)
                .with_test_writer()
                .try_init();
        });

        use std::collections::HashMap;
        use wasmedge_sdk::config::{CommonConfigOptions, ConfigBuilder};
        use wasmedge_sdk::wasi::WasiModule;
        use wasmedge_sdk::{params, vm::SyncInst, wat2wasm, Module, Store, Vm};

        let wat = r#"(module
            (type $create_t (func (result i32)))
            (type $write_fn_t (func (param i32 i32 i32 i32) (result i32)))
            (import "spear" "cchat_create" (func $cchat_create (type $create_t)))
            (import "spear" "cchat_write_fn" (func $cchat_write_fn (type $write_fn_t)))

            (import "wasi_snapshot_preview1" "fd_write" (func $fd_write (param i32 i32 i32 i32) (result i32)))

            (memory (export "memory") 1)
            (data (i32.const 0) "{}")
            (data (i32.const 32) "tool_called\n")

            (table (export "table") 1 funcref)

            (func $tool (param i32 i32 i32 i32) (result i32)
                (i32.store (i32.const 64) (i32.const 32))
                (i32.store (i32.const 68) (i32.const 12))
                (drop (call $fd_write (i32.const 1) (i32.const 64) (i32.const 1) (i32.const 72)))
                i32.const 0
            )
            (elem (i32.const 0) $tool)

            (func (export "run") (result i32)
                (local $fd i32)
                (local.set $fd (call $cchat_create))
                (call $cchat_write_fn
                    (local.get $fd)
                    (i32.const 0)
                    (i32.const 0)
                    (i32.const 2)
                )
            )
        )"#;

        let bytes = wat2wasm(wat.as_bytes()).unwrap();
        let c = ConfigBuilder::new(CommonConfigOptions::default())
            .build()
            .unwrap();
        let mut imports: HashMap<String, &mut dyn SyncInst> = HashMap::new();
        let mut wasi_module = WasiModule::create(None, None, None).unwrap();
        imports.insert(wasi_module.name().to_string(), wasi_module.as_mut());

        let spear_import = build_spear_import().unwrap();
        let spear_static = Box::leak(Box::new(spear_import));
        imports.insert("spear".to_string(), spear_static);

        let store = Store::new(Some(&c), imports).unwrap();
        let mut vm = Vm::new(store);
        let module = Module::from_bytes(None, bytes).unwrap();
        vm.register_module(None, module).unwrap();

        let out = vm.run_func(None, "run", params!()).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].to_i32(), 0);
    }

    #[cfg(feature = "wasmedge")]
    #[test]
    fn test_call_log_and_buffer() {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("spear_next=debug"));
            let _ = tracing_subscriber::fmt()
                .with_env_filter(env_filter)
                .with_test_writer()
                .try_init();
        });

        use crate::spearlet::execution::host_api::{
            clear_wasm_logs_by_execution, get_wasm_logs_by_execution,
        };
        use std::collections::HashMap;
        use std::sync::Arc;
        use wasmedge_sdk::config::{CommonConfigOptions, ConfigBuilder};
        use wasmedge_sdk::wasi::WasiModule;
        use wasmedge_sdk::{params, vm::SyncInst, wat2wasm, Module, Store, Vm};

        let instance_id = "inst-test-log".to_string();
        let task_id = "task-test-log".to_string();
        let execution_id = "exec-test-log".to_string();
        clear_wasm_logs_by_execution(&execution_id);

        let wat = r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "hello")

            (func (export "run") (result i32)
                (call $log (i32.const 2) (i32.const 0) (i32.const 5))
            )
        )"#;

        let bytes = wat2wasm(wat.as_bytes()).unwrap();
        let c = ConfigBuilder::new(CommonConfigOptions::default())
            .build()
            .unwrap();
        let mut imports: HashMap<String, &mut dyn SyncInst> = HashMap::new();
        let mut wasi_module = WasiModule::create(None, None, None).unwrap();
        imports.insert(wasi_module.name().to_string(), wasi_module.as_mut());

        let runtime_config = RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: std::collections::HashMap::new(),
            global_environment: std::collections::HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: ResourcePoolConfig::default(),
        };
        let execution_scope = create_host_execution_scope_handle();
        let spear_import = build_spear_import_with_api_and_scope(
            runtime_config,
            task_id,
            Arc::new(McpTaskPolicy::default()),
            instance_id.clone(),
            None,
            execution_scope.clone(),
        )
        .unwrap();
        let spear_static = Box::leak(Box::new(spear_import));
        imports.insert("spear".to_string(), spear_static);

        let store = Store::new(Some(&c), imports).unwrap();
        let mut vm = Vm::new(store);
        let module = Module::from_bytes(None, bytes).unwrap();
        vm.register_module(None, module).unwrap();

        execution_scope.write().execution_id = Some(execution_id.clone());
        let out = vm.run_func(None, "run", params!()).unwrap();
        execution_scope.write().execution_id = None;
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].to_i32(), 0);

        let logs = get_wasm_logs_by_execution(&execution_id, None, 10);
        assert!(logs.iter().any(|e| e.message.contains("hello")));
    }
}
