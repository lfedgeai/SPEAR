//! Safe, ergonomic Rust wrappers for Spear WASM hostcalls
//! 面向 Rust 的安全/易用 Spear WASM hostcall 封装
//!
//! Design goal / 设计目标：
//! - Keep this crate independent from any JS engine.
//! - 该 crate 与任何 JS 引擎解耦。
//!
//! ABI note / ABI 说明：
//! - All hostcalls use pointers into WASM linear memory (32-bit).
//! - 所有 hostcall 都通过 32 位指针访问 WASM 线性内存。

#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use thiserror::Error;

pub use spear_wasm_sys::constants;

pub mod asr;
// ProjectFS is a Wasm host facility, not a native filesystem adapter.
// ProjectFS 是 Wasm 宿主能力，不是原生文件系统适配器。
#[cfg(target_arch = "wasm32")]
pub mod fs;
pub mod ssf;
pub mod ssf_meta;

#[derive(Debug, Clone, Error)]
#[error("{op}: {code} (errno={errno})")]
pub struct SpearError {
    /// Stable error discriminator / 稳定错误码（可判别）
    pub code: &'static str,
    /// Raw negative errno returned by hostcalls / hostcall 返回的负 errno
    pub errno: i32,
    /// Operation name / 操作名
    pub op: &'static str,
}

/// RTASR runtime status snapshot / RTASR 运行时状态快照
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
pub struct RtAsrStatus {
    /// Connection state name exposed by host runtime / host 运行时暴露的连接状态名
    pub state: String,
    /// Last backend/runtime error when present / 最近一次后端或运行时错误
    pub last_error: Option<String>,
    /// Pending outbound bytes queued in host runtime / host 运行时里待发送的字节数
    pub send_queue_bytes: usize,
    /// Pending inbound bytes buffered for guest reads / 为 guest 读操作缓存的入站字节数
    pub recv_queue_bytes: usize,
    /// Max outbound queue bytes / 最大发送队列字节数
    pub max_send_queue_bytes: usize,
    /// Max inbound queue bytes / 最大接收队列字节数
    pub max_recv_queue_bytes: usize,
    /// Dropped backend events due to queue pressure / 因队列压力而丢弃的后端事件数
    pub dropped_events: u64,
}

impl SpearError {
    pub fn is_code(&self, code: &str) -> bool {
        self.code == code
    }
}

fn errno_to_code(errno: i32) -> &'static str {
    match -errno {
        constants::SPEAR_EBADF => "invalid_fd",
        constants::SPEAR_EFAULT => "invalid_ptr",
        constants::SPEAR_ENOSPC => "buffer_too_small",
        constants::SPEAR_EINVAL => "invalid_cmd",
        constants::SPEAR_EIO => "internal",
        constants::SPEAR_EAGAIN => "eagain",
        constants::SPEAR_ENOTCONN => "not_connected",
        constants::SPEAR_ETIMEDOUT => "timeout",
        constants::SPEAR_ENOSYS => "unsupported",
        _ => "unknown",
    }
}

fn rc_to_result(rc: i32, op: &'static str) -> Result<i32, SpearError> {
    if rc >= 0 {
        Ok(rc)
    } else {
        Err(SpearError {
            code: errno_to_code(rc),
            errno: rc,
            op,
        })
    }
}

fn rc_to_unit(rc: i32, op: &'static str) -> Result<(), SpearError> {
    rc_to_result(rc, op).map(|_| ())
}

fn cast_ptr_len(bytes: &[u8]) -> (i32, i32) {
    let ptr = bytes.as_ptr() as usize as i32;
    let len = bytes.len() as i32;
    (ptr, len)
}

pub const LOG_TRACE: i32 = 0;
pub const LOG_DEBUG: i32 = 1;
pub const LOG_INFO: i32 = 2;
pub const LOG_WARN: i32 = 3;
pub const LOG_ERROR: i32 = 4;

#[doc(hidden)]
pub fn __format_log_args(args: std::fmt::Arguments<'_>) -> Result<String, SpearError> {
    use std::fmt::Write;

    let mut rendered = String::new();
    rendered.write_fmt(args).map_err(|_| SpearError {
        code: "internal",
        errno: -constants::SPEAR_EIO,
        op: "log",
    })?;
    Ok(rendered)
}

#[doc(hidden)]
pub fn __log_args(level: i32, args: std::fmt::Arguments<'_>) -> Result<(), SpearError> {
    let rendered = __format_log_args(args)?;
    log_write(level, &rendered)
}

/// Override-friendly `println!` for WASM guests / 适合覆盖使用的 WASM guest `println!` 宏
#[macro_export]
macro_rules! println {
    () => {{
        let _ = $crate::__log_args($crate::LOG_INFO, format_args!(""));
    }};
    ($($arg:tt)*) => {{
        let _ = $crate::__log_args($crate::LOG_INFO, format_args!($($arg)*));
    }};
}

/// Info-level print macro for WASM guests / 面向 WASM guest 的 info 级打印宏
#[macro_export]
macro_rules! infoln {
    () => {{
        let _ = $crate::__log_args($crate::LOG_INFO, format_args!(""));
    }};
    ($($arg:tt)*) => {{
        let _ = $crate::__log_args($crate::LOG_INFO, format_args!($($arg)*));
    }};
}

