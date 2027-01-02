//! Shared host ABI semantics used by multiple WASM backends.
//! 多个 WASM backend 复用的共享 host ABI 语义层。

use crate::spearlet::execution::host_api::errno::SPEAR_EINVAL;
use crate::spearlet::execution::host_api::termination::TerminationScope;
use crate::spearlet::execution::host_api::{DefaultHostApi, SpearHostApi};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(feature = "wasmedge")]
use crate::spearlet::execution::host_api::errno::SPEAR_OK;

#[cfg(feature = "wasmedge")]
const SHARED_OK: i32 = SPEAR_OK;
#[cfg(feature = "wasmi")]
const SHARED_OK: i32 = 0;

/// Maximum number of bytes accepted by the `spear.log` hostcall.
/// `spear.log` hostcall 可接受的最大字节数。
pub(crate) const SPEAR_LOG_MAX_BYTES: i32 = 16 * 1024;

/// Read guest memory in a backend-agnostic way.
/// 以 backend 无关的方式读取 guest memory。
pub(crate) trait GuestMemory {
    /// Read one guest byte range and return backend-specific errno on failure.
    /// 读取一段 guest 内存，失败时返回 backend 对应的 errno。
    fn read(&mut self, ptr: i32, len: i32) -> Result<Vec<u8>, i32>;

    /// Write one guest byte range and return backend-specific errno on failure.
    /// 写入一段 guest 内存，失败时返回 backend 对应的 errno。
    fn write(&mut self, ptr: i32, data: &[u8]) -> Result<(), i32>;
}

/// Bound guest allocations before copying file audio or options.
/// 拷贝文件音频和选项前，先限制 guest 分配大小。
pub(crate) fn host_asr_write<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    audio_ptr: i32,
    audio_len: i32,
) -> i32 {
    if audio_len < 0 || audio_len as usize > crate::spearlet::execution::ai::audio::MAX_AUDIO_BYTES
    {
        return -SPEAR_EINVAL;
    }
    match memory.read(audio_ptr, audio_len) {
        Ok(bytes) => host.asr_write(fd, &bytes),
        Err(error) => error,
    }
}

/// Options are bounded before copying; the control command is domain-specific.
/// 复制前限制选项大小，控制命令仅处理领域配置。
pub(crate) fn host_asr_ctl<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    cmd: i32,
    ptr: i32,
    len_ptr: i32,
) -> i32 {
    let len = match guest_read_u32(memory, len_ptr) {
        Ok(len) if len > 0 && len <= 4096 => len as i32,
        Ok(_) => return -SPEAR_EINVAL,
        Err(error) => return error,
    };
    match memory.read(ptr, len) {
        Ok(bytes) => host.asr_ctl(fd, cmd, &bytes),
        Err(error) => error,
    }
}

/// Read a cached result; resizing the guest buffer never repeats the paid request.
/// 读取缓存结果，guest 缓冲区扩容不会重复付费请求。
pub(crate) fn host_asr_recv<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
) -> i32 {
    match host.asr_recv(fd) {
        Ok(bytes) => guest_write_with_len(
            memory,
            out_ptr,
            out_len_ptr,
            &bytes,
            -libc::EFAULT,
            -libc::ENOSPC,
        ),
        Err(error) => error,
    }
}

/// Invoke one guest tool callback using the backend-specific indirect-call bridge.
/// 使用 backend 专属的间接调用桥执行一次 guest tool callback。
pub(crate) trait GuestToolRuntime: GuestMemory {
    /// Call one guest tool with the canonical `(args_ptr, args_len, out_ptr, out_len_ptr) -> i32`
    /// ABI and return its status code.
    /// 按标准 `(args_ptr, args_len, out_ptr, out_len_ptr) -> i32` ABI 调用一个 guest tool，
    /// 并返回其状态码。
    fn invoke_tool(
        &mut self,
        fn_offset: i32,
        args_ptr: i32,
        args_len: i32,
        out_ptr: i32,
        out_len_ptr: i32,
    ) -> Result<i32, i32>;
}

