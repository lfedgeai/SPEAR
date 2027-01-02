//! Use-case boundaries keep authorization, durable state and pin release atomic.
//! 用例边界保持授权、持久状态与 pin 释放的原子性。
use super::{test_kv::ObservedKv, *};
use crate::sms::project_fs::{
    test_support::Fixture,
    write_session::{FrozenUpload, WriteMode, WriteState},
    writes::WriteChange,
};
use std::sync::atomic::Ordering;
use tonic::Code;

fn upload() -> FrozenUpload {
    FrozenUpload {
        size: 1,
        sha256: [7; 32],
        content_type: "text/plain".into(),
    }
}

#[tokio::test]
async fn rejected_active_transitions_preserve_the_entire_session_and_pins() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Create, None)
        .await
        .unwrap();
    for prepared in [false, true] {
        if prepared {
            f.fs.change_write(&f.admin, &id, WriteChange::Prepare(upload()))
                .await
                .unwrap();
        }
        let original = f.fs.write_status(&f.admin, &id).await.unwrap();
        kv.reject.store(true, Ordering::Release);
        for change in [
            WriteChange::Prepare(upload()),
            WriteChange::Renew,
            WriteChange::Abort,
        ] {
            assert_eq!(
                f.fs.change_write(&f.admin, &id, change)
                    .await
                    .unwrap_err()
                    .code(),
                Code::FailedPrecondition
            );
            assert_eq!(f.fs.write_status(&f.admin, &id).await.unwrap(), original);
            assert!(f.fs.repo.has_pins(&f.admin.project, &id).await.unwrap());
        }
        kv.reject.store(false, Ordering::Release);
    }
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn owner_and_current_authorization_precede_pure_transition_errors() {
    let f = Fixture::new().await;
    let task = f.task(&f.admin.project, "writer").await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let original =
        f.fs.begin_write(&task, &id, "/file", WriteMode::Create, None)
            .await
            .unwrap();
    f.fs.settings(&f.admin, Some(false)).await.unwrap();
    let mut invalid = upload();
    invalid.size = u64::MAX;
    for change in [WriteChange::Prepare(invalid.clone()), WriteChange::Renew] {
        let error = f.fs.change_write(&task, &id, change).await.unwrap_err();
        assert_eq!(error.code(), Code::FailedPrecondition);
        assert_eq!(error.message(), "EROFS");
        assert_eq!(f.fs.write_status(&task, &id).await.unwrap(), original);
    }
    let mut stranger = task.clone();
    stranger.owner = "stranger".into();
    for change in [
        WriteChange::Prepare(invalid),
        WriteChange::Renew,
        WriteChange::Abort,
    ] {
        let error = f.fs.change_write(&stranger, &id, change).await.unwrap_err();
        assert_eq!(error.code(), Code::PermissionDenied);
        assert_eq!(error.message(), "Write session owner mismatch");
        assert_eq!(f.fs.write_status(&task, &id).await.unwrap(), original);
    }
}

#[tokio::test]
async fn cleanup_after_task_deletion_is_idempotent_without_republication() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let task = f.task(&f.admin.project, "writer").await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&task, &id, "/file", WriteMode::Create, None)
        .await
        .unwrap();
    f.fs.change_write(&task, &id, WriteChange::Prepare(upload()))
        .await
        .unwrap();
    f.tasks.delete_task("writer").await.unwrap();
    for change in [WriteChange::Prepare(upload()), WriteChange::Renew] {
        let error = f.fs.change_write(&task, &id, change).await.unwrap_err();
        assert_eq!(error.code(), Code::PermissionDenied);
        assert_eq!(error.message(), "Task no longer exists");
    }
    let aborted =
        f.fs.change_write(&task, &id, WriteChange::Abort)
            .await
            .unwrap();
    assert_eq!(aborted.state, WriteState::Aborted);
    assert!(!f.fs.repo.has_pins(&task.project, &id).await.unwrap());
    // A repeated abort must succeed even if another publication would be rejected.
    // 即使新的发布会被拒绝，重复取消也必须成功。
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        f.fs.change_write(&task, &id, WriteChange::Abort)
            .await
            .unwrap(),
        aborted
    );
    assert_eq!(f.fs.write_status(&task, &id).await.unwrap(), aborted);
    kv.reject.store(false, Ordering::Release);
    f.fs.repo.initialize().await.unwrap();
}
