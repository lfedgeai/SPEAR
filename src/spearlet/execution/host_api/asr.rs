//! Buffered file ASR using the shared request/response FD and epoll model.
//! 文件 ASR 复用请求/响应 FD 与 epoll 模型。

use super::DefaultHostApi;
use crate::spearlet::execution::ai::audio::{AudioFile, MAX_AUDIO_BYTES};
use crate::spearlet::execution::ai::ir::{
    AiRequest, Operation, Payload, Requirements, RoutingHints, SpeechToTextPayload,
};
use crate::spearlet::execution::hostcall::asr::{AsrOptions, AsrRequestState};
use crate::spearlet::execution::hostcall::response::{ResponsePublisher, ResponseState};
use crate::spearlet::execution::hostcall::types::{FdEntry, FdFlags, FdInner, FdKind, PollEvents};
use std::sync::Arc;
use std::time::Duration;

/// Replace the complete typed option set; flags/status belong to spear_fd_ctl.
/// 替换完整的强类型选项；flags/status 由 spear_fd_ctl 管理。
pub const ASR_CTL_SET_OPTIONS: i32 = 1;

impl DefaultHostApi {
    pub fn asr_create(&self) -> i32 {
        if let Some(stop) = self.read_wasm_termination_request() {
            return stop.errno;
        }
        self.alloc_execution_fd(FdEntry {
            kind: FdKind::AsrRequest,
            flags: FdFlags::EMPTY,
            poll_mask: PollEvents::OUT,
            watchers: Default::default(),
            closed: false,
            inner: FdInner::AsrRequest(AsrRequestState::default()),
        })
        .unwrap_or_else(|errno| errno)
    }

    pub fn asr_write(&self, fd: i32, bytes: &[u8]) -> i32 {
        let result = self.with_asr_request(fd, |state| {
            if bytes.len() > MAX_AUDIO_BYTES.saturating_sub(state.audio.len()) {
                return Err(-libc::EFBIG);
            }
            state.audio.extend_from_slice(bytes);
            Ok(bytes.len() as i32)
        });
        result.unwrap_or_else(|e| e)
    }

    pub fn asr_ctl(&self, fd: i32, cmd: i32, bytes: &[u8]) -> i32 {
        if cmd != ASR_CTL_SET_OPTIONS || bytes.len() > 4096 {
            return -libc::EINVAL;
        }
        let result = self.with_asr_request(fd, |state| {
            let options: AsrOptions = serde_json::from_slice(bytes).map_err(|_| -libc::EINVAL)?;
            options.timeout_ms()?;
            state.options = Some(options);
            Ok(0)
        });
        result.unwrap_or_else(|e| e)
    }

    fn with_asr_request<T>(
        &self,
        fd: i32,
        f: impl FnOnce(&mut AsrRequestState) -> Result<T, i32>,
    ) -> Result<T, i32> {
        if let Some(stop) = self.read_wasm_termination_request() {
            return Err(stop.errno);
        }
        let entry = self.fd_table.get(fd).ok_or(-libc::EBADF)?;
        let mut entry = entry.lock().map_err(|_| -libc::EIO)?;
        if entry.closed {
            return Err(-libc::EBADF);
        }
        let FdInner::AsrRequest(state) = &mut entry.inner else {
            return Err(-libc::EBADF);
        };
        if state.sent {
            return Err(-libc::EALREADY);
        }
        let result = f(state);
        entry.poll_mask = if state.sent || state.audio.len() == MAX_AUDIO_BYTES {
            PollEvents::EMPTY
        } else {
            PollEvents::OUT
        };
        result
    }

    /// One request can be sent once. Ownership transfers before scheduling.
    /// 每个请求只允许发送一次，在调度前转移输入所有权。
    pub fn asr_send(&self, fd: i32, flags: i32) -> Result<i32, i32> {
        if flags != 0 {
            return Err(-libc::EINVAL);
        }
        let (options, audio) = self.with_asr_request(fd, |state| {
            let options = state.options.clone().ok_or(-libc::EINVAL)?;
            let audio = AudioFile {
                format: options.format,
                bytes: std::mem::take(&mut state.audio),
            };
            if audio.validate().is_err() {
                state.audio = audio.bytes;
                return Err(-libc::EINVAL);
            }
            state.sent = true;
            Ok((options, audio))
        })?;
        let timeout = options.timeout_ms()?;
        let mut request = AiRequest {
            version: 1,
            request_id: uuid::Uuid::new_v4().to_string(),
            operation: Operation::SpeechToText,
            meta: Default::default(),
            routing: RoutingHints {
                backend: options.backend,
                ..Default::default()
            },
            requirements: Requirements {
                required_transports: vec!["http".into()],
                ..Default::default()
            },
            timeout_ms: Some(timeout),
            payload: Payload::SpeechToText(SpeechToTextPayload {
                model: options.model,
                sample_rate: None,
                audio: Some(audio),
            }),
            extra: Default::default(),
        };
        if let Some(parameters) = options.parameters {
            request.extra.insert(
                "asr_parameters".into(),
                serde_json::to_value(parameters).map_err(|_| -libc::EINVAL)?,
            );
        }
        if let Some(execution_id) = self.resolved_execution_id() {
            request.meta.insert("execution_id".into(), execution_id);
        }
        let engine = self.ai_engine_holder.get();
        let state = Arc::new(ResponseState::default());
        let response_fd = self.alloc_execution_fd(FdEntry {
            kind: FdKind::AsrResponse,
            flags: FdFlags::EMPTY,
            poll_mask: PollEvents::EMPTY,
            watchers: Default::default(),
            closed: false,
            inner: FdInner::AsrResponse(state.clone()),
        })?;
        let publisher = ResponsePublisher::new(&self.fd_table, response_fd, state.clone());
        let cancelled = self.execution_cancellation(state.cancel.clone());
        let accepted = self.execution_scope.read().tasks.spawn(
            &self.task_runtime,
            cancelled,
            Some(Duration::from_millis(timeout)),
            async move { engine.invoke(&request).await },
            move |result| {
                let (bytes, failed) = super::asr_response::encode(result);
                publisher.complete(bytes, failed);
            },
        );
        if !accepted {
            self.fd_table.close(response_fd);
            return Err(-libc::ECANCELED);
        }
        Ok(response_fd)
    }

    pub fn asr_recv(&self, fd: i32) -> Result<Vec<u8>, i32> {
        let entry = self.fd_table.get(fd).ok_or(-libc::EBADF)?;
        let (state, nonblocking) = {
            let entry = entry.lock().map_err(|_| -libc::EIO)?;
            if entry.closed {
                return Err(-libc::EBADF);
            }
            let FdInner::AsrResponse(state) = &entry.inner else {
                return Err(-libc::EBADF);
            };
            (state.clone(), entry.flags.contains(FdFlags::O_NONBLOCK))
        };
        state.recv(nonblocking, || {
            self.read_wasm_termination_request().map(|stop| stop.errno)
        })
    }

    pub fn asr_close(&self, fd: i32) -> i32 {
        let Some(entry) = self.fd_table.get(fd) else {
            return -libc::EBADF;
        };
        {
            let Ok(entry) = entry.lock() else {
                return -libc::EIO;
            };
            if entry.closed || !matches!(entry.kind, FdKind::AsrRequest | FdKind::AsrResponse) {
                return -libc::EBADF;
            }
        }
        self.fd_table.close(fd)
    }
}