/// Shared config required by the guest tool arena bridge.
/// guest tool arena bridge 需要的共享配置。
#[derive(Debug, Clone, Copy)]
struct GuestToolArenaConfig {
    /// Arena base pointer in guest memory. / guest memory 中 arena 的起始地址。
    arena_ptr: i32,
    /// Arena total byte length. / arena 的总字节长度。
    arena_len: i32,
    /// Maximum tool output bytes allowed by the host. / host 允许的最大工具输出字节数。
    max_tool_output_bytes: usize,
}

/// Read one little-endian `u32` from guest memory.
/// 从 guest memory 读取一个小端 `u32`。
pub(crate) fn guest_read_u32<M: GuestMemory>(memory: &mut M, ptr: i32) -> Result<u32, i32> {
    let bytes = memory.read(ptr, 4)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Write one little-endian `u32` into guest memory.
/// 将一个小端 `u32` 写入 guest memory。
pub(crate) fn guest_write_u32<M: GuestMemory>(
    memory: &mut M,
    ptr: i32,
    value: u32,
) -> Result<(), i32> {
    memory.write(ptr, &value.to_le_bytes())
}

/// Write a payload into guest memory using the common `out_ptr/out_len_ptr` contract.
/// 按通用的 `out_ptr/out_len_ptr` 协议向 guest memory 写入 payload。
pub(crate) fn guest_write_with_len<M: GuestMemory>(
    memory: &mut M,
    out_ptr: i32,
    out_len_ptr: i32,
    payload: &[u8],
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    let max_len = match guest_read_u32(memory, out_len_ptr) {
        Ok(value) => value as usize,
        Err(error) => return error,
    };
    let need = payload.len();
    if max_len < need {
        let _ = guest_write_u32(memory, out_len_ptr, need as u32);
        return buffer_too_small_errno;
    }
    if memory.write(out_ptr, payload).is_err() {
        return invalid_ptr_errno;
    }
    if guest_write_u32(memory, out_len_ptr, need as u32).is_err() {
        return invalid_ptr_errno;
    }
    need as i32
}

/// Read one guest UTF-8 string using the runtime's lossy decoding policy.
/// 按运行时当前的宽松解码策略读取一段 guest UTF-8 字符串。
pub(crate) fn guest_read_string<M: GuestMemory>(
    memory: &mut M,
    ptr: i32,
    len: i32,
) -> Result<String, i32> {
    let bytes = memory.read(ptr, len)?;
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

/// Read one JSON payload from guest memory.
/// 从 guest memory 读取一个 JSON payload。
pub(crate) fn guest_read_json_value<M: GuestMemory>(
    memory: &mut M,
    ptr: i32,
    len: i32,
    invalid_json_errno: i32,
) -> Result<serde_json::Value, i32> {
    let bytes = memory.read(ptr, len)?;
    serde_json::from_slice(&bytes).map_err(|_| invalid_json_errno)
}

/// Format the current termination request into a user-facing message.
/// 将当前终止请求格式化为用户可见消息。
pub(crate) fn termination_message(host_api: &DefaultHostApi) -> Option<String> {
    host_api.read_wasm_termination_request().map(|snapshot| {
        match (snapshot.scope, snapshot.message.as_deref()) {
            (TerminationScope::Execution, Some(message)) => {
                format!("Terminate execution: {}", message)
            }
            (TerminationScope::Instance, Some(message)) => {
                format!("Destroy instance: {}", message)
            }
            (TerminationScope::Execution, None) => "Terminate execution".to_string(),
            (TerminationScope::Instance, None) => "Destroy instance".to_string(),
        }
    })
}

/// Return the current wall clock in milliseconds.
/// 返回当前毫秒级墙钟时间。
pub(crate) fn host_time_now_ms(host_api: &DefaultHostApi) -> i64 {
    host_api.time_now_ms() as i64
}

/// Return the current wall clock in seconds.
/// 返回当前秒级墙钟时间。
pub(crate) fn host_wall_time_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Return one random signed 64-bit integer.
/// 返回一个随机的 64 位有符号整数。
pub(crate) fn host_random_i64() -> i64 {
    rand::random::<i64>()
}

/// Fill one guest buffer with random bytes produced by the host API.
/// 使用宿主 API 生成的随机字节填充一段 guest 缓冲区。
pub(crate) fn host_random_bytes<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    out_ptr: i32,
    len: i32,
    invalid_arg_errno: i32,
) -> i32 {
    if len < 0 {
        return invalid_arg_errno;
    }
    let bytes = host_api.random_bytes(len as usize);
    match memory.write(out_ptr, &bytes) {
        Ok(()) => SHARED_OK,
        Err(error) => error,
    }
}

/// Sleep in short slices so the runtime can observe termination requests.
/// 以短分片 sleep，便于运行时观察终止请求。
pub(crate) fn host_sleep_ms(host_api: &DefaultHostApi, ms: i32) -> Result<(), String> {
    let total_ms = u64::try_from(ms.max(0)).unwrap_or(0);
    let mut slept_ms = 0_u64;
    while slept_ms < total_ms {
        if let Some(message) = termination_message(host_api) {
            host_api.wasm_log_write("warn", &message);
            return Err(message);
        }
        let next = (total_ms - slept_ms).min(10);
        std::thread::sleep(Duration::from_millis(next));
        slept_ms += next;
    }
    Ok(())
}

/// Decode one `spear.log` call from guest memory and write it through the host API.
/// 从 guest memory 解码一次 `spear.log` 调用并写入 host API。
pub(crate) fn host_log<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    level: i32,
    ptr: i32,
    len: i32,
) -> Result<i32, i32> {
    if !(0..=SPEAR_LOG_MAX_BYTES).contains(&len) {
        return Ok(-SPEAR_EINVAL);
    }

    let bytes = memory.read(ptr, len)?;
    let message = String::from_utf8_lossy(&bytes).to_string();
    host_api.wasm_log_write(log_level_name(level), &message);
    Ok(0)
}

