//! Real filesystem fixture with isolated metadata and bytes / 元数据和内容均隔离的真实文件系统夹具。
//! Test-only module, excluded from normal builds / 测试专用模块，不进入正常构建。
use super::{
    config::{ContentStorage, ProjectFsConfig},
    repository::PublicationGuards,
    service::ProjectFileSystem,
    types::{FileInfo, FsAccessContext},
};
use crate::{
    sms::{projects::ProjectRepository, task_repository::TaskRepository},
    storage::kv::{KvStore, MemoryKvStore},
};
use std::sync::Arc;

pub(crate) struct Fixture {
    pub fs: Arc<super::write_fixture::WriteTestDriver>,
    pub admin: FsAccessContext,
    pub tasks: Arc<TaskRepository>,
    pub config: ProjectFsConfig,
    pub disk: tempfile::TempDir,
    #[cfg(feature = "sms-rustfs")]
    pub(super) upload_server: Option<super::repository::commit_test_support::TestUploadServer>,
}

impl Fixture {
    /// Exercise the production owner-cleanup RPC, including saved principal matching.
    /// 验证生产 owner 清理 RPC，包括已保存身份的匹配。
    pub async fn abort_owner(&self, access: &FsAccessContext) {
        self.fs.cleanup_owner(access).await;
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
        let rpc = super::ProjectFsRpc(fixture.fs.sms.clone());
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
        let admin = fs
            .resolve_access_context(&project.project_id, "", "admin")
            .await
            .unwrap();
        let fixture = Self {
            fs: super::write_fixture::WriteTestDriver::new(fs, total),
            admin,
            tasks,
            config,
            disk,
            #[cfg(feature = "sms-rustfs")]
            upload_server: None,
        };
        #[cfg(feature = "sms-rustfs")]
        let fixture = {
            let mut fixture = fixture;
            fixture.upload_server = Some(
                super::repository::commit_test_support::TestUploadServer::install(&mut fixture)
                    .await,
            );
            fixture
        };
        fixture
    }

    /// Seed metadata/read scenarios; writer tests must use the real direct-upload client.
    /// 仅为元数据和读取场景预置数据；写入测试必须使用真实直传客户端。
    pub async fn create(&self, path: &str, data: &[u8]) -> FileInfo {
        seed_file(&self.fs.sms, &self.admin, path, data).await
    }

    pub async fn bytes(&self, path: &str) -> Vec<u8> {
        let fd = self.fs.open(&self.admin, path, "read", None).await.unwrap();
        let bytes = self
            .fs
            .read(&self.admin, &fd.handle_id, 0, 65536)
            .await
            .unwrap()
            .to_vec();
        self.fs
            .close_read(&self.admin, &fd.handle_id)
            .await
            .unwrap();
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
        self.fs
            .resolve_access_context("", id, "execution-1")
            .await
            .unwrap()
    }
}

/// Seed read fixtures through metadata, not a substitute write transport.
/// 经元数据准备读测试数据，不作为替代写入传输。
pub(super) async fn seed_file(
    fs: &ProjectFileSystem,
    access: &FsAccessContext,
    path: &str,
    data: &[u8],
) -> FileInfo {
    use super::{
        lock_plan::Operation,
        model::{Entry, Node},
        types::info,
    };
    let membership = fs.projects.membership.clone().read_owned().await;
    let guard = fs
        .coordinate(&access.project, Operation::Create(path))
        .await
        .unwrap();
    let (parent, name) = fs.repo.destination(&access.project, path).await.unwrap();
    let content_key = uuid::Uuid::new_v4().to_string();
    fs.content
        .put(&access.project, &content_key, data.to_vec().into())
        .await
        .unwrap();
    let mut node = Node::new(
        parent,
        name,
        Entry::File {
            content_key: content_key.clone(),
            size: data.len() as u64,
            content_type: "application/octet-stream".into(),
            content_revision: 1,
        },
    );
    node.last_commit_id = content_key;
    fs.repo
        .create_node(
            &access.project,
            &node,
            PublicationGuards {
                _membership: membership,
                _domains: guard,
                _task_access: None,
            },
        )
        .await
        .unwrap();
    info(path, Some(&node))
}
