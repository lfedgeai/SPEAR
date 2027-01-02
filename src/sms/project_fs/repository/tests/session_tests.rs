//! Durable sessions use real storage and deterministic publication boundaries.
//! 持久化会话使用真实存储与确定性提交边界验证。
use super::{test_kv::ObservedKv, *};
use crate::sms::project_fs::{
    domain_locks::Resource,
    service::ProjectFileSystem,
    test_support::Fixture,
    write_session::{deadline, FrozenUpload, WriteMode, WriteState},
    writes::WriteChange,
};
use std::{sync::atomic::Ordering, time::Duration};
use tonic::Code;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn upload(size: u64) -> FrozenUpload {
    FrozenUpload {
        size,
        sha256: [7; 32],
        content_type: "application/octet-stream".into(),
    }
}

#[tokio::test]
async fn retained_results_reserve_quota_and_rejected_prepare_preserves_open_state() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let mut config = f.config.clone();
    config.max_write_sessions = 1;
    let fs = ProjectFileSystem::new(config, kv.clone(), f.fs.projects.clone(), f.tasks.clone())
        .await
        .unwrap();
    let (first, second) = (id(), id());
    let (a, b) = tokio::join!(
        fs.begin_write(&f.admin, &first, "/same", WriteMode::Create, None),
        fs.begin_write(&f.admin, &second, "/same", WriteMode::Create, None),
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let (saved, rejected) = if a.is_ok() {
        (a.unwrap(), b.unwrap_err())
    } else {
        (b.unwrap(), a.unwrap_err())
    };
    assert_eq!(rejected.code(), Code::ResourceExhausted);
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        fs.change_write(&f.admin, &saved.id, WriteChange::Prepare(upload(1)))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    kv.reject.store(false, Ordering::Release);
    assert_eq!(
        fs.write_status(&f.admin, &saved.id).await.unwrap().state,
        WriteState::Open
    );
    assert!(fs.repo.has_pins(&f.admin.project, &saved.id).await.unwrap());
    let aborted = fs
        .change_write(&f.admin, &saved.id, WriteChange::Abort)
        .await
        .unwrap();
    assert_eq!(
        fs.begin_write(&f.admin, &id(), "/next", WriteMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::ResourceExhausted
    );
    fs.expire_writes(aborted.expires_at_ms).await.unwrap();
    fs.begin_write(&f.admin, &id(), "/next", WriteMode::Create, None)
        .await
        .unwrap();
    fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn durable_prepare_is_immutable_and_retry_survives_rename() {
    let f = Fixture::new().await;
    f.create("/file", b"base\n").await;
    let id = id();
    let initial =
        f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Append, Some(1))
            .await
            .unwrap();
    assert_eq!(initial.base_content_revision, Some(1));
    f.fs.move_entry(&f.admin, "/file", "/renamed")
        .await
        .unwrap();
    assert_eq!(
        f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Append, Some(1))
            .await
            .unwrap(),
        initial
    );
    let prepared =
        f.fs.change_write(&f.admin, &id, WriteChange::Prepare(upload(9)))
            .await
            .unwrap();
    assert_eq!(prepared.state, WriteState::Prepared { upload: upload(9) });
    assert_eq!(
        f.fs.change_write(&f.admin, &id, WriteChange::Prepare(upload(9)))
            .await
            .unwrap()
            .state,
        prepared.state
    );
    assert_eq!(
        f.fs.change_write(&f.admin, &id, WriteChange::Prepare(upload(8)))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        f.fs.begin_write(&f.admin, &id, "/renamed", WriteMode::Append, Some(1))
            .await
            .unwrap_err()
            .code(),
        Code::AlreadyExists
    );
    let mut stranger = f.admin.clone();
    stranger.owner = "someone-else".into();
    assert_eq!(
        f.fs.write_status(&stranger, &id).await.unwrap_err().code(),
        Code::PermissionDenied
    );
    assert_eq!(f.bytes("/renamed").await, b"base\n");
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn epoch_revocation_is_permanent_but_admin_and_cleanup_remain_available() {
    let f = Fixture::new().await;
    let task = f.task(&f.admin.project, "writer").await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let id = id();
    let session =
        f.fs.begin_write(&task, &id, "/file", WriteMode::Create, None)
            .await
            .unwrap();
    f.fs.settings(&f.admin, Some(false)).await.unwrap();
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    assert_eq!(
        f.fs.repo.write_epoch(&task.project).await.unwrap(),
        session.write_epoch + 2
    );
    assert_eq!(
        f.fs.change_write(&task, &id, WriteChange::Prepare(upload(1)))
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    assert_eq!(
        f.fs.change_write(&task, &id, WriteChange::Renew)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    f.tasks.delete_task("writer").await.unwrap();
    assert_eq!(
        f.fs.write_status(&task, &id).await.unwrap().state,
        WriteState::Open
    );
    f.fs.abort_write_owner(&task).await.unwrap();
    assert_eq!(
        f.fs.write_status(&task, &id).await.unwrap().state,
        WriteState::Aborted
    );
    let admin_id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&f.admin, &admin_id, "/admin", WriteMode::Create, None)
        .await
        .unwrap();
    f.fs.settings(&f.admin, Some(false)).await.unwrap();
    assert!(matches!(
        f.fs.change_write(&f.admin, &admin_id, WriteChange::Prepare(upload(0)))
            .await
            .unwrap()
            .state,
        WriteState::Prepared { .. }
    ));
    f.fs.repo.initialize().await.unwrap();
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-60", "status":"not_applicable",
            "source":"src/sms/project_fs/repository.rs:ProjectFsRepository::write_epoch; repository/publication.rs:ProjectFsRepository::set_writable",
            "reason":"write_epoch reads one canonical project-UUID key and deserializes a u64 scalar, at most 20 decimal digits. It introduces no collection capacity calculation or allocation driven by Project size, file size or session count."
        })
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-64", "status":"not_applicable",
            "source":"src/sms/project_fs/repository/publication.rs:ProjectFsRepository::set_writable/publish/apply",
            "reason":"Policy publication constructs exactly two required mutations (flag and epoch), not a reservation from a variable input. publish moves that existing Vec and fixed guards into a task; apply borrows its slice. No input-dependent collection capacity or preallocation source changes."
        })
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn append_and_upload_pins_survive_replacement_until_atomic_abort() {
    let f = Fixture::new().await;
    f.create("/file", b"base\n").await;
    let id = id();
    let session =
        f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Append, None)
            .await
            .unwrap();
    let old = node_content(&session.node).unwrap();
    f.fs.content
        .put(
            &f.admin.project,
            &id,
            bytes::Bytes::from_static(b"base\nmore"),
        )
        .await
        .unwrap();
    let writer = f.fs.open(&f.admin, "/file", "replace", None).await.unwrap();
    f.fs.write(&f.admin, &writer.handle_id, 0, b"new\n")
        .await
        .unwrap();
    f.fs.close(&f.admin, &writer.handle_id).await.unwrap();
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 0);
    assert_eq!(
        f.fs.content
            .read(&f.admin.project, old, 0, 5)
            .await
            .unwrap()
            .as_ref(),
        b"base\n"
    );
    f.fs.change_write(&f.admin, &id, WriteChange::Abort)
        .await
        .unwrap();
    assert!(!f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 2);
    assert_eq!(
        f.fs.repo
            .content_state(&f.admin.project, &id)
            .await
            .unwrap(),
        Some(ContentState::Deleting)
    );
    // A late PUT is reclaimed again; it cannot restore a terminal write.
    // 晚到 PUT 再次被回收，不能恢复终态会话。
    f.fs.content
        .put(&f.admin.project, &id, bytes::Bytes::from_static(b"late"))
        .await
        .unwrap();
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
    assert_eq!(
        f.fs.change_write(&f.admin, &id, WriteChange::Renew)
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(f.bytes("/file").await, b"new\n");
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn expiry_releases_pins_and_retains_terminal_history_without_resurrection() {
    let f = Fixture::new().await;
    let id = id();
    let opened =
        f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
            .await
            .unwrap();
    assert_eq!(
        f.fs.ensure_empty(&f.admin.project)
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    let renewed =
        f.fs.change_write(&f.admin, &id, WriteChange::Renew)
            .await
            .unwrap();
    assert!(renewed.expires_at_ms >= opened.expires_at_ms);
    assert!(renewed.expires_at_ms <= opened.max_expires_at_ms);
    assert_eq!(
        f.fs.expire_writes(renewed.expires_at_ms - 1).await.unwrap(),
        0
    );
    assert!(f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
    assert_eq!(f.fs.expire_writes(renewed.expires_at_ms).await.unwrap(), 1);
    let expired = f.fs.write_status(&f.admin, &id).await.unwrap();
    assert_eq!(expired.state, WriteState::Expired);
    assert!(!f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
    f.fs.ensure_empty(&f.admin.project).await.unwrap();
    assert_eq!(f.fs.expire_writes(expired.expires_at_ms).await.unwrap(), 1);
    assert_eq!(
        f.fs.write_status(&f.admin, &id).await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::AlreadyExists
    );
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn lost_ack_recovers_prepared_identity_and_failed_sync_stops_gc() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let id = id();
    kv.lose_ack.store(true, Ordering::Release);
    assert_eq!(
        f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::Unavailable
    );
    let initial =
        f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
            .await
            .unwrap();
    kv.lose_ack.store(true, Ordering::Release);
    assert_eq!(
        f.fs.change_write(&f.admin, &id, WriteChange::Prepare(upload(3)))
            .await
            .unwrap_err()
            .code(),
        Code::Unavailable
    );
    kv.fail_sync.store(true, Ordering::Release);
    assert!(f.fs.write_status(&f.admin, &id).await.is_err());
    assert!(f.fs.collect_garbage().await.is_err());
    kv.fail_sync.store(false, Ordering::Release);
    let recovered =
        f.fs.change_write(&f.admin, &id, WriteChange::Prepare(upload(3)))
            .await
            .unwrap();
    assert_eq!(recovered.node.id, initial.node.id);
    assert_eq!(recovered.state, WriteState::Prepared { upload: upload(3) });
    assert!(f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
    assert_eq!(
        f.fs.stat(&f.admin, "/pending").await.unwrap_err().code(),
        Code::NotFound
    );
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn cancelled_prepare_keeps_session_guards_and_allows_independent_publication() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let id = id();
    f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
        .await
        .unwrap();
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let write_id = id.clone();
    let prepare = tokio::spawn(async move {
        fs.change_write(&access, &write_id, WriteChange::Prepare(upload(2)))
            .await
    });
    tokio::time::timeout(Duration::from_secs(5), kv.entered.notified())
        .await
        .unwrap();
    prepare.abort();
    assert!(prepare.await.unwrap_err().is_cancelled());
    let mut abort = Box::pin(f.fs.change_write(&f.admin, &id, WriteChange::Abort));
    assert!(futures::poll!(abort.as_mut()).is_pending());
    tokio::time::timeout(Duration::from_secs(5), f.fs.mkdir(&f.admin, "/other"))
        .await
        .unwrap()
        .unwrap();
    kv.resume.notify_one();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), abort)
            .await
            .unwrap()
            .unwrap()
            .state,
        WriteState::Aborted
    );
    assert!(!f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn deleting_content_forbids_new_sessions_and_metadata_corruption_fails_closed() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let id = id();
    let guards =
        f.fs.resource_guard(&f.admin.project, Resource::Content(id.clone()), true)
            .await;
    let membership = f.fs.projects.membership.clone().read_owned().await;
    assert!(f
        .fs
        .repo
        .claim_content(
            &f.admin.project,
            &id,
            PublicationGuards {
                _membership: membership,
                _domains: guards,
                _task_access: None
            }
        )
        .await
        .unwrap());
    assert_eq!(
        f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::AlreadyExists
    );
    let next = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&f.admin, &next, "/file", WriteMode::Create, None)
        .await
        .unwrap();
    kv.delete(&format!(
        "project:fs:content_pin:{}:{next}:{next}",
        f.admin.project
    ))
    .await
    .unwrap();
    assert_eq!(
        f.fs.repo.initialize().await.unwrap_err().code(),
        Code::DataLoss
    );
}

#[test]
fn session_deadlines_and_upload_limits_are_checked_without_file_allocation() {
    assert_eq!(deadline(i64::MAX, 1).unwrap_err().code(), Code::OutOfRange);
    assert_eq!(deadline(10, u64::MAX).unwrap_err().code(), Code::OutOfRange);
    assert_eq!(deadline(10, 1).unwrap(), 1010);
    assert_eq!(
        upload(17).validate(16).unwrap_err().code(),
        Code::ResourceExhausted
    );
    let mut invalid = upload(1);
    invalid.content_type = "text/plain\r\nInjected: yes".into();
    assert_eq!(
        invalid.validate(16).unwrap_err().code(),
        Code::InvalidArgument
    );
    for (variant, size) in [("control", 4), ("stress", 1024 * 1024)] {
        let input = upload(size);
        let demand = 3;
        let bytes = serde_json::to_vec(&input).unwrap();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id": "session-metadata-capacity", "variant": variant,
                "test": "session_deadlines_and_upload_limits_are_checked_without_file_allocation",
                "demand": demand, "sizing": input.size, "metric": "capacity",
                "observed": bytes.capacity(), "status": "completed"
            })
        );
        // Three bounded fields serialize within 512 bytes, regardless of declared file size.
        // 三个有界字段在 512 字节内序列化，与声明的文件长度无关。
        assert!(bytes.capacity() <= 512);
    }
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn rocksdb_restart_restores_prepared_sessions_and_pins_without_publication() {
    let metadata = tempfile::tempdir().unwrap();
    let kv: Arc<dyn KvStore> =
        Arc::new(crate::storage::kv::RocksDbKvStore::new(metadata.path()).unwrap());
    let f = Fixture::with_kv(kv, 16, 24).await;
    let id = id();
    f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
        .await
        .unwrap();
    let prepared =
        f.fs.change_write(&f.admin, &id, WriteChange::Prepare(upload(3)))
            .await
            .unwrap();
    f.fs.content
        .put(&f.admin.project, &id, bytes::Bytes::from_static(b"abc"))
        .await
        .unwrap();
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
    let kv: Arc<dyn KvStore> =
        Arc::new(crate::storage::kv::RocksDbKvStore::new(metadata.path()).unwrap());
    let reopened = ProjectFileSystem::new(
        config,
        kv.clone(),
        Arc::new(crate::sms::projects::ProjectRepository::new(kv.clone())),
        Arc::new(crate::sms::task_repository::TaskRepository::new(kv)),
    )
    .await
    .unwrap();
    assert_eq!(reopened.write_status(&admin, &id).await.unwrap(), prepared);
    assert_eq!(reopened.collect_garbage().await.unwrap(), 0);
    assert_eq!(
        reopened.stat(&admin, "/pending").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        reopened
            .content
            .read(&admin.project, &id, 0, 3)
            .await
            .unwrap()
            .as_ref(),
        b"abc"
    );
    reopened.abort_write_owner(&admin).await.unwrap();
    assert_eq!(reopened.collect_garbage().await.unwrap(), 1);
}