/// Execute `user_stream_read` and copy the returned payload into guest memory.
/// 执行 `user_stream_read` 并将结果 payload 拷贝回 guest memory。
pub(crate) fn host_user_stream_read<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    let payload = match host_api.user_stream_read(fd) {
        Ok(bytes) => bytes,
        Err(error) => return error,
    };
    guest_write_with_len(
        memory,
        out_ptr,
        out_len_ptr,
        &payload,
        invalid_ptr_errno,
        buffer_too_small_errno,
    )
}

/// Read bytes from guest memory and pass them into `user_stream_write`.
/// 从 guest memory 读取字节并传给 `user_stream_write`。
pub(crate) fn host_user_stream_write<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    buf_ptr: i32,
    buf_len: i32,
) -> i32 {
    let bytes = match memory.read(buf_ptr, buf_len) {
        Ok(bytes) => bytes,
        Err(error) => return error,
    };
    host_api.user_stream_write(fd, &bytes)
}

/// Execute `user_stream_ctl_read` and copy the returned payload into guest memory.
/// 执行 `user_stream_ctl_read` 并将返回 payload 拷贝回 guest memory。
pub(crate) fn host_user_stream_ctl_read<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    let payload = match host_api.user_stream_ctl_read(fd) {
        Ok(bytes) => bytes,
        Err(error) => return error,
    };
    guest_write_with_len(
        memory,
        out_ptr,
        out_len_ptr,
        &payload,
        invalid_ptr_errno,
        buffer_too_small_errno,
    )
}