/// Debug-level print macro for WASM guests / 面向 WASM guest 的 debug 级打印宏
#[macro_export]
macro_rules! debugln {
    () => {{
        let _ = $crate::__log_args($crate::LOG_DEBUG, format_args!(""));
    }};
    ($($arg:tt)*) => {{
        let _ = $crate::__log_args($crate::LOG_DEBUG, format_args!($($arg)*));
    }};
}

/// Warn-level print macro for WASM guests / 面向 WASM guest 的 warn 级打印宏
#[macro_export]
macro_rules! warnln {
    () => {{
        let _ = $crate::__log_args($crate::LOG_WARN, format_args!(""));
    }};
    ($($arg:tt)*) => {{
        let _ = $crate::__log_args($crate::LOG_WARN, format_args!($($arg)*));
    }};
}

/// Override-friendly `eprintln!` for WASM guests / 适合覆盖使用的 WASM guest `eprintln!` 宏
#[macro_export]
macro_rules! eprintln {
    () => {{
        let _ = $crate::__log_args($crate::LOG_ERROR, format_args!(""));
    }};
    ($($arg:tt)*) => {{
        let _ = $crate::__log_args($crate::LOG_ERROR, format_args!($($arg)*));
    }};
}

/// Error-level print macro for WASM guests / 面向 WASM guest 的 error 级打印宏
#[macro_export]
macro_rules! errorln {
    () => {{
        let _ = $crate::__log_args($crate::LOG_ERROR, format_args!(""));
    }};
    ($($arg:tt)*) => {{
        let _ = $crate::__log_args($crate::LOG_ERROR, format_args!($($arg)*));
    }};
}

pub fn log_write(level: i32, msg: &str) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let b = msg.as_bytes();
        let (ptr, len) = cast_ptr_len(b);
        let rc = unsafe { spear_wasm_sys::log(level, ptr, len) };
        rc_to_unit(rc, "log")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        match level {
            LOG_ERROR | LOG_WARN => ::std::eprintln!("{msg}"),
            _ => ::std::println!("{msg}"),
        }
        Ok(())
    }
}

pub fn log_trace(msg: &str) -> Result<(), SpearError> {
    log_write(LOG_TRACE, msg)
}

pub fn log_debug(msg: &str) -> Result<(), SpearError> {
    log_write(LOG_DEBUG, msg)
}

pub fn log_info(msg: &str) -> Result<(), SpearError> {
    log_write(LOG_INFO, msg)
}

pub fn log_warn(msg: &str) -> Result<(), SpearError> {
    log_write(LOG_WARN, msg)
}

pub fn log_error(msg: &str) -> Result<(), SpearError> {
    log_write(LOG_ERROR, msg)
}

pub fn time_now_ms() -> Result<i64, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        Ok(unsafe { spear_wasm_sys::time_now_ms() })
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};

        let duration = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| SpearError {
                code: "internal",
                errno: -constants::SPEAR_EIO,
                op: "time_now_ms",
            })?;
        Ok(duration.as_millis() as i64)
    }
}

pub fn sleep_ms(ms: u32) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        spear_wasm_sys::sleep_ms(ms.min(i32::MAX as u32) as i32);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ms;
    }
}

fn recv_alloc_with<F>(
    op: &'static str,
    mut call: F,
    initial_cap: usize,
    max_attempts: usize,
) -> Result<Vec<u8>, SpearError>
where
    F: FnMut(*mut u8, &mut u32) -> i32,
{
    let mut cap = initial_cap.max(1);
    for _ in 0..max_attempts {
        let mut buf = vec![0u8; cap];
        let mut len = cap as u32;
        let rc = call(buf.as_mut_ptr(), &mut len);
        if rc >= 0 {
            let out_len = len as usize;
            buf.truncate(out_len);
            return Ok(buf);
        }
        if rc != -constants::SPEAR_ENOSPC {
            return Err(SpearError {
                code: errno_to_code(rc),
                errno: rc,
                op,
            });
        }

        cap = (len as usize).max(cap.saturating_mul(2));
    }

    Err(SpearError {
        code: "buffer_too_small",
        errno: -constants::SPEAR_ENOSPC,
        op,
    })
}

