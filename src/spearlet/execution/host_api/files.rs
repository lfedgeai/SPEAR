//! Execution-owned ProjectFS descriptors; only explicit close publishes / 执行级 ProjectFS 描述符；仅显式 close 发布。
use super::DefaultHostApi;
use crate::proto::sms::FsOpenMode;
use crate::spearlet::{execution::hostcall::types::*, task_files::TaskFilesClient};
use std::{future::Future, sync::Arc};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub struct FileHandle {
    state: tokio::sync::Mutex<FilePosition>,
    client: TaskFilesClient,
    handle_id: String,
    writable: bool,
    close_timeout_secs: u64,
    pub(crate) cancel: CancellationToken,
}

#[derive(Debug)]
struct FilePosition {
    size: u64,
    offset: u64,
    closing: bool,
}

fn errno(status: tonic::Status) -> i32 {
    // Stable domain errno messages take precedence over transport categories.
    // 稳定的领域 errno 消息优先于传输错误类别。
    let domain = match status.message() {
        "EROFS" => Some(libc::EROFS),
        "EFBIG" => Some(libc::EFBIG),
        "EISDIR" => Some(libc::EISDIR),
        "ENOTDIR" => Some(libc::ENOTDIR),
        "ENOTEMPTY" => Some(libc::ENOTEMPTY),
        "EBADF" => Some(libc::EBADF),
        "ENAMETOOLONG" => Some(libc::ENAMETOOLONG),
        _ => None,
    };
    if let Some(code) = domain {
        return -code;
    }
    -match status.code() {
        tonic::Code::PermissionDenied => libc::EACCES,
        tonic::Code::NotFound => libc::ENOENT,
        tonic::Code::InvalidArgument | tonic::Code::OutOfRange => libc::EINVAL,
        tonic::Code::DeadlineExceeded => libc::ETIMEDOUT,
        tonic::Code::AlreadyExists => libc::EEXIST,
        tonic::Code::Aborted => libc::ESTALE,
        tonic::Code::Cancelled => libc::ECANCELED,
        tonic::Code::ResourceExhausted => libc::ENOSPC,
        _ => libc::EIO,
    }
}

impl DefaultHostApi {
    pub(super) fn file_client(&self) -> Result<TaskFilesClient, i32> {
        let mut scope = self.execution_scope.write();
        if scope.tasks.is_closed() {
            return Err(-libc::ECANCELED);
        }
        if let Some(client) = &scope.files {
            return Ok(client.clone());
        }
        let client = TaskFilesClient::new(
            self.runtime_config.spearlet_config.as_ref(),
            self.task_id.as_deref(),
            self.execution_id
                .as_deref()
                .or(scope.execution_id.as_deref()),
            self.runtime_config.project_files.clone(),
        )
        .map_err(errno)?;
        scope.files = Some(client.clone());
        Ok(client)
    }

    /// Inline I/O is bounded and observes execution/FD teardown / 内联 I/O 有界并响应 execution/FD 清理
    fn file_io<T>(
        &self,
        cancel: CancellationToken,
        timeout_secs: u64,
        work: impl Future<Output = Result<T, i32>>,
    ) -> Result<T, i32> {
        if let Some(stop) = self.read_wasm_termination_request() {
            return Err(stop.errno);
        }
        let scope = self.execution_scope.read().tasks.clone();
        self.block_on(async {
            scope
                .run_inline(
                    self.execution_cancellation(cancel),
                    Some(std::time::Duration::from_secs(timeout_secs)),
                    |ctx| async { ctx.run(work).await.map_err(|_| -libc::ECANCELED)? },
                )
                .await
                .map_err(|_| -libc::ECANCELED)?
        })
    }

    pub fn fs_list(&self, path: &str, after_name: &str, limit: u32) -> Result<Vec<u8>, i32> {
        let client = self.file_client()?;
        self.file_io(CancellationToken::new(), 10, async {
            let page = client.list(path, after_name, limit).await.map_err(errno)?;
            serde_json::to_vec(&page).map_err(|_| -libc::EIO)
        })
    }

    pub fn fs_stat(&self, path: &str) -> Result<Vec<u8>, i32> {
        let client = self.file_client()?;
        self.file_io(CancellationToken::new(), 10, async {
            let info = client.stat(path).await.map_err(errno)?;
            serde_json::to_vec(&info).map_err(|_| -libc::EIO)
        })
    }

    pub fn fs_open(&self, path: &str, flags: i32) -> Result<i32, i32> {
        let mode = match flags {
            0 => FsOpenMode::Read,
            1 => FsOpenMode::Create,
            2 => FsOpenMode::Replace,
            3 => FsOpenMode::Append,
            _ => return Err(-libc::EINVAL),
        };
        let client = self.file_client()?;
        let opened = self.file_io(CancellationToken::new(), 10, async {
            client.open(path, mode, None).await.map_err(errno)
        })?;
        let file = Arc::new(FileHandle {
            state: tokio::sync::Mutex::new(FilePosition {
                size: opened.entry.as_ref().ok_or(-libc::EIO)?.size,
                offset: opened.offset,
                closing: false,
            }),
            client,
            handle_id: opened.handle_id,
            writable: flags != 0,
            close_timeout_secs: opened.close_timeout_secs,
            cancel: CancellationToken::new(),
        });
        let result = self.alloc_execution_fd(FdEntry {
            kind: FdKind::File,
            flags: FdFlags::EMPTY,
            poll_mask: PollEvents::EMPTY,
            watchers: Default::default(),
            closed: false,
            inner: FdInner::File(file.clone()),
        });
        if result.is_err() {
            // A rejected local allocation must not retain a known remote handle.
            // 本地分配被拒绝时，不得保留已知的远端句柄。
            self.block_on(file.client.abort(&file.handle_id)).ok();
        }
        result
    }