/// Append one chat message whose role and content come from guest memory.
/// 追加一条 role/content 来自 guest memory 的 chat message。
pub(crate) fn host_cchat_write_msg<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    role_ptr: i32,
    role_len: i32,
    content_ptr: i32,
    content_len: i32,
) -> i32 {
    let role = match guest_read_string(memory, role_ptr, role_len) {
        Ok(value) => value,
        Err(error) => return error,
    };
    let content = match guest_read_string(memory, content_ptr, content_len) {
        Ok(value) => value,
        Err(error) => return error,
    };
    host_api.cchat_write_msg(fd, role, content)
}

/// Append one chat message whose content JSON comes from guest memory.
/// 追加一条 content JSON 来自 guest memory 的 chat message。
pub(crate) fn host_cchat_write_json_msg<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    role_ptr: i32,
    role_len: i32,
    content_ptr: i32,
    content_len: i32,
    invalid_json_errno: i32,
) -> i32 {
    let role = match guest_read_string(memory, role_ptr, role_len) {
        Ok(value) => value,
        Err(error) => return error,
    };
    let content = match guest_read_json_value(memory, content_ptr, content_len, invalid_json_errno)
    {
        Ok(value) => value,
        Err(error) => return error,
    };
    host_api.cchat_write_json_msg(fd, role, content)
}

/// Register one chat tool definition whose JSON comes from guest memory.
/// 注册一个 JSON 定义来自 guest memory 的 chat tool。
pub(crate) fn host_cchat_write_fn<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    fn_offset: i32,
    fn_ptr: i32,
    fn_len: i32,
) -> i32 {
    let fn_json = match guest_read_string(memory, fn_ptr, fn_len) {
        Ok(value) => value,
        Err(error) => return error,
    };
    host_api.cchat_write_fn(fd, fn_offset, fn_json)
}

/// Execute one `cchat_ctl` command using the shared memory bridge.
/// 使用共享 memory bridge 执行一次 `cchat_ctl` 命令。
pub(crate) fn host_cchat_ctl<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    cmd: i32,
    arg_ptr: i32,
    arg_len_ptr: i32,
    invalid_cmd_errno: i32,
    invalid_json_errno: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    match cmd {
        1 => {
            let arg_len = match guest_read_u32(memory, arg_len_ptr) {
                Ok(value) => value as i32,
                Err(error) => return error,
            };
            let value = match guest_read_json_value(memory, arg_ptr, arg_len, invalid_json_errno) {
                Ok(value) => value,
                Err(error) => return error,
            };
            let key = value
                .get("key")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            let param_value = value
                .get("value")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            if key.is_empty() {
                return invalid_json_errno;
            }
            host_api.cchat_ctl_set_param(fd, key.to_string(), param_value)
        }
        2 => {
            let payload = match host_api.cchat_ctl_get_metrics(fd) {
                Ok(payload) => payload,
                Err(error) => return error,
            };
            guest_write_with_len(
                memory,
                arg_ptr,
                arg_len_ptr,
                &payload,
                invalid_ptr_errno,
                buffer_too_small_errno,
            )
        }
        3 => {
            let payload = match host_api.cchat_ctl_get_available_mcp_servers(fd) {
                Ok(payload) => payload,
                Err(error) => return error,
            };
            guest_write_with_len(
                memory,
                arg_ptr,
                arg_len_ptr,
                &payload,
                invalid_ptr_errno,
                buffer_too_small_errno,
            )
        }
        _ => invalid_cmd_errno,
    }
}

/// Execute one `cchat_recv` and copy the response payload into guest memory.
/// 执行一次 `cchat_recv` 并将响应 payload 拷回 guest memory。
pub(crate) fn host_cchat_recv<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    response_fd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    let payload = match host_api.cchat_recv(response_fd) {
        Ok(payload) => payload,
        Err(error) => return error,
    };
    guest_write_with_len(
        memory,
        out_ptr,
        out_len_ptr,
        &payload,
        invalid_ptr_errno,
        buffer_too_small_errno,
    )
}

