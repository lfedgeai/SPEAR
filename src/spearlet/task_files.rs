//! Execution-owned ProjectFS transport for MCP and Wasm / MCP 与 Wasm 的执行级 ProjectFS 传输。
use crate::proto::sms::{project_file_system_service_client::ProjectFileSystemServiceClient, *};
use crate::spearlet::{config::SpearletConfig, sms_connector::sms_channel_lazy};
use std::{collections::BTreeSet, sync::Arc};
use tonic::{transport::Channel, Request, Status};

mod append;
mod buffer;
mod runtime;
mod write;
pub use runtime::ProjectFilesRuntime;

/// Local transfer acknowledgement, never an SMS byte-write message.
/// 本地传输确认，不是 SMS 字节写消息。
#[derive(Debug, serde::Serialize)]
pub(crate) struct WriteResult {
    pub next_offset: u64,
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub(crate) struct TaskFilesClient {
    client: ProjectFileSystemServiceClient<Channel>,
    identity: FsIdentity,
    endpoint: String,
    runtime: Arc<ProjectFilesRuntime>,
    owner: Arc<runtime::ExecutionFileOwner>,
}

impl TaskFilesClient {
    /// Identity comes only from runtime context / 身份仅来自运行时上下文
    pub(crate) fn new(
        config: Option<&SpearletConfig>,
        task_id: Option<&str>,
        execution_id: Option<&str>,
        runtime: Arc<ProjectFilesRuntime>,
    ) -> Result<Self, Status> {
        let task_id = task_id
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| Status::permission_denied("Task identity is unavailable"))?;
        let owner = execution_id
            .filter(|id| !id.trim().is_empty() && id.len() <= 256)
            .ok_or_else(|| Status::permission_denied("Execution identity is unavailable"))?;
        let config =
            config.ok_or_else(|| Status::unavailable("SMS configuration is unavailable"))?;
        let channel = sms_channel_lazy(config)
            .map_err(|_| Status::unavailable("SMS endpoint is unavailable"))?;
        runtime.start_maintenance();
        Ok(Self {
            client: ProjectFileSystemServiceClient::new(channel),
            endpoint: config.sms_grpc_addr.clone(),
            owner: runtime.execution(&config.sms_grpc_addr, task_id, owner)?,
            runtime,
            identity: FsIdentity {
                principal: Some(fs_identity::Principal::TaskId(task_id.to_owned())),
                owner: owner.to_owned(),
            },
        })
    }

    pub(crate) async fn list(
        &self,
        path: &str,
        after_name: &str,
        limit: u32,
    ) -> Result<FsListResponse, Status> {
        let request = timed(FsListRequest {
            identity: Some(self.identity.clone()),
            path: path.to_owned(),
            after_name: after_name.to_owned(),
            limit,
        });
        Ok(self.client.clone().list(request).await?.into_inner())
    }

    pub(crate) async fn settings(&self) -> Result<FsSettings, Status> {
        Ok(self
            .client
            .clone()
            .settings(timed(FsSettingsRequest {
                identity: Some(self.identity.clone()),
                agent_writable: None,
            }))
            .await?
            .into_inner())
    }

    pub(crate) async fn stat(&self, path: &str) -> Result<FsEntry, Status> {
        Ok(self
            .client
            .clone()
            .stat(timed(self.path(path)))
            .await?
            .into_inner())
    }

    pub(crate) async fn mkdir(&self, path: &str) -> Result<FsEntry, Status> {
        Ok(self
            .client
            .clone()
            .mkdir(timed(self.path(path)))
            .await?
            .into_inner())
    }

    pub(crate) async fn remove(&self, path: &str) -> Result<FsOperationResult, Status> {
        Ok(self
            .client
            .clone()
            .remove(timed(self.path(path)))
            .await?
            .into_inner())
    }