    fn file_handle(&self, fd: i32) -> Result<Arc<FileHandle>, i32> {
        let entry = self.fd_table.get(fd).ok_or(-libc::EBADF)?;
        let entry = entry.lock().unwrap();
        if entry.closed {
            return Err(-libc::EBADF);
        }
        match &entry.inner {
            FdInner::File(file) => Ok(file.clone()),
            _ => Err(-libc::EBADF),
        }
    }

    /// Commit position only after successful guest copy; pread never changes it.
    /// guest 复制成功才提交位置；pread 不改变位置。
    pub(crate) fn fs_read_into(
        &self,
        fd: i32,
        length: u32,
        offset: Option<u64>,
        copy: impl FnOnce(&[u8]) -> Result<(), i32>,
    ) -> Result<i32, i32> {
        if length > 65536 {
            return Err(-libc::EINVAL);
        }
        let file = self.file_handle(fd)?;
        if file.writable {
            return Err(-libc::EBADF);
        }
        self.file_io(file.cancel.clone(), 10, async {
            let mut position = file.state.lock().await;
            let start = offset.unwrap_or(position.offset);
            let result = file
                .client
                .read(&file.handle_id, start, length)
                .await
                .map_err(errno)?;
            copy(&result.data)?;
            if offset.is_none() {
                position.offset = start
                    .checked_add(result.data.len() as u64)
                    .ok_or(-libc::EOVERFLOW)?;
            }
            Ok(result.data.len() as i32)
        })
    }

    pub fn fs_seek(&self, fd: i32, offset: i64, whence: i32) -> Result<i64, i32> {
        let file = self.file_handle(fd)?;
        if file.writable {
            return Err(-libc::ESPIPE);
        }
        self.file_io(file.cancel.clone(), 10, async {
            let mut position = file.state.lock().await;
            let base = match whence {
                0 => 0,
                1 => position.offset,
                2 => position.size,
                _ => return Err(-libc::EINVAL),
            };
            let next = base as i128 + offset as i128;
            if next < 0 || next > i64::MAX as i128 {
                return Err(-libc::EINVAL);
            }
            position.offset = next as u64;
            Ok(next as i64)
        })
    }

    pub fn fs_close(&self, fd: i32) -> i32 {
        let result = (|| {
            let file = self.file_handle(fd)?;
            self.file_io(
                file.cancel.clone(),
                file.close_timeout_secs.saturating_add(10),
                async {
                    let mut position = file.state.lock().await;
                    position.closing = true;
                    file.client
                        .close(&file.handle_id, file.close_timeout_secs)
                        .await
                        .map_err(errno)?;
                    Ok(())
                },
            )?;
            Ok(self.fd_table.close(fd))
        })();
        result.unwrap_or_else(|e| e)
    }

    /// A failed close keeps the FD retryable, but forbids further writes.
    /// close 失败保留 FD 供重试，但禁止继续写入。
    pub fn fs_write(&self, fd: i32, bytes: &[u8]) -> Result<i32, i32> {
        if bytes.len() > 65536 {
            return Err(-libc::EINVAL);
        }
        let file = self.file_handle(fd)?;
        if !file.writable {
            return Err(-libc::EBADF);
        }
        self.file_io(file.cancel.clone(), 10, async {
            let mut position = file.state.lock().await;
            if position.closing {
                return Err(-libc::EBADF);
            }
            let result = file
                .client
                .write(&file.handle_id, position.offset, bytes.to_vec())
                .await
                .map_err(errno)?;
            if result.next_offset != position.offset + bytes.len() as u64 {
                return Err(-libc::EIO);
            }
            position.offset = result.next_offset;
            Ok(bytes.len() as i32)
        })
    }

    pub fn fs_abort(&self, fd: i32) -> i32 {
        let result = (|| {
            let file = self.file_handle(fd)?;
            // Abort remains available after policy revocation / 撤权后仍可 abort。
            self.block_on(file.client.abort(&file.handle_id))
                .map_err(errno)?;
            Ok(self.fd_table.close(fd))
        })();
        result.unwrap_or_else(|e| e)
    }

    pub fn fs_mkdir(&self, path: &str) -> Result<(), i32> {
        let client = self.file_client()?;
        self.file_io(CancellationToken::new(), 10, async {
            client.mkdir(path).await.map(|_| ()).map_err(errno)
        })
    }

    pub fn fs_remove(&self, path: &str) -> Result<(), i32> {
        let client = self.file_client()?;
        self.file_io(CancellationToken::new(), 10, async {
            client.remove(path).await.map(|_| ()).map_err(errno)
        })
    }

    pub fn fs_move(&self, path: &str, destination: &str) -> Result<(), i32> {
        let client = self.file_client()?;
        self.file_io(CancellationToken::new(), 10, async {
            client
                .move_entry(path, destination)
                .await
                .map(|_| ())
                .map_err(errno)
        })
    }
}
