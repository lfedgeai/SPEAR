//! File transcription with explicit request/response FD ownership.
//! 文件转写，显式管理请求和响应 FD 的所有权。
//! Use send with the generic epoll API; receive only when the response is ready.
//! 将 send 与通用 epoll API 配合使用，在响应就绪后读取。

use crate::{Fd, SpearError};

pub const CTL_SET_OPTIONS: i32 = 1;

#[cfg(not(target_arch = "wasm32"))]
fn unsupported(op: &'static str) -> SpearError {
    SpearError {
        code: "unsupported_target",
        errno: -libc::ENOSYS,
        op,
    }
}

/// Create a single-use request FD / 创建一次性请求 FD。
pub fn create() -> Result<Fd, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        return crate::rc_to_result(unsafe { spear_wasm_sys::asr_create() }, "asr_create").map(Fd);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Err(unsupported("asr_create"))
    }
}

/// Configure typed options before sending / 发送前配置强类型选项。
pub fn configure(fd: Fd, options: &str) -> Result<(), SpearError> {
    if options.is_empty() || options.len() > 4096 {
        return Err(SpearError {
            code: "invalid_argument",
            errno: -libc::EINVAL,
            op: "asr_ctl",
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        let len = options.len() as u32;
        crate::rc_to_unit(
            unsafe {
                spear_wasm_sys::asr_ctl(
                    fd.0,
                    CTL_SET_OPTIONS,
                    options.as_ptr() as i32,
                    &len as *const u32 as i32,
                )
            },
            "asr_ctl",
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(unsupported("asr_ctl"))
    }
}

/// Append one bounded chunk / 追加一个有界音频块。
pub fn write(fd: Fd, audio: &[u8]) -> Result<usize, SpearError> {
    if audio.len() > 6 * 1024 * 1024 {
        return Err(SpearError {
            code: "invalid_argument",
            errno: -libc::EINVAL,
            op: "asr_write",
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::rc_to_result(
            unsafe { spear_wasm_sys::asr_write(fd.0, audio.as_ptr() as i32, audio.len() as i32) },
            "asr_write",
        )
        .map(|n| n as usize)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(unsupported("asr_write"))
    }
}

/// Return a pollable response FD without waiting for transcription.
/// 返回可 poll 的响应 FD，不等待转写完成。
pub fn send(fd: Fd) -> Result<Fd, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::rc_to_result(unsafe { spear_wasm_sys::asr_send(fd.0, 0) }, "asr_send").map(Fd)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(unsupported("asr_send"))
    }
}

/// Receive cached JSON; O_NONBLOCK is controlled by the generic FD API.
/// 接收缓存 JSON，O_NONBLOCK 由通用 FD API 控制。
pub fn recv(fd: Fd) -> Result<Vec<u8>, SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::recv_alloc_with(
            "asr_recv",
            |ptr, len| unsafe {
                spear_wasm_sys::asr_recv(fd.0, ptr as i32, len as *mut u32 as i32)
            },
            64 * 1024,
            3,
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(unsupported("asr_recv"))
    }
}

/// Close either ASR descriptor / 关闭任意 ASR 描述符。
pub fn close(fd: Fd) -> Result<(), SpearError> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::rc_to_unit(unsafe { spear_wasm_sys::asr_close(fd.0) }, "asr_close")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = fd;
        Err(unsupported("asr_close"))
    }
}
