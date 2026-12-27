//! Real filesystem fixture with isolated metadata and bytes / 元数据和内容均隔离的真实文件系统夹具。
use super::{
    config::{ContentStorage, ProjectFsConfig},
    service::{FsAccessContext, FileInfo, ProjectFileSystem},
};
use crate::{
    sms::{projects::ProjectRepository, task_repository::TaskRepository},
    storage::kv::{KvStore, MemoryKvStore},
};
use std::sync::Arc;

pub(crate) struct Fixture {
    pub fs: Arc<ProjectFileSystem>,
    pub admin: FsAccessContext,
    pub tasks: Arc<TaskRepository>,
    pub config: ProjectFsConfig,
    pub disk: tempfile::TempDir,
}

impl Fixture {
    /// Exercise the production owner-cleanup RPC, including saved principal matching.
    /// 验证生产 owner 清理 RPC，包括已保存身份的匹配。
    pub async fn abort_owner(&self, access: &FsAccessContext) {
        use crate::proto::sms::{
            fs_identity::Principal, project_file_system_service_server::ProjectFileSystemService,
            FsIdentity,
        };
        let principal = access.task.as_ref().map_or_else(
            || Principal::ProjectId(access.project.clone()),
            |id| Principal::TaskId(id.clone()),
        );
        super::ProjectFsRpc(self.fs.clone())
            .abort_owner(tonic::Request::new(FsIdentity {
                principal: Some(principal),
                owner: access.owner.clone(),
            }))
            .await
            .unwrap();
    }

    /// Create an isolated project through the real repository / 通过真实仓储创建隔离项目。
    pub async fn project(&self, name: &str, parent: &str) -> String {
        self.fs
            .projects
            .create(name, "", parent)
            .await
            .unwrap()
            .project_id
    }

    /// Real runtime RPC fixture, without legacy Object grants / 真实运行时 RPC 夹具，不使用旧 Object 授权。
    pub async fn runtime() -> (
        Self,
        crate::spearlet::config::SpearletConfig,
        tokio::task::JoinHandle<()>,
    ) {
        let fixture = Self::new().await;
        fixture
            .task(&fixture.admin.project, "task-phase5-contract")
            .await;
        fixture.create("/input.bin", b"a\0b\n\xffz").await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = crate::spearlet::config::SpearletConfig {
            sms_grpc_addr: listener.local_addr().unwrap().to_string(),
            ..Default::default()
        };
        let rpc = super::ProjectFsRpc(fixture.fs.clone());
        let server = tokio::spawn(async move {
            tonic::transport::Server::builder()
                .add_service(crate::proto::sms::project_file_system_service_server::ProjectFileSystemServiceServer::new(rpc))
                .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
                .await.unwrap();
        });
        (fixture, config, server)
    }

    pub async fn new() -> Self {
        Self::with_kv(Arc::new(MemoryKvStore::new()), 16, 24).await
    }

    pub async fn with_kv(kv: Arc<dyn KvStore>, file_limit: usize, total: usize) -> Self {
        let disk = tempfile::tempdir().unwrap();
        let config = ProjectFsConfig {
            storage: ContentStorage::Local {
                root: disk.path().join("content").display().to_string(),
            },
            max_write_buffer_bytes: file_limit,
            max_total_buffer_bytes: total,
            max_depth: 3,
            max_handles: 16,
            ..Default::default()
        };
        let projects = Arc::new(ProjectRepository::new(kv.clone()));
        let project = projects.create("files", "", "").await.unwrap();
        let tasks = Arc::new(TaskRepository::new(kv.clone()));
        let fs = ProjectFileSystem::new(config.clone(), kv, projects, tasks.clone())
            .await
            .unwrap();
        let admin = fs.resolve_access_context(&project.project_id, "", "admin").await.unwrap();
        Self {
            fs,
            admin,
            tasks,
            config,
            disk,
        }
    }

    pub async fn create(&self, path: &str, data: &[u8]) -> FileInfo {
        let opened = self
            .fs
            .open(&self.admin, path, "create", None)
            .await
            .unwrap();
        self.fs
            .write(&self.admin, &opened.handle_id, 0, data)
            .await
            .unwrap();
        self.fs
            .close(&self.admin, &opened.handle_id)
            .await
            .unwrap()
    }

    pub async fn bytes(&self, path: &str) -> Vec<u8> {
        let fd = self.fs.open(&self.admin, path, "read", None).await.unwrap();
        let bytes = self
            .fs
            .read(&self.admin, &fd.handle_id, 0, 65536)
            .await
            .unwrap()
            .to_vec();
        self.fs.close(&self.admin, &fd.handle_id).await.unwrap();
        bytes
    }

    pub async fn task(&self, project: &str, id: &str) -> FsAccessContext {
        self.tasks
            .upsert_task(&crate::proto::sms::Task {
                task_id: id.into(),
                project_id: project.into(),
                status: crate::proto::sms::TaskStatus::Registered as i32,
                ..Default::default()
            })
            .await
            .unwrap();
        self.fs.resolve_access_context("", id, "execution-1").await.unwrap()
    }
}