/// Read one JSON payload from `cchat_ctl` with ENOSPC-capacity growth.
/// 通过 `cchat_ctl` 读取一段 JSON 负载，并在 ENOSPC 时自动扩容重试。
fn cchat_ctl_read_alloc(fd: Fd, cmd: i32, op: &'static str) -> Result<Vec<u8>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        recv_alloc_with(
            op,
            |out_ptr, out_len| unsafe {
                let out_ptr_i32 = out_ptr as usize as i32;
                let out_len_ptr_i32 = (out_len as *mut u32) as usize as i32;
                spear_wasm_sys::cchat_ctl(fd.0, cmd, out_ptr_i32, out_len_ptr_i32)
            },
            8 * 1024,
            3,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (fd, cmd);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fd(i32);

impl Fd {
    pub fn from_raw(raw: i32) -> Self {
        Self(raw)
    }

    pub fn raw(self) -> i32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EpollFd(i32);

impl EpollFd {
    pub fn from_raw(raw: i32) -> Self {
        Self(raw)
    }

    pub fn raw(self) -> i32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpollEvent {
    pub fd: i32,
    pub events: i32,
}

fn invalid_epoll_buffer(op: &'static str) -> SpearError {
    SpearError {
        code: "invalid_epoll_buffer",
        errno: -constants::SPEAR_EINVAL,
        op,
    }
}

fn parse_epoll_events(bytes: &[u8]) -> Result<Vec<EpollEvent>, SpearError> {
    if bytes.len() % 8 != 0 {
        return Err(invalid_epoll_buffer("epoll_wait"));
    }

    let mut events = Vec::with_capacity(bytes.len() / 8);
    for chunk in bytes.chunks_exact(8) {
        let fd = i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let mask = i32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        events.push(EpollEvent { fd, events: mask });
    }
    Ok(events)
}

pub fn epoll_create() -> Result<EpollFd, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let fd = rc_to_result(
            unsafe { spear_wasm_sys::spear_epoll_create() },
            "epoll_create",
        )?;
        Ok(EpollFd(fd))
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "epoll_create",
        })
    }
}

pub fn epoll_ctl(epfd: EpollFd, op: i32, fd: i32, events: i32) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let rc = unsafe { spear_wasm_sys::spear_epoll_ctl(epfd.raw(), op, fd, events) };
        rc_to_unit(rc, "epoll_ctl")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (epfd, op, fd, events);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "epoll_ctl",
        })
    }
}

pub fn epoll_wait(
    epfd: EpollFd,
    timeout_ms: i32,
    initial_capacity: usize,
) -> Result<Vec<EpollEvent>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut capacity = initial_capacity.max(1) * 8;
        for _ in 0..4 {
            let mut out = vec![0u8; capacity];
            let mut out_len = out.len() as u32;
            let out_ptr_i32 = out.as_mut_ptr() as usize as i32;
            let out_len_ptr_i32 = (&mut out_len as *mut u32) as usize as i32;
            let rc = unsafe {
                spear_wasm_sys::spear_epoll_wait(
                    epfd.raw(),
                    out_ptr_i32,
                    out_len_ptr_i32,
                    timeout_ms,
                )
            };
            if rc >= 0 {
                out.truncate(out_len as usize);
                return parse_epoll_events(&out);
            }
            if rc != -constants::SPEAR_ENOSPC {
                return Err(SpearError {
                    code: errno_to_code(rc),
                    errno: rc,
                    op: "epoll_wait",
                });
            }
            capacity = (out_len as usize).max(capacity.saturating_mul(2)).max(8);
        }
        Err(SpearError {
            code: "buffer_too_small",
            errno: -constants::SPEAR_ENOSPC,
            op: "epoll_wait",
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (epfd, timeout_ms, initial_capacity);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "epoll_wait",
        })
    }
}

pub fn epoll_close(epfd: EpollFd) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let rc = unsafe { spear_wasm_sys::spear_epoll_close(epfd.raw()) };
        rc_to_unit(rc, "epoll_close")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = epfd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "epoll_close",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserStreamDirection {
    Inbound,
    Outbound,
    Bidirectional,
}

impl UserStreamDirection {
    pub fn as_i32(self) -> i32 {
        match self {
            UserStreamDirection::Inbound => constants::SPEAR_USER_STREAM_DIR_INBOUND,
            UserStreamDirection::Outbound => constants::SPEAR_USER_STREAM_DIR_OUTBOUND,
            UserStreamDirection::Bidirectional => constants::SPEAR_USER_STREAM_DIR_BIDIRECTIONAL,
        }
    }
}

pub use ssf::SsfMsgType;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserStreamCtlEvent {
    pub stream_id: u32,
    pub kind: u32,
}

pub fn user_stream_open(stream_id: u32, direction: UserStreamDirection) -> Result<Fd, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let sid = stream_id as i32;
        let rc = unsafe { spear_wasm_sys::user_stream_open(sid, direction.as_i32()) };
        let fd = rc_to_result(rc, "user_stream_open")?;
        Ok(Fd(fd))
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (stream_id, direction);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "user_stream_open",
        })
    }
}

pub fn user_stream_write(fd: Fd, bytes: &[u8]) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let (ptr, len) = cast_ptr_len(bytes);
        let rc = unsafe { spear_wasm_sys::user_stream_write(fd.0, ptr, len) };
        rc_to_unit(rc, "user_stream_write")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (fd, bytes);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "user_stream_write",
        })
    }
}

