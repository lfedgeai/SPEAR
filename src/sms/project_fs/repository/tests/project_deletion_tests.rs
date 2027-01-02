//! Project removal preserves durable outcomes and late-upload reclamation.
//! Project 删除保留持久结果及晚到上传回收能力。
use super::{test_kv::ObservedKv, *};
use crate::sms::project_fs::{
    test_support::Fixture, write_session::WriteMode, writes::WriteChange,
};
use std::{sync::atomic::Ordering, time::Duration};
use tonic::Code;

async fn delete(f: &Fixture) -> Result<(), Status> {
    let guard = f.fs.projects.membership.clone().write_owned().await;
    f.fs.ensure_empty(&f.admin.project).await?;
    f.fs.projects
        .delete_unreferenced(&f.admin.project, guard)
        .await
}

#[tokio::test]
async fn project_deletion_is_atomic_and_preserves_retention_and_late_upload_gc() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    f.fs.begin_write(&f.admin, &id, "/pending", WriteMode::Create, None)
        .await
        .unwrap();
    assert_eq!(
        delete(&f).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    let outcome =
        f.fs.change_write(&f.admin, &id, WriteChange::Abort)
            .await
            .unwrap();
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        delete(&f).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    assert!(f.fs.projects.get(&f.admin.project).await.is_ok());
    assert!(f.fs.repo.writable(&f.admin.project).await.unwrap());
    assert_eq!(f.fs.repo.write_epoch(&f.admin.project).await.unwrap(), 1);
    kv.reject.store(false, Ordering::Release);
    delete(&f).await.unwrap();
    let project = &f.admin.project;
    assert_eq!(
        kv.last_batch
            .lock()
            .unwrap()
            .iter()
            .map(|mutation| {
                let KvMutation::Delete(key) = mutation else {
                    panic!("Deletion batch must not contain puts")
                };
                key.clone()
            })
            .collect::<Vec<_>>(),
        vec![
            format!("project:files:{project}"),
            format!("project:fs:write:{project}"),
            format!("project:fs:write_epoch:{project}"),
            format!("project:record:{project}"),
        ]
    );
    assert_eq!(f.fs.repo.write_epoch(project).await.unwrap(), 0);
    assert_eq!(
        f.fs.repo.write_session(project, &id).await.unwrap(),
        Some(outcome.clone())
    );
    f.fs.repo.initialize().await.unwrap();
    // A previously issued ticket can still deliver bytes after deletion.
    // 删除前签发的票据仍可能在删除后送达字节。
    f.fs.content
        .put(project, &id, bytes::Bytes::from_static(b"late"))
        .await
        .unwrap();
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
    assert_eq!(
        f.fs.repo.content_state(project, &id).await.unwrap(),
        Some(ContentState::Deleting)
    );
    f.fs.expire_writes(outcome.expires_at_ms).await.unwrap();
    assert!(f
        .fs
        .repo
        .write_session(project, &id)
        .await
        .unwrap()
        .is_none());
    f.fs.repo.initialize().await.unwrap();
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-114", "status":"not_applicable",
            "source":"src/sms/projects.rs:delete_unreferenced; src/storage/kv/rocksdb.rs:apply_atomic",
            "reason":"Publication moves a fixed four-element stack array, not a Vec reserved from Project/session counts. Each key contains the same validated canonical UUID; RocksDB appends only these four actual mutations. Detached task/Arc/guard sizes are fixed and no new input-dependent capacity calculation is introduced."
        })
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-113", "status":"not_applicable",
            "source":"src/sms/projects.rs:1; src/storage/kv/atomic.rs:KvMutation,AtomicWriteError",
            "reason":"This hunk imports existing guard and mutation types only. A use declaration constructs no values and reserves no collections; the actual fixed-size deletion batch is checked separately."
        })
    );
}

#[tokio::test]
async fn project_deletion_unknown_ack_preserves_whole_batch() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    kv.lose_ack.store(true, Ordering::Release);
    assert_eq!(delete(&f).await.unwrap_err().code(), Code::Unavailable);
    kv.sync().await.unwrap();
    for prefix in [
        "project:record",
        "project:files",
        "project:fs:write",
        "project:fs:write_epoch",
    ] {
        assert_eq!(
            kv.get(&format!("{prefix}:{}", f.admin.project))
                .await
                .unwrap(),
            None
        );
    }
}

#[tokio::test]
async fn cancelled_project_deletion_holds_membership_through_atomic_completion() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    kv.pause.store(true, Ordering::Release);
    let projects = f.fs.projects.clone();
    let id = f.admin.project.clone();
    let caller = tokio::spawn(async move {
        let guard = projects.membership.clone().write_owned().await;
        projects.delete_unreferenced(&id, guard).await
    });
    tokio::time::timeout(Duration::from_secs(2), kv.entered.notified())
        .await
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert!(f.fs.projects.membership.try_write().is_err());
    assert!(f.fs.projects.get(&f.admin.project).await.is_ok());
    kv.resume.notify_one();
    let _guard = tokio::time::timeout(Duration::from_secs(2), f.fs.projects.membership.write())
        .await
        .unwrap();
    assert_eq!(
        Status::from(f.fs.projects.get(&f.admin.project).await.unwrap_err()).code(),
        Code::NotFound
    );
    assert_eq!(f.fs.repo.write_epoch(&f.admin.project).await.unwrap(), 0);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn project_deletion_remains_atomic_after_rocksdb_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let id;
    {
        let kv = Arc::new(crate::storage::kv::RocksDbKvStore::new(directory.path()).unwrap());
        let repo = crate::sms::projects::ProjectRepository::new(kv.clone());
        id = repo.create("delete", "", "").await.unwrap().project_id;
        kv.put(&format!("project:fs:write:{id}"), &b"true".to_vec())
            .await
            .unwrap();
        kv.put(&format!("project:fs:write_epoch:{id}"), &b"9".to_vec())
            .await
            .unwrap();
        let guard = repo.membership.clone().write_owned().await;
        repo.delete_unreferenced(&id, guard).await.unwrap();
    }
    let kv = crate::storage::kv::RocksDbKvStore::new(directory.path()).unwrap();
    for prefix in [
        "project:record",
        "project:files",
        "project:fs:write",
        "project:fs:write_epoch",
    ] {
        assert_eq!(kv.get(&format!("{prefix}:{id}")).await.unwrap(), None);
    }
}
