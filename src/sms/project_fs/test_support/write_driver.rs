//! Test driver using the real Spearlet buffer, gRPC controls and direct PUT.
//! 测试驱动使用真实 Spearlet 缓冲、gRPC 控制及直传 PUT。
//! Test-only convenience API, not an SMS byte-writing implementation.
//! 仅供测试使用的便捷 API，不是 SMS 字节写入实现。
use super::{
    service::ProjectFileSystem,
    types::OpenFile,
    types::{FileInfo, FsAccessContext},
    ProjectFsRpc,
};
use crate::{
    proto::sms::*,
    spearlet::task_files::{ProjectFilesRuntime, TaskFilesClient},
};
use std::{collections::HashMap, ops::Deref, sync::Arc};
use tokio_util::sync::CancellationToken;
use tonic::Status;

pub(crate) struct WriteTestDriver {
    pub sms: Arc<ProjectFileSystem>,
    pub runtime: Arc<ProjectFilesRuntime>,
    rpc: tokio::sync::OnceCell<(String, CancellationToken, tokio::task::JoinHandle<()>)>,
    clients: tokio::sync::Mutex<HashMap<(String, Option<String>, String), TaskFilesClient>>,
    #[cfg(feature = "sms-rustfs")]
    pub upload_server: Option<super::repository::commit_test_support::TestUploadServer>,
}

impl Deref for WriteTestDriver {
    type Target = ProjectFileSystem;
    fn deref(&self) -> &Self::Target {
        &self.sms
    }
}

impl Drop for WriteTestDriver {
    fn drop(&mut self) {
        if let Some((_, shutdown, _)) = self.rpc.get() {
            shutdown.cancel();
        }
    }
}

impl WriteTestDriver {
    pub fn new(sms: Arc<ProjectFileSystem>, total: usize) -> Arc<Self> {
        Arc::new(Self {
            runtime: Arc::new(ProjectFilesRuntime::new(total, sms.config.max_handles)),
            sms,
            rpc: tokio::sync::OnceCell::new(),
            clients: Default::default(),
            #[cfg(feature = "sms-rustfs")]
            upload_server: None,
        })
    }

    pub async fn client(&self, access: &FsAccessContext) -> TaskFilesClient {
        let (endpoint, _, _) = self
            .rpc
            .get_or_init(|| async {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let endpoint = listener.local_addr().unwrap().to_string();
                let rpc = ProjectFsRpc(self.sms.clone());
                let shutdown = CancellationToken::new();
                let stopping = shutdown.clone();
                let server = tokio::spawn(async move {
                    tonic::transport::Server::builder()
                        .add_service(
                            project_file_system_service_server::ProjectFileSystemServiceServer::new(
                                rpc,
                            ),
                        )
                        .serve_with_incoming_shutdown(
                            tokio_stream::wrappers::TcpListenerStream::new(listener),
                            stopping.cancelled(),
                        )
                        .await
                        .unwrap();
                });
                (endpoint, shutdown, server)
            })
            .await;
        let principal = access.task.as_ref().map_or_else(
            || fs_identity::Principal::ProjectId(access.project.clone()),
            |id| fs_identity::Principal::TaskId(id.clone()),
        );
        // Retain execution identity until explicit owner cleanup.
        // 保留执行身份直到显式清理 owner。
        self.clients
            .lock()
            .await
            .entry((
                access.project.clone(),
                access.task.clone(),
                access.owner.clone(),
            ))
            .or_insert_with(|| {
                TaskFilesClient::for_test(
                    endpoint,
                    FsIdentity {
                        principal: Some(principal),
                        owner: access.owner.clone(),
                    },
                    self.runtime.clone(),
                )
            })
            .clone()
    }

    pub async fn open(
        &self,
        access: &FsAccessContext,
        path: &str,
        mode: &str,
        expected: Option<u64>,
    ) -> Result<OpenFile, Status> {
        if mode == "read" {
            return self.sms.open(access, path, mode, expected).await;
        }
        let mode = match mode {
            "create" => FsOpenMode::Create,
            "replace" => FsOpenMode::Replace,
            "append" => FsOpenMode::Append,
            _ => return Err(Status::invalid_argument("Invalid filesystem open mode")),
        };
        let opened = self.client(access).await.open(path, mode, expected).await?;
        Ok(OpenFile {
            handle_id: opened.handle_id,
            offset: opened.offset,
            entry: entry(opened.entry.unwrap()),
        })
    }

    pub async fn write(
        &self,
        access: &FsAccessContext,
        id: &str,
        offset: u64,
        bytes: &[u8],
    ) -> Result<u64, Status> {
        Ok(self
            .client(access)
            .await
            .write(id, offset, bytes.to_vec())
            .await?
            .next_offset)
    }

    pub async fn close(&self, access: &FsAccessContext, id: &str) -> Result<FileInfo, Status> {
        Ok(entry(
            self.client(access)
                .await
                .close(id, self.config.close_timeout_secs)
                .await?,
        ))
    }

    pub async fn prepare(&self, access: &FsAccessContext, id: &str) {
        self.client(access).await.prepare_for_test(id).await;
    }

    /// Commit an already uploaded object, without another Prepare mutation.
    /// 提交已上传对象，不再产生 Prepare 修改。
    pub async fn commit(&self, access: &FsAccessContext, id: &str) -> Result<FileInfo, Status> {
        Ok(entry(
            self.client(access)
                .await
                .commit_for_test(&access.project, id)
                .await?,
        ))
    }

    pub async fn cleanup_owner(&self, access: &FsAccessContext) {
        self.client(access).await.abort_owner().await.unwrap();
        self.clients.lock().await.remove(&(
            access.project.clone(),
            access.task.clone(),
            access.owner.clone(),
        ));
    }

    pub async fn abort(&self, access: &FsAccessContext, id: &str) -> Result<(), Status> {
        self.client(access).await.abort(id).await.map(|_| ())
    }

    /// Await server destruction before reopening RocksDB in this process.
    /// 同进程重开 RocksDB 前等待服务析构。
    pub async fn shutdown(&mut self) {
        self.clients.get_mut().clear();
        if let Some((_, shutdown, server)) = self.rpc.take() {
            shutdown.cancel();
            tokio::time::timeout(std::time::Duration::from_secs(5), server)
                .await
                .unwrap()
                .unwrap();
        }
    }
}

fn entry(value: FsEntry) -> FileInfo {
    FileInfo {
        id: value.id,
        path: value.path,
        kind: if value.kind == FsEntryKind::Directory as i32 {
            "directory"
        } else {
            "file"
        },
        size: value.size,
        revision: value.revision,
        content_revision: value.content_revision,
        content_type: value.content_type,
    }
}