pub fn user_stream_read_alloc(fd: Fd) -> Result<Option<Vec<u8>>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut cap = 64 * 1024;
        for _ in 0..3 {
            let mut buf = vec![0u8; cap.max(1)];
            let mut len_u32: u32 = buf.len() as u32;
            let rc = unsafe {
                let out_ptr_i32 = buf.as_mut_ptr() as usize as i32;
                let out_len_ptr_i32 = (&mut len_u32 as *mut u32) as usize as i32;
                spear_wasm_sys::user_stream_read(fd.0, out_ptr_i32, out_len_ptr_i32)
            };
            if rc >= 0 {
                buf.truncate(len_u32 as usize);
                return Ok(Some(buf));
            }
            if rc == -constants::SPEAR_EAGAIN {
                return Ok(None);
            }
            if rc != -constants::SPEAR_ENOSPC {
                return Err(SpearError {
                    code: errno_to_code(rc),
                    errno: rc,
                    op: "user_stream_read",
                });
            }
            cap = (len_u32 as usize).max(cap.saturating_mul(2));
        }
        Err(SpearError {
            code: "buffer_too_small",
            errno: -constants::SPEAR_ENOSPC,
            op: "user_stream_read",
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "user_stream_read",
        })
    }
}

pub fn user_stream_ctl_open() -> Result<Fd, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let fd = unsafe { spear_wasm_sys::user_stream_ctl_open() };
        let fd = rc_to_result(fd, "user_stream_ctl_open")?;
        Ok(Fd(fd))
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "user_stream_ctl_open",
        })
    }
}

pub fn user_stream_ctl_read_event(fd: Fd) -> Result<Option<UserStreamCtlEvent>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut cap = 8u32;
        let mut buf = vec![0u8; cap as usize];
        let rc = unsafe {
            let out_ptr_i32 = buf.as_mut_ptr() as usize as i32;
            let out_len_ptr_i32 = (&mut cap as *mut u32) as usize as i32;
            spear_wasm_sys::user_stream_ctl_read(fd.0, out_ptr_i32, out_len_ptr_i32)
        };
        if rc >= 0 {
            if cap as usize != 8 {
                buf.truncate(cap as usize);
            }
            if buf.len() < 8 {
                return Err(SpearError {
                    code: "invalid_ptr",
                    errno: -constants::SPEAR_EFAULT,
                    op: "user_stream_ctl_read",
                });
            }
            let stream_id = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
            let kind = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
            return Ok(Some(UserStreamCtlEvent { stream_id, kind }));
        }
        if rc == -constants::SPEAR_EAGAIN {
            return Ok(None);
        }
        Err(SpearError {
            code: errno_to_code(rc),
            errno: rc,
            op: "user_stream_ctl_read",
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "user_stream_ctl_read",
        })
    }
}

pub fn user_stream_close(fd: Fd) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let rc = unsafe { spear_wasm_sys::user_stream_close(fd.0) };
        rc_to_unit(rc, "user_stream_close")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "user_stream_close",
        })
    }
}

/// Close a chat-related FD (session or response)
/// 关闭一个 chat 相关 FD（会话或响应）
pub fn cchat_close(fd: Fd) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let rc = unsafe { spear_wasm_sys::cchat_close(fd.0) };
        rc_to_unit(rc, "cchat_close")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "cchat_close",
        })
    }
}

fn rtasr_ctl_json(fd: Fd, cmd: i32, json: &str, op: &'static str) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let json_b = json.as_bytes();
        let (json_ptr, _json_len) = cast_ptr_len(json_b);
        let mut len_u32: u32 = json_b.len() as u32;
        let len_ptr = (&mut len_u32 as *mut u32) as usize as i32;
        let rc = unsafe { spear_wasm_sys::rtasr_ctl(fd.0, cmd, json_ptr, len_ptr) };
        return rc_to_unit(rc, op);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (fd, cmd, json);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op,
        })
    }
}

fn rtasr_ctl_no_arg(fd: Fd, cmd: i32, op: &'static str) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut len_u32: u32 = 0;
        let len_ptr = (&mut len_u32 as *mut u32) as usize as i32;
        let rc = unsafe { spear_wasm_sys::rtasr_ctl(fd.0, cmd, 0, len_ptr) };
        return rc_to_unit(rc, op);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (fd, cmd);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op,
        })
    }
}

fn rtasr_ctl_read_alloc(fd: Fd, cmd: i32, op: &'static str) -> Result<Vec<u8>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        recv_alloc_with(
            op,
            |out_ptr, out_len| unsafe {
                let out_ptr_i32 = out_ptr as usize as i32;
                let out_len_ptr_i32 = (out_len as *mut u32) as usize as i32;
                spear_wasm_sys::rtasr_ctl(fd.0, cmd, out_ptr_i32, out_len_ptr_i32)
            },
            256,
            6,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (fd, cmd);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op,
        })
    }
}

/// Create a real-time ASR session / 创建实时语音识别会话
pub fn rtasr_create() -> Result<Fd, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let fd = unsafe { spear_wasm_sys::rtasr_create() };
        let fd = rc_to_result(fd, "rtasr_create")?;
        Ok(Fd(fd))
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "rtasr_create",
        })
    }
}

/// Close one RTASR session FD / 关闭 RTASR 会话 FD
pub fn rtasr_close(fd: Fd) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let rc = unsafe { spear_wasm_sys::rtasr_close(fd.0) };
        rc_to_unit(rc, "rtasr_close")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "rtasr_close",
        })
    }
}