/// Read an optional payload described by the shared `arg_ptr/arg_len_ptr` contract.
/// 按共享的 `arg_ptr/arg_len_ptr` 协议读取一个可选输入 payload。
fn guest_read_optional_payload<M: GuestMemory>(
    memory: &mut M,
    arg_ptr: i32,
    arg_len_ptr: i32,
) -> Result<Option<Vec<u8>>, i32> {
    let arg_len = guest_read_u32(memory, arg_len_ptr)? as i32;
    if arg_len <= 0 {
        return Ok(None);
    }
    memory.read(arg_ptr, arg_len).map(Some)
}

/// Run one `fd ctl`-style hostcall with an optional input payload and optional output payload.
/// 执行一类 `fd ctl` 风格的 hostcall：可选输入 payload，且可选输出 payload。
fn host_fd_ctl_with_optional_payload<M: GuestMemory, F>(
    memory: &mut M,
    fd: i32,
    cmd: i32,
    arg_ptr: i32,
    arg_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
    ctl: F,
) -> i32
where
    F: FnOnce(i32, i32, Option<&[u8]>) -> Result<Option<Vec<u8>>, i32>,
{
    let payload = match guest_read_optional_payload(memory, arg_ptr, arg_len_ptr) {
        Ok(payload) => payload,
        Err(error) => return error,
    };
    match ctl(fd, cmd, payload.as_deref()) {
        Ok(Some(resp)) => guest_write_with_len(
            memory,
            arg_ptr,
            arg_len_ptr,
            &resp,
            invalid_ptr_errno,
            buffer_too_small_errno,
        ),
        Ok(None) => SHARED_OK,
        Err(error) => error,
    }
}

/// Run one `fd write`-style hostcall by copying bytes from guest memory into the host API.
/// 执行一类 `fd write` 风格的 hostcall：先从 guest memory 取字节，再写入 host API。
fn host_fd_write_bytes<M: GuestMemory, F>(
    memory: &mut M,
    fd: i32,
    buf_ptr: i32,
    buf_len: i32,
    write_fn: F,
) -> i32
where
    F: FnOnce(i32, &[u8]) -> i32,
{
    let bytes = match memory.read(buf_ptr, buf_len) {
        Ok(bytes) => bytes,
        Err(error) => return error,
    };
    write_fn(fd, &bytes)
}

/// Run one `fd read`-style hostcall by copying host bytes into the shared guest output buffer.
/// 执行一类 `fd read` 风格的 hostcall：将 host 返回字节写回共享 guest 输出缓冲。
fn host_fd_read_bytes<M: GuestMemory, F>(
    memory: &mut M,
    fd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
    read_fn: F,
) -> i32
where
    F: FnOnce(i32) -> Result<Vec<u8>, i32>,
{
    let payload = match read_fn(fd) {
        Ok(bytes) => bytes,
        Err(error) => return error,
    };
    guest_write_with_len(
        memory,
        out_ptr,
        out_len_ptr,
        &payload,
        invalid_ptr_errno,
        buffer_too_small_errno,
    )
}

/// Execute `rtasr_ctl` through the shared guest-memory bridge.
/// 通过共享 guest-memory bridge 执行 `rtasr_ctl`。
pub(crate) fn host_rtasr_ctl<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    cmd: i32,
    arg_ptr: i32,
    arg_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    host_fd_ctl_with_optional_payload(
        memory,
        fd,
        cmd,
        arg_ptr,
        arg_len_ptr,
        invalid_ptr_errno,
        buffer_too_small_errno,
        |fd, cmd, payload| host_api.rtasr_ctl(fd, cmd, payload),
    )
}

/// Execute `rtasr_write` through the shared guest-memory bridge.
/// 通过共享 guest-memory bridge 执行 `rtasr_write`。
pub(crate) fn host_rtasr_write<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    buf_ptr: i32,
    buf_len: i32,
) -> i32 {
    host_fd_write_bytes(memory, fd, buf_ptr, buf_len, |fd, bytes| {
        host_api.rtasr_write(fd, bytes)
    })
}

