//! Durable write controls and direct immutable uploads.
//! 持久写控制与不可变内容直传。
use super::{
    runtime::{LocalWriteSession, LocalWriteState, WriteAdmission, MAX_LIFETIME},
    timed, TaskFilesClient, WriteResult,
};
use crate::proto::sms::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tonic::{Request, Status};

impl TaskFilesClient {
    pub(super) async fn open_write(
        &self,
        path: &str,
        mode: FsOpenMode,
        expected: Option<u64>,
    ) -> Result<FsOpenResponse, Status> {
        self.open_admitted(path, mode, expected, self.runtime.admit(&self.owner)?)
            .await
    }

    /// One deadline covers settings, Begin and every append range, without renewal.
    /// 同一截止时间覆盖设置、Begin 及所有追加读取，续租不能延长它。
    pub(super) async fn open_admitted(
        &self,
        path: &str,
        mode: FsOpenMode,
        expected: Option<u64>,
        slot: WriteAdmission,
    ) -> Result<FsOpenResponse, Status> {
        let deadline = tokio::time::Instant::from_std(slot.created + MAX_LIFETIME);
        tokio::select! {
            biased;
            _ = self.owner.cancel.cancelled() => Err(Status::cancelled("Execution files cancelled")),
            _ = tokio::time::sleep_until(deadline) => Err(Status::deadline_exceeded("Local write open deadline exceeded")),
            result = self.begin_local(path, mode, expected, slot) => result,
        }
    }

    async fn begin_local(
        &self,
        path: &str,
        mode: FsOpenMode,
        expected: Option<u64>,
        slot: WriteAdmission,
    ) -> Result<FsOpenResponse, Status> {
        let settings = self.settings().await?;
        let limit = usize::try_from(settings.max_write_buffer_bytes.min(16 * 1024 * 1024))
            .map_err(|_| Status::out_of_range("EFBIG"))?;
        let id = uuid::Uuid::new_v4().to_string();
        let session = self
            .client
            .clone()
            .begin_write(timed(FsBeginWriteRequest {
                identity: Some(self.identity.clone()),
                write_id: id.clone(),
                path: path.into(),
                mode: mode as i32,
                expected_content_revision: expected,
            }))
            .await?
            .into_inner();
        let handle = FsWriteHandle {
            identity: Some(self.identity.clone()),
            project_id: session.project_id,
            write_id: id.clone(),
        };
        let mut cleanup = OpenCleanup {
            client: self.clone(),
            handle: Some(handle.clone()),
            slot: Some(slot),
        };
        self.owner.projects.lock().insert(handle.project_id.clone());
        self.owner.touch();
        let entry = session
            .entry
            .ok_or_else(|| Status::data_loss("Missing write entry"))?;
        let offset = if mode == FsOpenMode::Append {
            entry.size
        } else {
            0
        };
        let buffer = self
            .load_append_base(&handle, offset, limit, settings.max_transfer_bytes)
            .await?;
        self.runtime.insert(Arc::new(LocalWriteSession::new(
            handle,
            self.endpoint.clone(),
            buffer,
            cleanup.slot.take().expect("Opening owns admission"),
            self.owner.clone(),
        )))?;
        cleanup.handle = None;
        Ok(FsOpenResponse {
            handle_id: id,
            offset,
            entry: Some(entry),
            close_timeout_secs: settings.close_timeout_secs,
        })
    }

    pub(super) async fn write_local(
        &self,
        id: &str,
        offset: u64,
        data: &[u8],
    ) -> Result<WriteResult, Status> {
        if data.len() > 65536 {
            return Err(Status::invalid_argument("Write exceeds transfer limit"));
        }
        let write = self.runtime.get(&self.identity, &self.endpoint, id)?;
        self.renew(&write).await?;
        let mut state = write.state.lock();
        let LocalWriteState::Open(buffer) = &mut *state else {
            return Err(Status::failed_precondition("Write is frozen or terminal"));
        };
        Ok(WriteResult {
            next_offset: buffer.write(offset, data)?,
        })
    }