/// Write one audio chunk into RTASR / 向 RTASR 写入一段音频
pub fn rtasr_write(fd: Fd, bytes: &[u8]) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let (ptr, len) = cast_ptr_len(bytes);
        let rc = unsafe { spear_wasm_sys::rtasr_write(fd.0, ptr, len) };
        rc_to_unit(rc, "rtasr_write")
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (fd, bytes);
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "rtasr_write",
        })
    }
}

/// Read one RTASR event payload, or `None` on EAGAIN.
/// 读取一条 RTASR 事件；遇到 EAGAIN 返回 `None`。
pub fn rtasr_read_alloc(fd: Fd) -> Result<Option<Vec<u8>>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut cap = 64 * 1024;
        for _ in 0..3 {
            let mut buf = vec![0u8; cap.max(1)];
            let mut len_u32: u32 = buf.len() as u32;
            let rc = unsafe {
                let out_ptr_i32 = buf.as_mut_ptr() as usize as i32;
                let out_len_ptr_i32 = (&mut len_u32 as *mut u32) as usize as i32;
                spear_wasm_sys::rtasr_read(fd.0, out_ptr_i32, out_len_ptr_i32)
            };
            if rc >= 0 {
                buf.truncate(len_u32 as usize);
                return Ok(Some(buf));
            }
            if rc == -constants::SPEAR_EAGAIN {
                return Ok(None);
            }
            if rc != -constants::SPEAR_ENOSPC {
                return Err(SpearError {
                    code: errno_to_code(rc),
                    errno: rc,
                    op: "rtasr_read",
                });
            }
            cap = (len_u32 as usize).max(cap.saturating_mul(2));
        }
        Err(SpearError {
            code: "buffer_too_small",
            errno: -constants::SPEAR_ENOSPC,
            op: "rtasr_read",
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "rtasr_read",
        })
    }
}

/// Set one RTASR parameter by JSON (`{"key":...,"value":...}`)
/// 通过 JSON 设置一个 RTASR 参数（`{"key":...,"value":...}`）
pub fn rtasr_set_param_json(fd: Fd, json: &str) -> Result<(), SpearError> {
    rtasr_ctl_json(fd, constants::SPEAR_RTA_CTL_SET_PARAM, json, "rtasr_ctl")
}

/// Set one string RTASR parameter / 设置字符串类型 RTASR 参数
pub fn rtasr_set_param_string(fd: Fd, key: &str, value: &str) -> Result<(), SpearError> {
    let json = serde_json::json!({ "key": key, "value": value }).to_string();
    rtasr_set_param_json(fd, &json)
}

/// Connect RTASR to the configured backend / 连接 RTASR 到已配置后端
pub fn rtasr_connect(fd: Fd) -> Result<(), SpearError> {
    rtasr_ctl_no_arg(fd, constants::SPEAR_RTA_CTL_CONNECT, "rtasr_ctl")
}

/// Query RTASR runtime status / 查询 RTASR 运行时状态
pub fn rtasr_get_status(fd: Fd) -> Result<RtAsrStatus, SpearError> {
    let bytes = rtasr_ctl_read_alloc(fd, constants::SPEAR_RTA_CTL_GET_STATUS, "rtasr_ctl")?;
    serde_json::from_slice(&bytes).map_err(|_| SpearError {
        code: "invalid_json",
        errno: -constants::SPEAR_EIO,
        op: "rtasr_ctl",
    })
}

/// Flush the current utterance into RTASR / 刷新当前 utterance 到 RTASR
pub fn rtasr_flush(fd: Fd) -> Result<(), SpearError> {
    rtasr_ctl_no_arg(fd, constants::SPEAR_RTA_CTL_FLUSH, "rtasr_ctl")
}

/// Clear RTASR utterance-local state / 清除 RTASR 当前 utterance 状态
pub fn rtasr_clear(fd: Fd) -> Result<(), SpearError> {
    rtasr_ctl_no_arg(fd, constants::SPEAR_RTA_CTL_CLEAR, "rtasr_ctl")
}

/// Configure RTASR autoflush policy / 配置 RTASR 自动 flush 策略
pub fn rtasr_set_autoflush_json(fd: Fd, json: &str) -> Result<(), SpearError> {
    rtasr_ctl_json(
        fd,
        constants::SPEAR_RTA_CTL_SET_AUTOFLUSH,
        json,
        "rtasr_ctl",
    )
}

/// Chat request context wrapper / Chat 请求上下文封装
pub struct ChatRequestContext {
    fd: Fd,
    registered_tool_count: u32,
}

#[derive(Debug, serde::Deserialize)]
struct AvailableMcpServersSnapshot {
    session_mcp_enabled: bool,
    servers: Vec<AvailableMcpServerSnapshot>,
}

#[derive(Debug, serde::Deserialize)]
struct AvailableMcpServerSnapshot {
    is_selected: bool,
    // Availability is resolved by the host, not by provider-specific SDK rules.
    // 可用性由宿主解析，SDK 不维护 provider 专用规则。
    is_available: bool,
}