/// Execute `rtasr_read` through the shared guest-memory bridge.
/// 通过共享 guest-memory bridge 执行 `rtasr_read`。
pub(crate) fn host_rtasr_read<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    host_fd_read_bytes(
        memory,
        fd,
        out_ptr,
        out_len_ptr,
        invalid_ptr_errno,
        buffer_too_small_errno,
        |fd| host_api.rtasr_read(fd),
    )
}

/// Execute `mic_ctl` through the shared guest-memory bridge.
/// 通过共享 guest-memory bridge 执行 `mic_ctl`。
pub(crate) fn host_mic_ctl<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    cmd: i32,
    arg_ptr: i32,
    arg_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    host_fd_ctl_with_optional_payload(
        memory,
        fd,
        cmd,
        arg_ptr,
        arg_len_ptr,
        invalid_ptr_errno,
        buffer_too_small_errno,
        |fd, cmd, payload| host_api.mic_ctl(fd, cmd, payload),
    )
}

/// Execute `mic_read` through the shared guest-memory bridge.
/// 通过共享 guest-memory bridge 执行 `mic_read`。
pub(crate) fn host_mic_read<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    host_fd_read_bytes(
        memory,
        fd,
        out_ptr,
        out_len_ptr,
        invalid_ptr_errno,
        buffer_too_small_errno,
        |fd| host_api.mic_read(fd),
    )
}

/// Execute `spear_epoll_wait` and encode ready records into the shared guest buffer format.
/// 执行 `spear_epoll_wait`，并按共享 guest buffer 格式编码 ready 记录。
pub(crate) fn host_spear_epoll_wait<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    epfd: i32,
    out_ptr: i32,
    out_len_ptr: i32,
    timeout_ms: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    let cap = match guest_read_u32(memory, out_len_ptr) {
        Ok(value) => value as usize,
        Err(error) => return error,
    };
    let max_records = cap / 8;
    if max_records == 0 {
        let _ = guest_write_u32(memory, out_len_ptr, 8);
        return buffer_too_small_errno;
    }

    let ready = match host_api.spear_ep_wait_ready(epfd, timeout_ms) {
        Ok(ready) => ready,
        Err(error) => return error,
    };
    if ready.is_empty() {
        let _ = guest_write_u32(memory, out_len_ptr, 0);
        return SHARED_OK;
    }

    let mut payload = Vec::with_capacity(std::cmp::min(ready.len(), max_records) * 8);
    for (fd, events) in ready.into_iter().take(max_records) {
        payload.extend_from_slice(&fd.to_le_bytes());
        payload.extend_from_slice(&events.to_le_bytes());
    }

    if memory.write(out_ptr, &payload).is_err() {
        return invalid_ptr_errno;
    }
    if guest_write_u32(memory, out_len_ptr, payload.len() as u32).is_err() {
        return invalid_ptr_errno;
    }
    (payload.len() / 8) as i32
}

