//! Backend-independent file ABI and guest bounds / 后端无关文件 ABI 与 guest 边界
use super::shared_host_abi::{guest_write_with_len, GuestMemory};
use crate::spearlet::execution::host_api::DefaultHostApi;

fn path<M: GuestMemory>(memory: &mut M, ptr: i32, len: i32) -> Result<String, i32> {
    if !(0..=4096).contains(&len) {
        return Err(-libc::EINVAL);
    }
    String::from_utf8(memory.read(ptr, len)?).map_err(|_| -libc::EINVAL)
}

pub(crate) fn list<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    ptr: i32,
    len: i32,
    after_ptr: i32,
    after_len: i32,
    limit: i32,
    out: i32,
    out_len: i32,
) -> i32 {
    let result = (|| {
        if !(0..=64).contains(&limit) {
            return Err(-libc::EINVAL);
        }
        if !(0..=128).contains(&after_len) {
            return Err(-libc::EINVAL);
        }
        host.fs_list(
            &path(memory, ptr, len)?,
            &path(memory, after_ptr, after_len)?,
            limit as u32,
        )
    })();
    output(memory, result, out, out_len)
}

pub(crate) fn stat<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    ptr: i32,
    len: i32,
    out: i32,
    out_len: i32,
) -> i32 {
    let result = path(memory, ptr, len).and_then(|path| host.fs_stat(&path));
    output(memory, result, out, out_len)
}

fn output<M: GuestMemory>(
    memory: &mut M,
    result: Result<Vec<u8>, i32>,
    out: i32,
    out_len: i32,
) -> i32 {
    match result {
        Ok(bytes) => {
            guest_write_with_len(memory, out, out_len, &bytes, -libc::EFAULT, -libc::ENOSPC)
        }
        Err(error) => error,
    }
}

pub(crate) fn open<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    ptr: i32,
    len: i32,
    flags: i32,
) -> i32 {
    path(memory, ptr, len)
        .and_then(|path| host.fs_open(&path, flags))
        .unwrap_or_else(|e| e)
}

/// Failed guest writes do not consume data / guest 写入失败不消耗文件数据
pub(crate) fn read<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    out: i32,
    length: i32,
    offset: Option<i64>,
) -> i32 {
    if !(0..=65536).contains(&length) || offset.is_some_and(|n| n < 0) {
        return -libc::EINVAL;
    }
    host.fs_read_into(fd, length as u32, offset.map(|n| n as u64), |data| {
        memory.write(out, data)
    })
    .unwrap_or_else(|e| e)
}

/// Read guest bytes before any remote side effect / 在远端副作用前读取 guest 字节。
pub(crate) fn write<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    fd: i32,
    ptr: i32,
    len: i32,
) -> i32 {
    if !(0..=65536).contains(&len) {
        return -libc::EINVAL;
    }
    memory
        .read(ptr, len)
        .and_then(|bytes| host.fs_write(fd, &bytes))
        .unwrap_or_else(|e| e)
}

pub(crate) fn mkdir<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    ptr: i32,
    len: i32,
) -> i32 {
    path(memory, ptr, len)
        .and_then(|path| host.fs_mkdir(&path))
        .map(|_| 0)
        .unwrap_or_else(|e| e)
}

pub(crate) fn remove<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    ptr: i32,
    len: i32,
) -> i32 {
    path(memory, ptr, len)
        .and_then(|path| host.fs_remove(&path))
        .map(|_| 0)
        .unwrap_or_else(|e| e)
}

pub(crate) fn move_entry<M: GuestMemory>(
    host: &DefaultHostApi,
    memory: &mut M,
    ptr: i32,
    len: i32,
    dest_ptr: i32,
    dest_len: i32,
) -> i32 {
    let result = (|| host.fs_move(&path(memory, ptr, len)?, &path(memory, dest_ptr, dest_len)?))();
    result.map(|_| 0).unwrap_or_else(|e| e)
}