    async fn renew(&self, write: &LocalWriteSession) -> Result<(), Status> {
        let mut renewed = write.renewed.lock().await;
        if renewed.elapsed() >= Duration::from_secs(30) {
            self.client
                .clone()
                .renew_write(timed(write.handle.clone()))
                .await?;
            *renewed = Instant::now();
        }
        Ok(())
    }

    pub(super) async fn close_write(
        &self,
        write: Arc<LocalWriteSession>,
        timeout_secs: u64,
    ) -> Result<FsEntry, Status> {
        tokio::select! {
            _ = write.cancel.cancelled() => Err(Status::cancelled("Write cancelled")),
            result = async {
                let _close = write.close.lock().await;
                if let LocalWriteState::Committed(entry) = &*write.state.lock() {
                    return Ok(entry.clone());
                }
                // Freeze before any network call so even a lost status response forbids writes.
                // 网络调用前冻结，查询响应丢失时也禁止继续写入。
                let frozen = write.freeze()?;
                let status = self.client.clone().get_write_status(timed(write.handle.clone())).await?.into_inner();
                let entry = if status.state == FsWriteState::Committed as i32 {
                    status.entry.ok_or_else(|| Status::data_loss("Missing committed result"))?
                } else {
                    match FsWriteState::try_from(status.state) {
                        Ok(FsWriteState::Open | FsWriteState::Prepared) => {}
                        Ok(FsWriteState::Conflict) => return Err(Status::aborted("File content or target version conflict")),
                        _ => return Err(Status::failed_precondition("Write is terminal")),
                    }
                    let prepared = self.client.clone().prepare_upload(timed(FsPrepareUploadRequest {
                        handle: Some(write.handle.clone()), size: frozen.bytes.len() as u64,
                        sha256: frozen.sha256.to_vec(), content_type: "application/octet-stream".into(),
                    })).await?.into_inner();
                    let ticket = prepared.ticket.ok_or_else(|| Status::data_loss("Missing upload ticket"))?;
                    put(ticket, frozen.bytes.clone()).await?;
                    let mut request = Request::new(write.handle.clone());
                    request.set_timeout(Duration::from_secs(timeout_secs.saturating_add(10)));
                    self.client.clone().commit_write(request).await?.into_inner()
                };
                *write.state.lock() = LocalWriteState::Committed(entry.clone());
                Ok(entry)
            } => result,
        }
    }
}

/// A dropped opening future aborts known sessions; unknown Begin outcomes expire remotely.
/// 打开 future 被丢弃时取消已知会话，未知 Begin 结果由远端过期回收。
struct OpenCleanup {
    client: TaskFilesClient,
    handle: Option<FsWriteHandle>,
    slot: Option<WriteAdmission>,
}

impl Drop for OpenCleanup {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            let mut client = self.client.client.clone();
            let slot = self.slot.take();
            tokio::spawn(async move {
                // Cleanup retains admission so failed opens cannot spawn unbounded RPCs.
                // 清理保留准入名额，避免失败打开产生无界 RPC。
                let _slot = slot;
                let _ = client.abort_write(timed(handle)).await;
            });
        }
    }
}

async fn put(ticket: FsUploadTicket, bytes: bytes::Bytes) -> Result<(), Status> {
    if ticket.expires_in_secs == 0 {
        return Err(Status::failed_precondition("Upload ticket expired"));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(ticket.expires_in_secs.min(120)))
        .build()
        .map_err(|_| Status::unavailable("Upload transport unavailable"))?;
    let mut request = client.put(ticket.url).body(bytes);
    for (name, value) in ticket.headers {
        request = request.header(name, value);
    }
    // Lost responses and conditional failures require HEAD verification, never blind success.
    // 响应丢失和条件失败都交由 HEAD 校验，绝不直接判成功。
    let _ = request.send().await;
    Ok(())
}
