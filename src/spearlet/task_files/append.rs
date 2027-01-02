//! Assemble the pinned append base inside the caller's fixed opening deadline.
//! 在调用方固定的打开期限内拼接受保护的追加基础内容。
use super::{buffer::Buffer, timed, TaskFilesClient};
use crate::proto::sms::{FsReadWriteBaseRequest, FsWriteHandle};
use std::time::{Duration, Instant};
use tonic::Status;

impl TaskFilesClient {
    /// Renewal keeps the remote lease live; it never extends local admission.
    /// 续租只保持远端会话存活，不延长本地准入期限。
    pub(super) async fn load_append_base(
        &self,
        handle: &FsWriteHandle,
        size: u64,
        limit: usize,
        max_transfer_bytes: u32,
    ) -> Result<Buffer, Status> {
        if size > limit as u64 {
            return Err(Status::out_of_range("EFBIG"));
        }
        let mut buffer = Buffer::new(self.runtime.budget.clone(), limit);
        let chunk = max_transfer_bytes.min(65536);
        if chunk == 0 {
            return Err(Status::failed_precondition("Invalid transfer limit"));
        }
        let mut renewed = Instant::now();
        let mut position = 0;
        while position < size {
            if renewed.elapsed() >= Duration::from_secs(30) {
                self.client
                    .clone()
                    .renew_write(timed(handle.clone()))
                    .await?;
                renewed = Instant::now();
            }
            let length = (size - position).min(chunk as u64) as u32;
            let data = self
                .client
                .clone()
                .read_write_base(timed(FsReadWriteBaseRequest {
                    handle: Some(handle.clone()),
                    offset: position,
                    length,
                }))
                .await?
                .into_inner()
                .data;
            if data.len() != length as usize {
                return Err(Status::data_loss("Invalid append base range"));
            }
            position = buffer.write(position, &data)?;
        }
        Ok(buffer)
    }
}