impl ChatRequestContext {
    /// Create a new chat request context / 创建新的 chat 请求上下文
    pub fn create() -> Result<Self, SpearError> {
        #[cfg(target_arch = "wasm32")]
        {
            let fd = unsafe { spear_wasm_sys::cchat_create() };
            let fd = rc_to_result(fd, "cchat_create")?;
            return Ok(Self {
                fd: Fd(fd),
                registered_tool_count: 0,
            });
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            Err(SpearError {
                code: "unsupported_target",
                errno: -libc::ENOSYS,
                op: "cchat_create",
            })
        }
    }

    pub fn fd(&self) -> Fd {
        self.fd
    }

    /// Return how many tools have been registered on this request context
    /// 返回当前请求上下文已注册的工具数量
    pub fn registered_tool_count(&self) -> u32 {
        self.registered_tool_count
    }

    /// Write one message into the request context / 向请求上下文写入一条消息
    pub fn write_message(&mut self, role: &str, content: &str) -> Result<(), SpearError> {
        #[cfg(target_arch = "wasm32")]
        {
            let role_b = role.as_bytes();
            let content_b = content.as_bytes();
            let (role_ptr, role_len) = cast_ptr_len(role_b);
            let (content_ptr, content_len) = cast_ptr_len(content_b);
            let rc = unsafe {
                spear_wasm_sys::cchat_write_msg(
                    self.fd.0,
                    role_ptr,
                    role_len,
                    content_ptr,
                    content_len,
                )
            };
            return rc_to_unit(rc, "cchat_write_msg");
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (role, content);
            Err(SpearError {
                code: "unsupported_target",
                errno: -libc::ENOSYS,
                op: "cchat_write_msg",
            })
        }
    }

    /// Set one parameter by JSON (`{"key":...,"value":...}`)
    /// 通过 JSON 设置一个参数（`{"key":...,"value":...}`）
    pub fn set_param_json(&mut self, json: &str) -> Result<(), SpearError> {
        #[cfg(target_arch = "wasm32")]
        {
            let json_b = json.as_bytes();
            let (json_ptr, _json_len) = cast_ptr_len(json_b);
            let mut len_u32: u32 = json_b.len() as u32;
            let len_ptr = (&mut len_u32 as *mut u32) as usize as i32;
            let rc = unsafe {
                spear_wasm_sys::cchat_ctl(
                    self.fd.0,
                    constants::SPEAR_CCHAT_CTL_SET_PARAM,
                    json_ptr,
                    len_ptr,
                )
            };
            return rc_to_unit(rc, "cchat_ctl");
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = json;
            Err(SpearError {
                code: "unsupported_target",
                errno: -libc::ENOSYS,
                op: "cchat_ctl",
            })
        }
    }

    /// Register one tool function by offset + JSON schema
    /// 通过 offset + JSON schema 注册一个工具函数
    pub fn write_fn(&mut self, fn_offset: i32, fn_json: &str) -> Result<(), SpearError> {
        #[cfg(target_arch = "wasm32")]
        {
            let fn_b = fn_json.as_bytes();
            let (fn_ptr, fn_len) = cast_ptr_len(fn_b);
            let rc =
                unsafe { spear_wasm_sys::cchat_write_fn(self.fd.0, fn_offset, fn_ptr, fn_len) };
            rc_to_unit(rc, "cchat_write_fn")?;
            self.registered_tool_count = self.registered_tool_count.saturating_add(1);
            return Ok(());
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (fn_offset, fn_json);
            Err(SpearError {
                code: "unsupported_target",
                errno: -libc::ENOSYS,
                op: "cchat_write_fn",
            })
        }
    }

    /// List MCP servers currently usable by this chat session after task-policy filtering.
    /// 列出当前 chat session 在 task 策略过滤后可用的 MCP servers。
    pub fn list_available_mcp_servers_json(&self) -> Result<Vec<u8>, SpearError> {
        cchat_ctl_read_alloc(
            self.fd,
            constants::SPEAR_CCHAT_CTL_GET_AVAILABLE_MCP_SERVERS,
            "cchat_ctl",
        )
    }

    /// Ordinary send returns a pending response FD; AUTO_TOOL_CALL still waits for guest callbacks.
    /// 普通 send 返回 pending 响应 FD；AUTO_TOOL_CALL 仍等待 guest 回调。
    /// Wait via epoll or blocking recv; closing the response cancels its work.
    /// 通过 epoll 或阻塞 recv 等待；关闭响应会取消对应工作。
    pub fn send(&mut self, flags: i32) -> Result<Fd, SpearError> {
        #[cfg(target_arch = "wasm32")]
        {
            let resp_fd = unsafe { spear_wasm_sys::cchat_send(self.fd.0, flags) };
            let resp_fd = rc_to_result(resp_fd, "cchat_send")?;
            return Ok(Fd(resp_fd));
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = flags;
            Err(SpearError {
                code: "unsupported_target",
                errno: -libc::ENOSYS,
                op: "cchat_send",
            })
        }
    }

    /// Apply high-level default send flags while keeping raw `send(flags)` explicit
    /// 应用高层默认发送标记，同时保持底层 `send(flags)` 显式可控
    pub fn apply_default_send_flags(&self, flags: i32) -> i32 {
        if self.registered_tool_count > 0 {
            flags | constants::SPEAR_CCHAT_SEND_FLAG_AUTO_TOOL_CALL
        } else {
            flags
        }
    }

