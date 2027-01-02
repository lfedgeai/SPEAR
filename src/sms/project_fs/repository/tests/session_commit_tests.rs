//! Publication tests preserve real state transitions, locks and atomic storage.
//! 发布测试保留真实状态转换、锁与原子存储。
use super::{commit_test_support::TestUploadServer, test_kv::ObservedKv, *};
use crate::sms::project_fs::{
    service::ProjectFileSystem,
    test_support::Fixture,
    write_session::{FrozenUpload, WriteMode, WriteState},
    writes::WriteChange,
};
use std::{sync::atomic::Ordering, time::Duration};
use tonic::Code;

#[tokio::test]
async fn committed_snapshot_survives_replacement_deletion_and_upload_unavailability() {
    let mut f = Fixture::new().await;
    let server = TestUploadServer::install(&mut f).await;
    let id = server
        .prepare(&f, "/file", WriteMode::Create, b"first\n")
        .await;
    let result = f.fs.commit_write(&f.admin, &id).await.unwrap();
    assert_eq!(result.path, "/file");
    assert_eq!(
        (result.revision, result.content_revision, result.size),
        (1, 1, 6)
    );
    assert_eq!(f.bytes("/file").await, b"first\n");
    assert!(!f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
    let next = server
        .prepare(&f, "/file", WriteMode::Replace, b"next\n")
        .await;
    f.fs.commit_write(&f.admin, &next).await.unwrap();
    f.fs.remove_entry(&f.admin, "/file").await.unwrap();
    server.heads.objects.lock().unwrap().clear();
    let calls = server.heads.calls.load(Ordering::Acquire);
    assert_eq!(f.fs.commit_write(&f.admin, &id).await.unwrap(), result);
    assert_eq!(server.heads.calls.load(Ordering::Acquire), calls);
    assert!(matches!(
        f.fs.change_write(&f.admin, &id, WriteChange::Abort)
            .await
            .unwrap()
            .state,
        WriteState::Committed { .. }
    ));
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn concurrent_same_base_commits_have_one_winner_and_durable_conflict_after_rename() {
    let mut f = Fixture::new().await;
    f.create("/file", b"base\n").await;
    let server = TestUploadServer::install(&mut f).await;
    let a = server
        .prepare(&f, "/file", WriteMode::Append, b"base\nA")
        .await;
    let b = server
        .prepare(&f, "/file", WriteMode::Append, b"base\nB")
        .await;
    f.fs.move_entry(&f.admin, "/file", "/renamed")
        .await
        .unwrap();
    let (ra, rb) = tokio::join!(
        f.fs.commit_write(&f.admin, &a),
        f.fs.commit_write(&f.admin, &b)
    );
    assert_ne!(ra.is_ok(), rb.is_ok());
    let (result, loser, data) = if ra.is_ok() {
        (ra.unwrap(), b, b"base\nA")
    } else {
        (rb.unwrap(), a, b"base\nB")
    };
    assert_eq!(result.path, "/renamed");
    assert_eq!((result.revision, result.content_revision), (3, 2));
    assert_eq!(f.bytes("/renamed").await, data);
    assert_eq!(
        f.fs.write_status(&f.admin, &loser).await.unwrap().state,
        WriteState::Conflict
    );
    assert_eq!(
        f.fs.commit_write(&f.admin, &loser)
            .await
            .unwrap_err()
            .code(),
        Code::Aborted
    );
    assert!(!f.fs.repo.has_pins(&f.admin.project, &loser).await.unwrap());
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn deleted_parent_and_recreated_target_become_terminal_conflicts() {
    let mut f = Fixture::new().await;
    f.fs.mkdir(&f.admin, "/dir").await.unwrap();
    f.create("/file", b"old").await;
    let server = TestUploadServer::install(&mut f).await;
    let create = server
        .prepare(&f, "/dir/new", WriteMode::Create, b"new")
        .await;
    let replace = server
        .prepare(&f, "/file", WriteMode::Replace, b"replace")
        .await;
    f.fs.remove_entry(&f.admin, "/dir").await.unwrap();
    f.fs.remove_entry(&f.admin, "/file").await.unwrap();
    f.create("/file", b"fresh").await;
    for id in [create, replace] {
        assert_eq!(
            f.fs.commit_write(&f.admin, &id).await.unwrap_err().code(),
            Code::Aborted
        );
        assert_eq!(
            f.fs.write_status(&f.admin, &id).await.unwrap().state,
            WriteState::Conflict
        );
    }
    assert_eq!(f.bytes("/file").await, b"fresh");
}

#[tokio::test]
async fn head_does_not_hold_domain_guards_and_abort_wins_before_publication() {
    let mut f = Fixture::new().await;
    let server = TestUploadServer::install(&mut f).await;
    let id = server
        .prepare(&f, "/file", WriteMode::Create, b"data")
        .await;
    server.heads.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let committing = id.clone();
    let commit = tokio::spawn(async move { fs.commit_write(&access, &committing).await });
    server.heads.entered.notified().await;
    tokio::time::timeout(Duration::from_secs(2), async {
        f.fs.change_write(&f.admin, &id, WriteChange::Abort)
            .await
            .unwrap();
        f.fs.mkdir(&f.admin, "/independent").await.unwrap();
    })
    .await
    .unwrap();
    server.heads.resume.notify_one();
    assert_eq!(
        commit.await.unwrap().unwrap_err().code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        f.fs.stat(&f.admin, "/file").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
}

#[tokio::test]
async fn revoked_epoch_during_head_prevents_publication_even_after_regrant() {
    let mut f = Fixture::new().await;
    let server = TestUploadServer::install(&mut f).await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let task = f.task(&f.admin.project, "commit-task").await;
    let id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&task, &id, "/file", WriteMode::Create, None)
        .await
        .unwrap();
    let upload = FrozenUpload {
        size: 0,
        sha256: [0; 32],
        content_type: "text/plain".into(),
    };
    f.fs.prepare_upload(&task, &id, upload.clone())
        .await
        .unwrap();
    server
        .heads
        .objects
        .lock()
        .unwrap()
        .insert(id.clone(), upload);
    server.heads.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = task.clone();
    let committing = id.clone();
    let commit = tokio::spawn(async move { fs.commit_write(&access, &committing).await });
    server.heads.entered.notified().await;
    tokio::time::timeout(Duration::from_secs(2), async {
        f.fs.settings(&f.admin, Some(false)).await.unwrap();
        f.fs.settings(&f.admin, Some(true)).await.unwrap();
    })
    .await
    .unwrap();
    server.heads.resume.notify_one();
    assert_eq!(
        commit.await.unwrap().unwrap_err().code(),
        Code::PermissionDenied
    );
    assert!(matches!(
        f.fs.write_status(&task, &id).await.unwrap().state,
        WriteState::Prepared { .. }
    ));
    assert_eq!(
        f.fs.stat(&f.admin, "/file").await.unwrap_err().code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn uncertain_atomic_commit_recovers_exact_result_and_failed_batch_retains_prepared() {
    let kv = Arc::new(ObservedKv::default());
    let mut f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let server = TestUploadServer::install(&mut f).await;
    let id = server
        .prepare(&f, "/file", WriteMode::Create, b"data")
        .await;
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        f.fs.commit_write(&f.admin, &id).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    assert!(matches!(
        f.fs.write_status(&f.admin, &id).await.unwrap().state,
        WriteState::Prepared { .. }
    ));
    assert!(f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
    kv.reject.store(false, Ordering::Release);
    kv.lose_ack.store(true, Ordering::Release);
    assert_eq!(
        f.fs.commit_write(&f.admin, &id).await.unwrap_err().code(),
        Code::Unavailable
    );
    let saved = f.fs.write_status(&f.admin, &id).await.unwrap();
    assert!(matches!(saved.state, WriteState::Committed { .. }));
    let result = f.fs.commit_write(&f.admin, &id).await.unwrap();
    assert_eq!(f.bytes("/file").await, b"data");
    // The result, node, reference and pin deletion were in the same actual batch.
    // 结果、节点、引用及 pin 删除确实位于同一个实际批次。
    let batch = kv.last_batch.lock().unwrap();
    assert!(batch.iter().any(|m| matches!(m, KvMutation::Put(key, _) if key == &sessions::session_key(&f.admin.project, &id))));
    assert!(batch.iter().any(
        |m| matches!(m, KvMutation::Put(key, _) if key == &node_key(&f.admin.project, &result.id))
    ));
    assert!(batch
        .iter()
        .any(|m| matches!(m, KvMutation::Delete(key) if key == &sessions::pin_key(&saved, &id))));
}

#[tokio::test]
async fn cancelled_commit_retains_guards_until_atomic_result_finishes() {
    let kv = Arc::new(ObservedKv::default());
    let mut f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.create("/file", b"base").await;
    let server = TestUploadServer::install(&mut f).await;
    let id = server
        .prepare(&f, "/file", WriteMode::Replace, b"data")
        .await;
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let committing = id.clone();
    let commit = tokio::spawn(async move { fs.commit_write(&access, &committing).await });
    kv.entered.notified().await;
    commit.abort();
    assert!(commit.await.unwrap_err().is_cancelled());
    let abort = f.fs.change_write(&f.admin, &id, WriteChange::Abort);
    tokio::pin!(abort);
    assert!(futures::poll!(abort.as_mut()).is_pending());
    tokio::time::timeout(Duration::from_secs(2), f.fs.mkdir(&f.admin, "/independent"))
        .await
        .unwrap()
        .unwrap();
    kv.resume.notify_one();
    assert!(matches!(
        abort.await.unwrap().state,
        WriteState::Committed { .. }
    ));
    assert_eq!(f.bytes("/file").await, b"data");
}

#[tokio::test]
async fn missing_or_mismatched_head_never_publishes_and_retry_can_verify_later() {
    let mut f = Fixture::new().await;
    let server = TestUploadServer::install(&mut f).await;
    let id = server
        .prepare(&f, "/file", WriteMode::Create, b"data")
        .await;
    let upload = server.heads.objects.lock().unwrap().remove(&id).unwrap();
    assert_eq!(
        f.fs.commit_write(&f.admin, &id).await.unwrap_err().code(),
        Code::NotFound
    );
    let mut wrong = upload.clone();
    wrong.sha256 = [9; 32];
    server
        .heads
        .objects
        .lock()
        .unwrap()
        .insert(id.clone(), wrong);
    assert_eq!(
        f.fs.commit_write(&f.admin, &id).await.unwrap_err().code(),
        Code::Aborted
    );
    assert!(matches!(
        f.fs.write_status(&f.admin, &id).await.unwrap().state,
        WriteState::Prepared { .. }
    ));
    assert_eq!(
        f.fs.stat(&f.admin, "/file").await.unwrap_err().code(),
        Code::NotFound
    );
    server
        .heads
        .objects
        .lock()
        .unwrap()
        .insert(id.clone(), upload);
    f.fs.commit_write(&f.admin, &id).await.unwrap();
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn rocksdb_restart_returns_committed_history_without_upload_backend() {
    let disk = tempfile::tempdir().unwrap();
    let db = disk.path().join("metadata");
    let kv = Arc::new(crate::storage::kv::RocksDbKvStore::new(&db).unwrap());
    let mut f = Fixture::with_kv(kv, 16, 24).await;
    let server = TestUploadServer::install(&mut f).await;
    let id = server
        .prepare(&f, "/file", WriteMode::Create, b"data")
        .await;
    let result = f.fs.commit_write(&f.admin, &id).await.unwrap();
    f.fs.remove_entry(&f.admin, "/file").await.unwrap();
    let config = f.config.clone();
    let access = f.admin.clone();
    let Fixture {
        fs,
        tasks,
        disk: content_disk,
        ..
    } = f;
    drop(fs);
    drop(tasks);
    drop(server);
    let kv = Arc::new(crate::storage::kv::RocksDbKvStore::new(&db).unwrap());
    let projects = Arc::new(crate::sms::projects::ProjectRepository::new(kv.clone()));
    let tasks = Arc::new(crate::sms::task_repository::TaskRepository::new(kv.clone()));
    let fs = ProjectFileSystem::new(config, kv, projects, tasks)
        .await
        .unwrap();
    assert_eq!(fs.commit_write(&access, &id).await.unwrap(), result);
    fs.repo.initialize().await.unwrap();
    drop(content_disk);
}
