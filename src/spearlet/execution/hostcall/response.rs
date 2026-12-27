//! Single-result storage shared by host APIs, independent of AI protocols.
//! host API 共用的单结果存储，不依赖 AI 协议。

use super::{fd_table::FdTable, types::PollEvents};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct ResponseState<T> {
    pub result: Mutex<Option<T>>,
    pub ready: Condvar,
    pub cancel: CancellationToken,
}

impl<T> std::fmt::Debug for ResponseState<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResponseState")
            .field("cancelled", &self.cancel.is_cancelled())
            .finish()
    }
}

impl<T> ResponseState<T> {
    pub fn close(&self) {
        // Serialize close with readers and publication to avoid lost wakeups.
        // close 与读取和发布同步，避免丢失唤醒。
        let mut result = self.result.lock().unwrap();
        self.cancel.cancel();
        *result = None;
        self.ready.notify_all();
    }

    pub fn recv(&self, nonblocking: bool, termination: impl Fn() -> Option<i32>) -> Result<T, i32>
    where
        T: Clone,
    {
        loop {
            // Scope checks precede the result lock, matching execution teardown order.
            // scope 检查先于结果锁，与 execution 清理锁顺序一致。
            if let Some(errno) = termination() {
                return Err(errno);
            }
            let result = self.result.lock().map_err(|_| -libc::EIO)?;
            if self.cancel.is_cancelled() {
                return Err(-libc::EBADF);
            }
            if let Some(value) = result.as_ref() {
                return Ok(value.clone());
            }
            if nonblocking {
                return Err(-libc::EAGAIN);
            }
            drop(
                self.ready
                    .wait_timeout(result, Duration::from_millis(100))
                    .map_err(|_| -libc::EIO)?,
            );
        }
    }
}

/// A completion endpoint cannot keep the FD table or VM alive.
/// 完成端点不会延长 FD 表或 VM 的生命周期。
pub struct ResponsePublisher<T> {
    table: Weak<FdTable>,
    fd: i32,
    state: Arc<ResponseState<T>>,
}

impl<T> ResponsePublisher<T> {
    pub fn new(table: &Arc<FdTable>, fd: i32, state: Arc<ResponseState<T>>) -> Self {
        Self {
            table: Arc::downgrade(table),
            fd,
            state,
        }
    }

    pub fn complete(self, value: T, failed: bool) {
        let Some(table) = self.table.upgrade() else {
            return;
        };
        let Some(entry) = table.get(self.fd) else {
            return;
        };
        {
            let Ok(mut entry) = entry.lock() else {
                return;
            };
            let mut result = self.state.result.lock().unwrap();
            if entry.closed || self.state.cancel.is_cancelled() || result.is_some() {
                return;
            }
            *result = Some(value);
            entry.poll_mask = if failed {
                PollEvents::IN.or(PollEvents::ERR)
            } else {
                PollEvents::IN
            };
            self.state.ready.notify_all();
        }
        table.notify_watchers(self.fd);
    }
}
