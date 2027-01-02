//! Startup allocation and permanent content identity fences.
//! 启动分配与永久内容身份栅栏。
use super::{test_kv::ObservedKv, *};
use crate::sms::project_fs::{
    service::ProjectFileSystem,
    test_support::Fixture,
    write_session::{FrozenUpload, WriteMode},
    writes::WriteChange,
};
use crate::storage::kv::{allocation_tests::measure, RocksDbKvStore};
use std::sync::atomic::Ordering;
use tonic::Code;

#[tokio::test]
async fn startup_session_allocation_ignores_upload_capacity() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
        .await
        .unwrap();
    f.fs.change_write(
        &f.admin,
        &id,
        WriteChange::Prepare(FrozenUpload {
            size: 4,
            sha256: [7; 32],
            content_type: "application/octet-stream".into(),
        }),
    )
    .await
    .unwrap();
    let metadata = kv.inner.scan_prefix("project:fs:").await.unwrap();
    let demand = metadata.len();
    assert!(demand > 1);
    let mut measurements = Vec::new();
    for (variant, limit) in [("control", 16), ("stress", 4096)] {
        let mut config = f.config.clone();
        config.max_write_buffer_bytes = limit;
        let sizing = config.max_write_buffer_bytes;
        let repo = ProjectFsRepository::new(kv.clone(), config);
        repo.initialize().await.unwrap();
        let (result, observed) = measure(repo.initialize()).await;
        result.unwrap();
        for allocation in ["allocation-66", "allocation-61"] {
            println!(
                "UT_ALLOCATION {}",
                serde_json::json!({
                    "id": allocation, "variant": variant,
                    "test": "startup_session_allocation_ignores_upload_capacity",
                    "demand": demand, "sizing": sizing,
                    "metric": "bytes", "observed": observed, "status": "completed"
                })
            );
        }
        measurements.push(observed);
    }
    // Upload limits constrain validation, not metadata allocation or file buffers.
    // 上传上限只约束校验，不决定元数据分配，也不在启动时分配文件缓冲。
    assert!(measurements[0] > 0);
    assert_eq!(measurements[0], measurements[1]);
    assert_eq!(kv.inner.scan_prefix("project:fs:").await.unwrap(), metadata);
}

#[tokio::test]
async fn startup_checks_all_tombstone_pages_without_whole_scans() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    for _ in 0..=PAGE_SIZE {
        kv.put(
            &format!(
                "project:fs:content_state:{}:{}",
                f.admin.project,
                uuid::Uuid::new_v4()
            ),
            &b"\"deleting\"".to_vec(),
        )
        .await
        .unwrap();
    }
    kv.max_page.store(0, Ordering::Relaxed);
    kv.whole_scans.store(0, Ordering::Relaxed);
    let before = kv.inner.scan_prefix("project:fs:").await.unwrap();
    assert!(before.len() > PAGE_SIZE);
    f.fs.repo.initialize().await.unwrap();
    assert_eq!(kv.max_page.load(Ordering::Relaxed), PAGE_SIZE);
    assert_eq!(kv.whole_scans.load(Ordering::Relaxed), 0);
    assert_eq!(kv.inner.scan_prefix("project:fs:").await.unwrap(), before);

    // An invalid key after all full pages must still fail without rewriting data.
    // 位于所有完整页之后的非法键也必须报错，且不能改写数据。
    kv.put(&"project:fs:zz-invalid".into(), &Vec::new())
        .await
        .unwrap();
    let corrupt = kv.inner.scan_prefix("project:fs:").await.unwrap();
    assert_eq!(
        f.fs.repo.initialize().await.unwrap_err().code(),
        Code::DataLoss
    );
    assert_eq!(kv.inner.scan_prefix("project:fs:").await.unwrap(), corrupt);
}

#[tokio::test]
async fn forgotten_write_fence_survives_rocksdb_restart_and_late_uploads() {
    let metadata = tempfile::tempdir().unwrap();
    let kv: Arc<dyn KvStore> = Arc::new(RocksDbKvStore::new(metadata.path()).unwrap());
    let f = Fixture::with_kv(kv, 16, 24).await;
    let id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
        .await
        .unwrap();
    let aborted =
        f.fs.change_write(&f.admin, &id, WriteChange::Abort)
            .await
            .unwrap();
    f.fs.content
        .put(&f.admin.project, &id, bytes::Bytes::from_static(b"old"))
        .await
        .unwrap();
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
    assert_eq!(f.fs.expire_writes(aborted.expires_at_ms).await.unwrap(), 1);

    let Fixture {
        fs,
        tasks,
        config,
        admin,
        disk: _disk,
        ..
    } = f;
    drop(fs);
    drop(tasks);
    let kv: Arc<dyn KvStore> = Arc::new(RocksDbKvStore::new(metadata.path()).unwrap());
    let reopened = ProjectFileSystem::new(
        config,
        kv.clone(),
        Arc::new(crate::sms::projects::ProjectRepository::new(kv.clone())),
        Arc::new(crate::sms::task_repository::TaskRepository::new(kv)),
    )
    .await
    .unwrap();
    assert_eq!(
        reopened.write_status(&admin, &id).await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        reopened
            .repo
            .content_state(&admin.project, &id)
            .await
            .unwrap(),
        Some(ContentState::Deleting)
    );
    assert_eq!(
        reopened
            .begin_write(&admin, &id, "/pending", WriteMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::AlreadyExists
    );
    // Repeated inventory passes must reclaim late bytes without removing the fence.
    // 多次 inventory 必须回收晚到字节，且不能移除身份栅栏。
    for _ in 0..2 {
        reopened
            .content
            .put(&admin.project, &id, bytes::Bytes::from_static(b"late"))
            .await
            .unwrap();
        assert_eq!(reopened.collect_garbage().await.unwrap(), 1);
        assert_eq!(
            reopened
                .content
                .read(&admin.project, &id, 0, 4)
                .await
                .unwrap_err()
                .code(),
            Code::NotFound
        );
        assert_eq!(
            reopened.stat(&admin, "/pending").await.unwrap_err().code(),
            Code::NotFound
        );
        reopened.repo.initialize().await.unwrap();
    }
    assert_eq!(
        reopened
            .repo
            .content_state(&admin.project, &id)
            .await
            .unwrap(),
        Some(ContentState::Deleting)
    );
    assert_eq!(reopened.collect_garbage().await.unwrap(), 0);
    reopened
        .begin_write(
            &admin,
            &uuid::Uuid::new_v4().to_string(),
            "/pending",
            WriteMode::Create,
            None,
        )
        .await
        .unwrap();
}
