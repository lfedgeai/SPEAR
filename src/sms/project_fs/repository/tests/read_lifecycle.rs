//! Read retention is not an active pin; cleanup never publishes metadata.
//! 读结果保留不等于活动保护；清理绝不发布元数据。
use super::test_kv::ObservedKv;
use crate::sms::project_fs::{content::ReadPause, test_support::Fixture};
use std::sync::{atomic::Ordering, Arc};
use tokio::time::{timeout, Duration, Instant};
use tonic::Code;

#[tokio::test]
async fn close_keeps_the_opened_snapshot_after_move_without_extending_retention() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let original = f.create("/original", b"\0\xff\n").await;
    let opened =
        f.fs.sms
            .open(&f.admin, "/original", "read", None)
            .await
            .unwrap();
    let handle = f.fs.handles.get(&f.admin, &opened.handle_id).unwrap();
    assert!(f
        .fs
        .handles
        .protects(&f.admin.project, &handle.original_content));
    let moved =
        f.fs.move_entry(&f.admin, "/original", "/moved")
            .await
            .unwrap();
    assert_eq!(moved.id, original.id);
    assert_eq!(
        f.fs.sms
            .read(&f.admin, &opened.handle_id, 0, 65536)
            .await
            .unwrap()
            .as_ref(),
        b"\0\xff\n"
    );
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        f.fs.sms
            .close_read(&f.admin, &opened.handle_id)
            .await
            .unwrap(),
        original
    );
    let retained_until = handle.state.lock().await.expires;
    assert!(!handle.active.load(Ordering::Acquire));
    assert!(!f
        .fs
        .handles
        .protects(&f.admin.project, &handle.original_content));
    assert_eq!(
        f.fs.sms
            .close_read(&f.admin, &opened.handle_id)
            .await
            .unwrap(),
        original
    );
    assert_eq!(handle.state.lock().await.expires, retained_until);
    let error =
        f.fs.sms
            .read(&f.admin, &opened.handle_id, 0, 1)
            .await
            .unwrap_err();
    assert_eq!(error.code(), Code::FailedPrecondition);
    assert_eq!(error.message(), "EBADF");
    kv.reject.store(false, Ordering::Release);
    assert_eq!(f.fs.stat(&f.admin, "/moved").await.unwrap(), moved);
}

#[tokio::test]
async fn deleted_nodes_deny_reads_but_close_releases_gc_protection() {
    let f = Fixture::new().await;
    let original = f.create("/deleted", b"old").await;
    let opened =
        f.fs.sms
            .open(&f.admin, "/deleted", "read", None)
            .await
            .unwrap();
    f.fs.remove_entry(&f.admin, "/deleted").await.unwrap();
    let error =
        f.fs.sms
            .read(&f.admin, &opened.handle_id, 0, 3)
            .await
            .unwrap_err();
    assert_eq!(error.code(), Code::PermissionDenied);
    assert_eq!(error.message(), "File has been deleted");
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 0);
    assert_eq!(
        f.fs.sms
            .close_read(&f.admin, &opened.handle_id)
            .await
            .unwrap(),
        original
    );
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
    let handle = f.fs.handles.get(&f.admin, &opened.handle_id).unwrap();
    handle.state.lock().await.expires = Instant::now();
    let error =
        f.fs.sms
            .close_read(&f.admin, &opened.handle_id)
            .await
            .unwrap_err();
    assert_eq!(error.code(), Code::Cancelled);
    assert_eq!(error.message(), "File handle expired");
    f.fs.expire_handles().await;
    assert_eq!(
        f.fs.handles
            .get(&f.admin, &opened.handle_id)
            .err()
            .unwrap()
            .code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn expiry_skips_a_paused_read_and_reclaims_after_its_future_is_dropped() {
    let mut f = Fixture::new().await;
    let pause = Arc::new(ReadPause::default());
    Arc::get_mut(&mut Arc::get_mut(&mut f.fs).unwrap().sms)
        .unwrap()
        .content
        .read_pause = Some(pause.clone());
    f.create("/file", b"snapshot").await;
    let opened =
        f.fs.sms
            .open(&f.admin, "/file", "read", None)
            .await
            .unwrap();
    let handle = f.fs.handles.get(&f.admin, &opened.handle_id).unwrap();
    pause.enabled.store(true, Ordering::Release);
    let fs = f.fs.sms.clone();
    let access = f.admin.clone();
    let id = opened.handle_id.clone();
    let reading = tokio::spawn(async move { fs.read(&access, &id, 0, 8).await });
    timeout(Duration::from_secs(2), pause.entered.notified())
        .await
        .unwrap();
    assert!(handle.state.try_lock().is_err());
    timeout(Duration::from_secs(2), f.fs.expire_handles())
        .await
        .unwrap();
    assert!(f
        .fs
        .handles
        .protects(&f.admin.project, &handle.original_content));
    reading.abort();
    assert!(reading.await.unwrap_err().is_cancelled());
    handle.state.lock().await.expires = Instant::now();
    f.fs.expire_handles().await;
    assert!(!f
        .fs
        .handles
        .protects(&f.admin.project, &handle.original_content));
    assert_eq!(
        f.fs.handles
            .get(&f.admin, &opened.handle_id)
            .err()
            .unwrap()
            .code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn close_after_task_deletion_keeps_owner_checks_without_new_authorization() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let original = f.create("/file", b"snapshot").await;
    let task = f.task(&f.admin.project, "reader").await;
    let opened = f.fs.sms.open(&task, "/file", "read", None).await.unwrap();
    f.tasks.delete_task("reader").await.unwrap();
    let mut stranger = task.clone();
    stranger.owner = "other".into();
    let error =
        f.fs.sms
            .close_read(&stranger, &opened.handle_id)
            .await
            .unwrap_err();
    assert_eq!(error.code(), Code::NotFound);
    assert_eq!(error.message(), "Filesystem handle not found");
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        f.fs.sms.close_read(&task, &opened.handle_id).await.unwrap(),
        original
    );
    kv.reject.store(false, Ordering::Release);
}

#[tokio::test]
async fn queries_and_namespace_mutations_share_uncertain_publication_recovery() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    kv.lose_ack.store(true, Ordering::Release);
    assert_eq!(
        f.fs.mkdir(&f.admin, "/uncertain").await.unwrap_err().code(),
        Code::Unavailable
    );
    kv.fail_sync.store(true, Ordering::Release);
    // Backend sync faults retain the shared SmsError -> Internal mapping.
    // 后端 sync 故障保留共享 SmsError -> Internal 映射。
    assert_eq!(
        f.fs.stat(&f.admin, "/uncertain").await.unwrap_err().code(),
        Code::Internal
    );
    assert_eq!(
        f.fs.list(&f.admin, "/", "", 1).await.err().unwrap().code(),
        Code::Internal
    );
    assert_eq!(
        f.fs.repo.count(&f.admin.project).await.unwrap_err().code(),
        Code::Internal
    );
    assert_eq!(
        f.fs.repo
            .write_epoch(&f.admin.project)
            .await
            .unwrap_err()
            .code(),
        Code::Internal
    );
    kv.fail_sync.store(false, Ordering::Release);
    let saved = f.fs.stat(&f.admin, "/uncertain").await.unwrap();
    assert_eq!(saved.path, "/uncertain");
    let page = f.fs.list(&f.admin, "/", "", 1).await.unwrap();
    assert_eq!(page.entries, vec![saved]);
    assert_eq!(page.next_name, "");
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 1);
    f.fs.repo.initialize().await.unwrap();
}