    pub(crate) async fn move_entry(
        &self,
        path: &str,
        destination: &str,
    ) -> Result<FsEntry, Status> {
        Ok(self
            .client
            .clone()
            .r#move(timed(FsMoveRequest {
                identity: Some(self.identity.clone()),
                path: path.to_owned(),
                destination: destination.to_owned(),
            }))
            .await?
            .into_inner())
    }

    pub(crate) async fn open(
        &self,
        path: &str,
        mode: FsOpenMode,
        expected_revision: Option<u64>,
    ) -> Result<FsOpenResponse, Status> {
        if mode != FsOpenMode::Read {
            return self.open_write(path, mode, expected_revision).await;
        }
        Ok(self
            .client
            .clone()
            .open(timed(FsOpenRequest {
                identity: Some(self.identity.clone()),
                path: path.to_owned(),
                mode: mode as i32,
                expected_revision,
            }))
            .await?
            .into_inner())
    }

    pub(crate) async fn read(
        &self,
        handle_id: &str,
        offset: u64,
        length: u32,
    ) -> Result<FsReadResponse, Status> {
        Ok(self
            .client
            .clone()
            .read(timed(FsReadRequest {
                handle: Some(self.handle_request(handle_id)),
                offset,
                length,
            }))
            .await?
            .into_inner())
    }

    pub(crate) async fn write(
        &self,
        handle_id: &str,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<WriteResult, Status> {
        self.write_local(handle_id, offset, &data).await
    }

    /// Close has the server's upload budget plus transport grace; retry this handle on uncertainty.
    /// close 使用服务端上传预算加传输宽限；结果未知时重试同一句柄。
    pub(crate) async fn close(
        &self,
        handle_id: &str,
        timeout_secs: u64,
    ) -> Result<FsEntry, Status> {
        match self.runtime.get(&self.identity, &self.endpoint, handle_id) {
            Ok(write) => return self.close_write(write, timeout_secs).await,
            Err(error) if error.code() == tonic::Code::NotFound => {}
            Err(error) => return Err(error),
        }
        let mut request = Request::new(self.handle_request(handle_id));
        request.set_timeout(std::time::Duration::from_secs(
            timeout_secs.saturating_add(10),
        ));
        Ok(self.client.clone().close_read(request).await?.into_inner())
    }

    pub(crate) async fn abort(&self, handle_id: &str) -> Result<FsOperationResult, Status> {
        match self
            .runtime
            .cancel(&self.identity, &self.endpoint, handle_id)
        {
            Ok(write) => {
                // Keep retries on AbortWrite after failure or a dropped request future.
                // 请求失败或 future 被丢弃后，重试仍须进入 AbortWrite。
                self.client
                    .clone()
                    .abort_write(timed(write.handle.clone()))
                    .await?;
                self.runtime.remove(handle_id);
                return Ok(FsOperationResult { success: true });
            }
            Err(error) if error.code() == tonic::Code::NotFound => {}
            Err(error) => return Err(error),
        }
        Ok(self
            .client
            .clone()
            .abort(timed(self.handle_request(handle_id)))
            .await?
            .into_inner())
    }

    pub(crate) async fn abort_owner(&self) -> Result<(), Status> {
        // Fence pending opens before inspecting the registry; insert checks the same token.
        // 检查注册表前阻止在途打开操作，插入时会检查相同取消标记。
        self.owner.cancel.cancel();
        self.owner.touch();
        let writes = self.runtime.owner(&self.identity, &self.endpoint);
        let projects: BTreeSet<_> = self.owner.projects.lock().clone();
        // Release local admission before remote cleanup, even after Task deletion.
        // 即使 Task 已删除，也先释放本地准入再做远端清理。
        for write in writes {
            self.runtime.remove(&write.handle.write_id);
        }
        let mut first_error = None;
        for project_id in projects {
            match self
                .client
                .clone()
                .abort_write_owner(timed(FsWriteOwnerRequest {
                    identity: Some(self.identity.clone()),
                    project_id: project_id.clone(),
                }))
                .await
            {
                Ok(_) => {
                    self.owner.projects.lock().remove(&project_id);
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if let Err(error) = self
            .client
            .clone()
            .abort_owner(timed(self.identity.clone()))
            .await
        {
            first_error.get_or_insert(error);
        }
        first_error.map_or(Ok(()), Err)
    }

    fn path(&self, path: &str) -> FsPathRequest {
        FsPathRequest {
            identity: Some(self.identity.clone()),
            path: path.to_owned(),
        }
    }

    fn handle_request(&self, handle_id: &str) -> FsHandleRequest {
        FsHandleRequest {
            identity: Some(self.identity.clone()),
            handle_id: handle_id.to_owned(),
        }
    }
}

/// Bound slow storage/network waits at the common transport boundary / 在公共传输边界限制存储及网络等待
fn timed<T>(message: T) -> Request<T> {
    let mut request = Request::new(message);
    request.set_timeout(std::time::Duration::from_secs(10));
    request
}
