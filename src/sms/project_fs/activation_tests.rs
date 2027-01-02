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
async fn legacy_layout_is_rejected_without_metadata_or_content_mutation() {
    let disk = tempfile::tempdir().unwrap();
    let path = disk.path().join("legacy.bin");
    tokio::fs::write(&path, b"preserve\0old\n").await.unwrap();
    let kv = Arc::new(MemoryKvStore::new());
    let rows = [
        ("project:fs:layout", b"indexed-v1".as_slice()),
        ("project:fs:node:legacy:file", b"old-node\0\n".as_slice()),
        ("unrelated", b"keep\0\n".as_slice()),
    ];
    for (key, value) in rows {
        kv.put(&key.into(), &value.to_vec()).await.unwrap();
    }
    let config = ProjectFsConfig {
        storage: ContentStorage::Local {
            root: disk.path().display().to_string(),
        },
        ..Default::default()
    };
    // Reject before interpreting old rows or scheduling content reclamation.
    // 在解析旧记录或安排内容回收前拒绝启动。
    let error = open(config, kv.clone()).await.err().unwrap();
    assert_eq!(error.code(), Code::FailedPrecondition);
    assert_eq!(error.message(), "Unsupported ProjectFS metadata layout");
    assert_eq!(kv.count().await.unwrap(), rows.len());
    for (key, value) in rows {
        assert_eq!(kv.get(&key.into()).await.unwrap(), Some(value.to_vec()));
    }
    assert_eq!(tokio::fs::read(path).await.unwrap(), b"preserve\0old\n");
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-59", "status":"not_applicable",
            "source":"src/sms/project_fs/repository.rs:ProjectFsRepository::new; repository/barrier.rs:PublicationBarrier",
            "reason":"Construction uses fixed-size Arc<PublicationBarrier> and Arc<RwLock<()>> singletons, not a collection sized by request or metadata counts. value/page retain existing bounded KvStore calls; admission only clones a shared guard. No changed input-dependent capacity calculation."
        })
    );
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
    assert_eq!(
        kv.get(&"project:fs:layout".into()).await.unwrap(),
        Some(b"distributed-write-v1".to_vec())
    );
    let project = fs.projects.create("safe", "", "").await.unwrap();
    let access = fs
        .resolve_access_context(&project.project_id, "", "test")
        .await
        .unwrap();
    super::test_support::seed_file(&fs, &access, "/live", b"live\0\n").await;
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