    /// Return whether host-side MCP defaults make tools effectively available
    /// 返回宿主侧 MCP 默认配置是否会让 tools 实际可用
    pub fn has_effective_mcp_tools(&self) -> Result<bool, SpearError> {
        #[cfg(target_arch = "wasm32")]
        {
            let payload = self.list_available_mcp_servers_json()?;
            return Ok(parse_effective_mcp_tools(&payload));
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            Ok(false)
        }
    }

    /// Resolve high-level default send flags, including host-injected MCP tools
    /// 解析高层默认发送标记，覆盖宿主侧注入的 MCP tools 场景
    pub fn resolve_default_send_flags(&self, flags: i32) -> Result<i32, SpearError> {
        let mut resolved = self.apply_default_send_flags(flags);
        if (resolved & constants::SPEAR_CCHAT_SEND_FLAG_AUTO_TOOL_CALL) != 0 {
            return Ok(resolved);
        }
        if self.has_effective_mcp_tools()? {
            resolved |= constants::SPEAR_CCHAT_SEND_FLAG_AUTO_TOOL_CALL;
        }
        Ok(resolved)
    }

    /// Enable AUTO_TOOL_CALL for registered, builtin, or selected external tools.
    /// 已注册工具、内建工具或选中的外部工具可用时，自动启用 AUTO_TOOL_CALL。
    pub fn send_with_defaults(&mut self, flags: i32) -> Result<Fd, SpearError> {
        self.send(self.resolve_default_send_flags(flags)?)
    }

    /// Send with only default high-level flags
    /// 仅使用高层默认发送标记发送
    pub fn send_default(&mut self) -> Result<Fd, SpearError> {
        self.send_with_defaults(0)
    }

    /// Close the request-context FD
    /// 关闭请求上下文 FD
    pub fn close(self) -> Result<(), SpearError> {
        cchat_close(self.fd)
    }
}

fn parse_effective_mcp_tools(payload: &[u8]) -> bool {
    serde_json::from_slice::<AvailableMcpServersSnapshot>(payload)
        .map(|snapshot| {
            snapshot.session_mcp_enabled
                && snapshot
                    .servers
                    .iter()
                    .any(|server| server.is_selected && server.is_available)
        })
        .unwrap_or(false)
}

/// Read response bytes with ENOSPC-capacity growth
/// 通过 ENOSPC 扩容循环读取响应字节
pub fn cchat_recv_alloc(response_fd: Fd) -> Result<Vec<u8>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        recv_alloc_with(
            "cchat_recv",
            |out_ptr, out_len| unsafe {
                let out_ptr_i32 = out_ptr as usize as i32;
                let out_len_ptr_i32 = (out_len as *mut u32) as usize as i32;
                spear_wasm_sys::cchat_recv(response_fd.0, out_ptr_i32, out_len_ptr_i32)
            },
            64 * 1024,
            3,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = response_fd;
        Err(SpearError {
            code: "unsupported_target",
            errno: -libc::ENOSYS,
            op: "cchat_recv",
        })
    }
}

