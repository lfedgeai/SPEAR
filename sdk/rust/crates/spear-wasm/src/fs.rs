//! Independent ProjectFS, not WASI or std::fs / 独立 ProjectFS，并非 WASI 或 std::fs。
//! Explicit close saves writes; Drop only aborts / 显式 close 保存写入；Drop 仅取消。
use crate::{rc_to_result, rc_to_unit, SpearError};
use spear_wasm_sys as sys;

#[derive(Clone, Copy, Debug)]
#[repr(i32)]
pub enum OpenMode {
    Read = 0,
    Create = 1,
    Replace = 2,
    Append = 3,
}

/// Non-cloneable ownership; failed close retains the same FD for retry.
/// 不可克隆的所有权；close 失败保留同一 FD 供重试。
#[derive(Debug)]
pub struct File {
    fd: Option<i32>,
}

fn invalid(op: &'static str, errno: i32) -> SpearError {
    SpearError {
        code: crate::errno_to_code(errno),
        errno,
        op,
    }
}

fn path_len(path: &str, op: &'static str) -> Result<i32, SpearError> {
    if path.is_empty() || path.len() > 4096 {
        return Err(invalid(op, -libc::EINVAL));
    }
    Ok(path.len() as i32)
}

fn transfer_len(length: usize, op: &'static str) -> Result<i32, SpearError> {
    if length > 65536 {
        return Err(invalid(op, -libc::EINVAL));
    }
    Ok(length as i32)
}

impl File {
    pub fn open(path: &str, mode: OpenMode) -> Result<Self, SpearError> {
        let len = path_len(path, "fs_open")?;
        let fd = rc_to_result(
            unsafe { sys::fs_open(path.as_ptr() as i32, len, mode as i32) },
            "fs_open",
        )?;
        Ok(Self { fd: Some(fd) })
    }

    fn raw(&self, op: &'static str) -> Result<i32, SpearError> {
        self.fd.ok_or_else(|| invalid(op, -libc::EBADF))
    }

    pub fn read(&mut self, output: &mut [u8]) -> Result<usize, SpearError> {
        let len = transfer_len(output.len(), "fs_read")?;
        rc_to_result(
            unsafe { sys::fs_read(self.raw("fs_read")?, output.as_mut_ptr() as i32, len) },
            "fs_read",
        )
        .map(|n| n as usize)
    }

    pub fn pread(&self, output: &mut [u8], offset: i64) -> Result<usize, SpearError> {
        let len = transfer_len(output.len(), "fs_pread")?;
        rc_to_result(
            unsafe {
                sys::fs_pread(
                    self.raw("fs_pread")?,
                    output.as_mut_ptr() as i32,
                    len,
                    offset,
                )
            },
            "fs_pread",
        )
        .map(|n| n as usize)
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<usize, SpearError> {
        let len = transfer_len(bytes.len(), "fs_write")?;
        rc_to_result(
            unsafe { sys::fs_write(self.raw("fs_write")?, bytes.as_ptr() as i32, len) },
            "fs_write",
        )
        .map(|n| n as usize)
    }

    /// Seek only read handles: 0=start, 1=current, 2=pinned end.
    /// 仅支持读句柄 seek：0=起始，1=当前位置，2=固定版本末尾。
    pub fn seek(&mut self, offset: i64, whence: i32) -> Result<u64, SpearError> {
        let result = unsafe { sys::fs_seek(self.raw("fs_seek")?, offset, whence) };
        if result < 0 {
            return Err(invalid("fs_seek", result as i32));
        }
        Ok(result as u64)
    }

    pub fn close(&mut self) -> Result<(), SpearError> {
        rc_to_unit(unsafe { sys::fs_close(self.raw("fs_close")?) }, "fs_close")?;
        self.fd = None;
        Ok(())
    }

    pub fn abort(&mut self) -> Result<(), SpearError> {
        rc_to_unit(unsafe { sys::fs_abort(self.raw("fs_abort")?) }, "fs_abort")?;
        self.fd = None;
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        if let Some(fd) = self.fd.take() {
            // Best effort; execution cleanup and server expiry remain the backstop.
            // 尽力取消；执行清理与服务端过期仍作为兜底。
            unsafe {
                sys::fs_abort(fd);
            }
        }
    }
}

/// JSON output stays in caller-owned memory; ENOSPC reports the required length.
/// JSON 保存在调用方内存中；ENOSPC 返回所需长度。
pub fn list(
    path: &str,
    after: &str,
    limit: u32,
    output: &mut [u8],
    length: &mut u32,
) -> Result<(), SpearError> {
    let len = path_len(path, "fs_list")?;
    if after.len() > 128 || limit > 64 || output.len() > i32::MAX as usize {
        return Err(invalid("fs_list", -libc::EINVAL));
    }
    *length = output.len() as u32;
    rc_to_unit(
        unsafe {
            sys::fs_list(
                path.as_ptr() as i32,
                len,
                after.as_ptr() as i32,
                after.len() as i32,
                limit as i32,
                output.as_mut_ptr() as i32,
                length as *mut u32 as i32,
            )
        },
        "fs_list",
    )
}

pub fn stat(path: &str, output: &mut [u8], length: &mut u32) -> Result<(), SpearError> {
    let len = path_len(path, "fs_stat")?;
    if output.len() > i32::MAX as usize {
        return Err(invalid("fs_stat", -libc::EINVAL));
    }
    *length = output.len() as u32;
    rc_to_unit(
        unsafe {
            sys::fs_stat(
                path.as_ptr() as i32,
                len,
                output.as_mut_ptr() as i32,
                length as *mut u32 as i32,
            )
        },
        "fs_stat",
    )
}

pub fn mkdir(path: &str) -> Result<(), SpearError> {
    let len = path_len(path, "fs_mkdir")?;
    rc_to_unit(
        unsafe { sys::fs_mkdir(path.as_ptr() as i32, len) },
        "fs_mkdir",
    )
}

pub fn remove(path: &str) -> Result<(), SpearError> {
    let len = path_len(path, "fs_remove")?;
    rc_to_unit(
        unsafe { sys::fs_remove(path.as_ptr() as i32, len) },
        "fs_remove",
    )
}

pub fn move_entry(path: &str, destination: &str) -> Result<(), SpearError> {
    let len = path_len(path, "fs_move")?;
    let dest_len = path_len(destination, "fs_move")?;
    rc_to_unit(
        unsafe {
            sys::fs_move(
                path.as_ptr() as i32,
                len,
                destination.as_ptr() as i32,
                dest_len,
            )
        },
        "fs_move",
    )
}
