//! First activation must not reinterpret existing content as garbage.
//! 首次激活不得将已有内容重新解释为垃圾。
use super::{
    config::{ContentStorage, ProjectFsConfig},
    service::ProjectFileSystem,
};
use crate::{
    sms::{projects::ProjectRepository, task_repository::TaskRepository},
    storage::kv::{KvStore, MemoryKvStore},
};
use std::sync::Arc;
use tonic::Code;

async fn open(
    config: ProjectFsConfig,
    kv: Arc<MemoryKvStore>,
) -> Result<Arc<ProjectFileSystem>, tonic::Status> {
    ProjectFileSystem::new(
        config,
        kv.clone(),
        Arc::new(ProjectRepository::new(kv.clone())),
        Arc::new(TaskRepository::new(kv)),
    )
    .await
}

#[tokio::test]
async fn first_activation_refuses_existing_content_without_mutation() {
    // Both recognizable content and arbitrary legacy files must survive.
    // 可识别内容与任意旧文件都必须保留。
    for relative in [
        "00000000-0000-0000-0000-000000000001/content/00000000-0000-0000-0000-000000000002",
        "legacy.bin",
    ] {
        let disk = tempfile::tempdir().unwrap();
        let path = disk.path().join(relative);
        tokio::fs::create_dir_all(path.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&path, b"preserve\0old\n").await.unwrap();
        let kv = Arc::new(MemoryKvStore::new());
        kv.put(&"unrelated".into(), &b"keep\0\n".to_vec())
            .await
            .unwrap();
        let config = ProjectFsConfig {
            storage: ContentStorage::Local {
                root: disk.path().display().to_string(),
            },
            ..Default::default()
        };
        let result = open(config, kv.clone()).await;
        assert!(matches!(result, Err(ref e) if e.code() == Code::FailedPrecondition));
        assert_eq!(tokio::fs::read(path).await.unwrap(), b"preserve\0old\n");
        assert_eq!(kv.get(&"project:fs:layout".into()).await.unwrap(), None);
        assert_eq!(kv.count().await.unwrap(), 1);
        assert_eq!(
            kv.get(&"unrelated".into()).await.unwrap(),
            Some(b"keep\0\n".to_vec())
        );
    }
}

#[tokio::test]
async fn activated_layout_reopens_with_content_and_reclaims_only_orphans() {
    let disk = tempfile::tempdir().unwrap();
    let config = ProjectFsConfig {
        storage: ContentStorage::Local {
            root: disk.path().display().to_string(),
        },
        ..Default::default()
    };
    let kv = Arc::new(MemoryKvStore::new());
    let fs = open(config.clone(), kv.clone()).await.unwrap();
    let project = fs.projects.create("safe", "", "").await.unwrap();
    let access = fs.resolve_access_context(&project.project_id, "", "test").await.unwrap();
    let fd = fs.open(&access, "/live", "create", None).await.unwrap();
    fs.write(&access, &fd.handle_id, 0, b"live\0\n")
        .await
        .unwrap();
    fs.close(&access, &fd.handle_id).await.unwrap();
    fs.content
        .put(
            &access.project,
            &uuid::Uuid::new_v4().to_string(),
            bytes::Bytes::from_static(b"orphan"),
        )
        .await
        .unwrap();
    drop(fs);
    let fs = open(config, kv).await.unwrap();
    assert_eq!(fs.collect_garbage().await.unwrap(), 1);
    let fd = fs.open(&access, "/live", "read", None).await.unwrap();
    assert_eq!(
        fs.read(&access, &fd.handle_id, 0, 16)
            .await
            .unwrap()
            .as_ref(),
        b"live\0\n"
    );
}