/// Execute `spear_fd_ctl` using the shared guest-memory bridge.
/// 使用共享 guest-memory bridge 执行 `spear_fd_ctl`。
pub(crate) fn host_spear_fd_ctl<M: GuestMemory>(
    host_api: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    cmd: i32,
    arg_ptr: i32,
    arg_len_ptr: i32,
    invalid_cmd_errno: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> i32 {
    match cmd {
        crate::spearlet::execution::hostcall::fd_table::FD_CTL_SET_FLAGS => {
            let arg_len = match guest_read_u32(memory, arg_len_ptr) {
                Ok(value) => value as i32,
                Err(error) => return error,
            };
            let payload = match memory.read(arg_ptr, arg_len) {
                Ok(payload) => payload,
                Err(error) => return error,
            };
            match host_api.spear_fd_ctl(fd, cmd, Some(&payload)) {
                Ok(_) => 0,
                Err(error) => error,
            }
        }
        crate::spearlet::execution::hostcall::fd_table::FD_CTL_GET_FLAGS
        | crate::spearlet::execution::hostcall::fd_table::FD_CTL_GET_KIND
        | crate::spearlet::execution::hostcall::fd_table::FD_CTL_GET_STATUS
        | crate::spearlet::execution::hostcall::fd_table::FD_CTL_GET_METRICS => {
            let payload = match host_api.spear_fd_ctl(fd, cmd, None) {
                Ok(Some(payload)) => payload,
                Ok(None) => b"{}".to_vec(),
                Err(error) => return error,
            };
            guest_write_with_len(
                memory,
                arg_ptr,
                arg_len_ptr,
                &payload,
                invalid_ptr_errno,
                buffer_too_small_errno,
            )
        }
        _ => invalid_cmd_errno,
    }
}

/// Execute `cchat_send`, including the shared AUTO_TOOL_CALL orchestration path.
/// 执行 `cchat_send`，包括共享的 AUTO_TOOL_CALL 编排路径。
pub(crate) fn host_cchat_send<R: GuestToolRuntime>(
    host_api: &DefaultHostApi,
    runtime: &mut R,
    fd: i32,
    flags: i32,
    internal_errno: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> Result<i32, i32> {
    const AUTO_TOOL_CALL: i32 = 2;
    if (flags & AUTO_TOOL_CALL) != 0 {
        let arena = load_guest_tool_arena_config(host_api, fd);
        let arena = match arena {
            Ok(config) => config,
            Err(error) => return Err(error),
        };

        let mut tool_exec = |fn_offset: i32, args_json: &str| -> Result<String, i32> {
            call_guest_tool_with_arena(
                runtime,
                fn_offset,
                args_json,
                arena,
                internal_errno,
                invalid_ptr_errno,
                buffer_too_small_errno,
            )
        };
        return host_api.cchat_send_with_tools(fd, flags, &mut tool_exec);
    }
    host_api.cchat_send(fd, flags)
}

/// Read the guest tool arena settings from the current chat session snapshot.
/// 从当前 chat session snapshot 中读取 guest tool arena 配置。
fn load_guest_tool_arena_config(
    host_api: &DefaultHostApi,
    fd: i32,
) -> Result<GuestToolArenaConfig, i32> {
    let snapshot = host_api.cchat_snapshot(fd)?;
    Ok(GuestToolArenaConfig {
        arena_ptr: snapshot
            .params
            .get(crate::spearlet::param_keys::chat::TOOL_ARENA_PTR)
            .and_then(|value| value.as_i64())
            .unwrap_or(0) as i32,
        arena_len: snapshot
            .params
            .get(crate::spearlet::param_keys::chat::TOOL_ARENA_LEN)
            .and_then(|value| value.as_i64())
            .unwrap_or(0) as i32,
        max_tool_output_bytes: snapshot
            .params
            .get(crate::spearlet::param_keys::chat::MAX_TOOL_OUTPUT_BYTES)
            .and_then(|value| value.as_u64())
            .unwrap_or(64 * 1024)
            .min(1024 * 1024) as usize,
    })
}

/// Marshal one tool call through the shared guest arena contract.
/// 通过共享的 guest arena 协议封送一次 tool 调用。
fn call_guest_tool_with_arena<R: GuestToolRuntime>(
    runtime: &mut R,
    fn_offset: i32,
    args_json: &str,
    arena: GuestToolArenaConfig,
    internal_errno: i32,
    invalid_ptr_errno: i32,
    buffer_too_small_errno: i32,
) -> Result<String, i32> {
    if arena.arena_ptr <= 0 || arena.arena_len <= 0 || fn_offset < 0 {
        return Err(invalid_ptr_errno);
    }

    let args_bytes = args_json.as_bytes();
    let args_len = args_bytes.len();
    let base = arena.arena_ptr as i64;
    let arena_len_i64 = arena.arena_len as i64;
    let args_ptr = base;
    let out_ptr = args_ptr + align_up(args_len as i64 + 1, 8);
    let mut out_cap = (arena_len_i64 - (out_ptr - base) - 8).max(0) as usize;
    out_cap = out_cap.min(arena.max_tool_output_bytes);
    let out_len_ptr = out_ptr + align_up(out_cap as i64, 8);

    if out_cap == 0 || out_len_ptr + 4 > base + arena_len_i64 {
        return Err(buffer_too_small_errno);
    }

    runtime.write(args_ptr as i32, args_bytes)?;
    runtime.write((args_ptr as i32) + args_len as i32, &[0])?;

    let mut attempt: u32 = 0;
    loop {
        attempt += 1;
        if attempt > 2 {
            return Err(internal_errno);
        }

        guest_write_u32(runtime, out_len_ptr as i32, out_cap as u32)?;
        let rc = runtime.invoke_tool(
            fn_offset,
            args_ptr as i32,
            args_len as i32,
            out_ptr as i32,
            out_len_ptr as i32,
        )?;

        if rc == 0 {
            let wrote = guest_read_u32(runtime, out_len_ptr as i32)? as usize;
            if wrote > out_cap {
                return Err(internal_errno);
            }
            let output = runtime.read(out_ptr as i32, wrote as i32)?;
            return String::from_utf8(output).map_err(|_| internal_errno);
        }

        if rc == buffer_too_small_errno {
            let need = guest_read_u32(runtime, out_len_ptr as i32)? as usize;
            if need > arena.max_tool_output_bytes {
                return Err(buffer_too_small_errno);
            }
            let max_fit = (base + arena_len_i64 - out_ptr - 8).max(0) as usize;
            if need > max_fit {
                return Err(buffer_too_small_errno);
            }
            out_cap = need;
            continue;
        }

        return Err(rc);
    }
}

/// Align one byte count upward to the requested power-of-two boundary.
/// 将字节长度向上对齐到目标 2 的幂边界。
fn align_up(value: i64, align: i64) -> i64 {
    if align <= 1 {
        return value;
    }
    (value + align - 1) & !(align - 1)
}

/// Map the guest log level number into a tracing-style level string.
/// 将 guest 传入的日志级别编号映射为 tracing 风格的级别字符串。
pub(crate) fn log_level_name(level: i32) -> &'static str {
    match level {
        0 => "trace",
        1 => "debug",
        2 => "info",
        3 => "warn",
        4 => "error",
        _ => "info",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestMemory(Vec<u8>);

    impl GuestMemory for TestMemory {
        fn read(&mut self, ptr: i32, len: i32) -> Result<Vec<u8>, i32> {
            if ptr < 0 || len < 0 {
                return Err(-1);
            }
            let start = ptr as usize;
            let end = start.saturating_add(len as usize);
            self.0.get(start..end).map(|bytes| bytes.to_vec()).ok_or(-1)
        }

        fn write(&mut self, ptr: i32, data: &[u8]) -> Result<(), i32> {
            if ptr < 0 {
                return Err(-1);
            }
            let start = ptr as usize;
            let end = start.saturating_add(data.len());
            if end > self.0.len() {
                self.0.resize(end, 0);
            }
            self.0[start..end].copy_from_slice(data);
            Ok(())
        }
    }

    #[test]
    fn test_log_level_name_falls_back_to_info() {
        assert_eq!(log_level_name(99), "info");
    }

    #[test]
    fn test_host_log_reads_guest_bytes() {
        let host_api = DefaultHostApi::new(crate::spearlet::execution::runtime::RuntimeConfig {
            runtime_type: crate::spearlet::execution::RuntimeType::Wasm,
            settings: std::collections::HashMap::new(),
            global_environment: std::collections::HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: crate::spearlet::execution::runtime::ResourcePoolConfig::default(),
        });
        let mut memory = TestMemory(b"hello".to_vec());

        let result =
            host_log(&host_api, &mut memory, 2, 0, 5).expect("log hostcall should succeed");
        assert_eq!(result, 0);
    }
}
