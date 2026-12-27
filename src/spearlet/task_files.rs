//! Execution-owned ProjectFS transport for MCP and Wasm / MCP 与 Wasm 的执行级 ProjectFS 传输。
use crate::proto::sms::{project_file_system_service_client::ProjectFileSystemServiceClient, *};
use crate::spearlet::{config::SpearletConfig, sms_connector::sms_channel_lazy};
use tonic::{transport::Channel, Request, Status};

#[derive(Clone, Debug)]
pub(crate) struct TaskFilesClient {
    client: ProjectFileSystemServiceClient<Channel>,
    identity: FsIdentity,
}

impl TaskFilesClient {
    /// Identity comes only from runtime context / 身份仅来自运行时上下文
    pub(crate) fn new(
        config: Option<&SpearletConfig>,
        task_id: Option<&str>,
        execution_id: Option<&str>,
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
        Ok(Self {
            client: ProjectFileSystemServiceClient::new(channel),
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
    ) -> Result<FsWriteResponse, Status> {
        Ok(self
            .client
            .clone()
            .write(timed(FsWriteRequest {
                handle: Some(self.handle_request(handle_id)),
                offset,
                data,
            }))
            .await?
            .into_inner())
    }

    /// Close has the server's upload budget plus transport grace; retry this handle on uncertainty.
    /// close 使用服务端上传预算加传输宽限；结果未知时重试同一句柄。
    pub(crate) async fn close(&self, handle_id: &str, timeout_secs: u64) -> Result<FsEntry, Status> {
        let mut request = Request::new(self.handle_request(handle_id));
        request.set_timeout(std::time::Duration::from_secs(
            timeout_secs.saturating_add(10),
        ));
        Ok(self.client.clone().close(request).await?.into_inner())
    }

    pub(crate) async fn abort(&self, handle_id: &str) -> Result<FsOperationResult, Status> {
        Ok(self
            .client
            .clone()
            .abort(timed(self.handle_request(handle_id)))
            .await?
            .into_inner())
    }

    pub(crate) async fn abort_owner(&self) -> Result<(), Status> {
        self.client
            .clone()
            .abort_owner(timed(self.identity.clone()))
            .await?;
        Ok(())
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