/// List MCP servers currently usable by the provided chat-session FD.
/// 列出指定 chat-session FD 当前可用的 MCP servers。
pub fn cchat_list_available_mcp_servers(fd: Fd) -> Result<Vec<u8>, SpearError> {
    cchat_ctl_read_alloc(
        fd,
        constants::SPEAR_CCHAT_CTL_GET_AVAILABLE_MCP_SERVERS,
        "cchat_ctl",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_errno_mapping_known() {
        assert_eq!(errno_to_code(-constants::SPEAR_EBADF), "invalid_fd");
        assert_eq!(errno_to_code(-constants::SPEAR_ENOSPC), "buffer_too_small");
        assert_eq!(errno_to_code(-constants::SPEAR_EAGAIN), "eagain");
    }

    #[test]
    fn test_recv_alloc_grows_on_enospc() {
        let payload = b"hello world".to_vec();
        let mut called = 0usize;
        let out = recv_alloc_with(
            "fake_recv",
            |out_ptr, out_len| {
                called += 1;
                if called == 1 {
                    *out_len = 128;
                    return -constants::SPEAR_ENOSPC;
                }
                unsafe {
                    std::ptr::copy_nonoverlapping(payload.as_ptr(), out_ptr, payload.len());
                }
                *out_len = payload.len() as u32;
                payload.len() as i32
            },
            8,
            3,
        )
        .unwrap();

        assert_eq!(called, 2);
        assert_eq!(out, payload);
    }

    #[test]
    fn test_parse_epoll_events() {
        let bytes = [1u8, 0, 0, 0, 0x01, 0, 0, 0, 2, 0, 0, 0, 0x18, 0, 0, 0];
        let events = parse_epoll_events(&bytes).unwrap();
        assert_eq!(
            events,
            vec![
                EpollEvent {
                    fd: 1,
                    events: 0x01,
                },
                EpollEvent {
                    fd: 2,
                    events: 0x18,
                },
            ]
        );
    }

    #[test]
    fn test_parse_epoll_events_rejects_partial_record() {
        let err = parse_epoll_events(&[1, 2, 3]).unwrap_err();
        assert_eq!(err.code, "invalid_epoll_buffer");
    }

    #[test]
    fn test_rtasr_status_deserializes_from_host_json() {
        let status: RtAsrStatus = serde_json::from_str(
            r#"{
                "state":"Error",
                "last_error":"websocket connect failed: timeout",
                "send_queue_bytes":0,
                "recv_queue_bytes":64,
                "max_send_queue_bytes":1024,
                "max_recv_queue_bytes":2048,
                "dropped_events":3
            }"#,
        )
        .unwrap();

        assert_eq!(status.state, "Error");
        assert_eq!(
            status.last_error.as_deref(),
            Some("websocket connect failed: timeout")
        );
        assert_eq!(status.recv_queue_bytes, 64);
        assert_eq!(status.dropped_events, 3);
    }

    #[test]
    fn test_format_log_args_preserves_display_formatting() {
        let rendered = __format_log_args(format_args!("guest log {}", 7)).unwrap();
        assert_eq!(rendered, "guest log 7");
    }

    #[test]
    fn test_exported_print_macros_can_be_imported_for_shadowing() {
        mod macro_scope {
            use crate::{eprintln, println};

            pub fn emit() {
                println!("shadowed info {}", 1);
                eprintln!("shadowed err {}", 2);
            }
        }

        macro_scope::emit();
    }

    #[test]
    fn test_exported_level_macros_can_be_imported() {
        mod macro_scope {
            use crate::{debugln, errorln, infoln, warnln};

            pub fn emit() {
                debugln!("shadowed debug {}", 1);
                infoln!("shadowed info {}", 2);
                warnln!("shadowed warn {}", 3);
                errorln!("shadowed err {}", 4);
            }
        }

        macro_scope::emit();
    }

    #[test]
    fn test_apply_default_send_flags_keeps_plain_requests_unchanged() {
        let ctx = ChatRequestContext {
            fd: Fd(7),
            registered_tool_count: 0,
        };

        assert_eq!(ctx.apply_default_send_flags(0x20), 0x20);
    }

    #[test]
    fn test_apply_default_send_flags_enables_auto_tool_call_when_tools_exist() {
        let ctx = ChatRequestContext {
            fd: Fd(9),
            registered_tool_count: 2,
        };

        assert_eq!(
            ctx.apply_default_send_flags(0x20),
            0x20 | constants::SPEAR_CCHAT_SEND_FLAG_AUTO_TOOL_CALL
        );
        assert_eq!(ctx.registered_tool_count(), 2);
    }

    #[test]
    fn test_parse_effective_mcp_tools_accepts_selected_servers() {
        let payload = br#"{
            "session_mcp_enabled": true,
            "servers": [
                {"is_selected": false, "is_available": true},
                {"is_selected": true, "is_available": true}
            ]
        }"#;

        assert!(parse_effective_mcp_tools(payload));
    }

    #[test]
    fn test_parse_effective_mcp_tools_uses_one_policy_for_all_providers() {
        // Provider identity cannot override selection or runtime availability.
        // provider 身份不能覆盖选择策略或运行时可用性。
        for kind in ["builtin", "external"] {
            for enabled in [false, true] {
                for selected in [false, true] {
                    for available in [false, true] {
                        let payload = serde_json::json!({
                            "session_mcp_enabled": enabled,
                            "servers": [{"kind":kind, "is_selected":selected, "is_available":available}]
                        });
                        assert_eq!(
                            parse_effective_mcp_tools(&serde_json::to_vec(&payload).unwrap()),
                            enabled && selected && available
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_parse_effective_mcp_tools_preserves_external_policy_without_core() {
        // Absent identity or malformed discovery must not enable tool execution.
        // 缺少身份或发现响应格式错误时，不得启用工具执行。
        for enabled in [false, true] {
            for selected in [false, true] {
                let payload = serde_json::json!({
                    "session_mcp_enabled": enabled,
                    "servers": [{"is_selected": selected, "is_available": true}]
                });
                assert_eq!(
                    parse_effective_mcp_tools(&serde_json::to_vec(&payload).unwrap()),
                    enabled && selected
                );
            }
        }
        for payload in [
            &b"{}"[..],
            &b"null"[..],
            &b"invalid"[..],
            &br#"{"session_mcp_enabled":true,"servers":[{"is_selected":true}]}"#[..],
            &br#"{"session_mcp_enabled":true,"servers":[{"is_selected":true,"is_available":"true"}]}"#[..],
        ] {
            assert!(!parse_effective_mcp_tools(payload));
        }
    }

    #[test]
    fn test_parse_effective_mcp_tools_rejects_disabled_or_unselected_servers() {
        let disabled = br#"{
            "session_mcp_enabled": false,
            "servers": [{"is_selected": true, "is_available": true}]
        }"#;
        let unselected = br#"{
            "session_mcp_enabled": true,
            "servers": [{"is_selected": false, "is_available": true}]
        }"#;

        assert!(!parse_effective_mcp_tools(disabled));
        assert!(!parse_effective_mcp_tools(unselected));
        assert!(!parse_effective_mcp_tools(br#"{"invalid":true}"#));
    }
}
