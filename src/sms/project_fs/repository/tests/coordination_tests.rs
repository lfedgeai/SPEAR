//! Real-entry concurrency tests for per-file, namespace, quota and policy guards.
//! 通过真实入口验证文件、命名空间、配额及策略守卫的并发行为。
use super::{test_kv::ObservedKv, *};
use crate::sms::project_fs::{service::ProjectFileSystem, test_support::Fixture};
use std::{sync::atomic::Ordering, time::Duration};
use tonic::Code;

const WAIT: Duration = Duration::from_secs(5);

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn same_directory_files_publish_independently_while_same_file_waits() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 48).await;
    f.fs.mkdir(&f.admin, "/dir").await.unwrap();
    f.create("/dir/a", b"old-a").await;
    f.create("/dir/b", b"old-b").await;
    let a =
        f.fs.open(&f.admin, "/dir/a", "replace", None)
            .await
            .unwrap();
    let competitor =
        f.fs.open(&f.admin, "/dir/a", "replace", None)
            .await
            .unwrap();
    f.fs.write(&f.admin, &a.handle_id, 0, b"new-a")
        .await
        .unwrap();
    f.fs.write(&f.admin, &competitor.handle_id, 0, b"loser")
        .await
        .unwrap();
    f.fs.prepare(&f.admin, &a.handle_id).await;
    f.fs.prepare(&f.admin, &competitor.handle_id).await;
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let first = tokio::spawn(async move { fs.commit(&access, &a.handle_id).await });
    tokio::time::timeout(WAIT, kv.entered.notified())
        .await
        .unwrap();

    let mut same = Box::pin(f.fs.commit(&f.admin, &competitor.handle_id));
    assert!(futures::poll!(same.as_mut()).is_pending());
    tokio::time::timeout(WAIT, async {
        let b =
            f.fs.open(&f.admin, "/dir/b", "replace", None)
                .await
                .unwrap();
        f.fs.write(&f.admin, &b.handle_id, 0, b"new-b")
            .await
            .unwrap();
        f.fs.close(&f.admin, &b.handle_id).await.unwrap();
        f.fs.move_entry(&f.admin, "/dir/b", "/dir/renamed")
            .await
            .unwrap();
        f.fs.mkdir(&f.admin, "/dir/independent").await.unwrap();
    })
    .await
    .unwrap();
    assert!(futures::poll!(same.as_mut()).is_pending());
    kv.resume.notify_one();
    first.await.unwrap().unwrap();
    assert_eq!(same.await.unwrap_err().code(), Code::Aborted);
    assert_eq!(f.bytes("/dir/a").await, b"new-a");
    assert_eq!(f.bytes("/dir/renamed").await, b"new-b");
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 4);
    f.fs.repo.initialize().await.unwrap();
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn paused_directory_move_revalidates_waiting_paths_without_blocking_other_subtrees() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.fs.mkdir(&f.admin, "/source").await.unwrap();
    f.create("/source/file", b"before").await;
    let writer =
        f.fs.open(&f.admin, "/source/file", "replace", None)
            .await
            .unwrap();
    f.fs.write(&f.admin, &writer.handle_id, 0, b"after")
        .await
        .unwrap();
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let moving = tokio::spawn(async move { fs.move_entry(&access, "/source", "/moved").await });
    tokio::time::timeout(WAIT, kv.entered.notified())
        .await
        .unwrap();
    let mut stale = Box::pin(f.fs.mkdir(&f.admin, "/source/late"));
    assert!(futures::poll!(stale.as_mut()).is_pending());
    tokio::time::timeout(WAIT, f.fs.mkdir(&f.admin, "/other"))
        .await
        .unwrap()
        .unwrap();
    let mut publication = Box::pin(f.fs.close(&f.admin, &writer.handle_id));
    assert!(futures::poll!(publication.as_mut()).is_pending());
    kv.resume.notify_one();
    moving.await.unwrap().unwrap();
    assert_eq!(stale.await.unwrap_err().code(), Code::NotFound);
    assert_eq!(publication.await.unwrap().path, "/moved/file");
    assert_eq!(f.bytes("/moved/file").await, b"after");
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn same_name_creation_has_one_winner_and_quota_remains_exact() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let (a, b) = tokio::join!(f.fs.mkdir(&f.admin, "/same"), f.fs.mkdir(&f.admin, "/same"));
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(
        a.err().or_else(|| b.err()).unwrap().code(),
        Code::AlreadyExists
    );
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 1);
    f.fs.remove_entry(&f.admin, "/same").await.unwrap();

    let mut config = f.config.clone();
    config.max_nodes = 1;
    let fs = ProjectFileSystem::new(config, kv, f.fs.projects.clone(), f.tasks.clone())
        .await
        .unwrap();
    let (a, b) = tokio::join!(fs.mkdir(&f.admin, "/a"), fs.mkdir(&f.admin, "/b"));
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(
        a.err().or_else(|| b.err()).unwrap().code(),
        Code::ResourceExhausted
    );
    assert_eq!(fs.repo.count(&f.admin.project).await.unwrap(), 1);
    fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn directory_delete_and_child_create_cannot_leave_an_orphan() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.fs.mkdir(&f.admin, "/parent").await.unwrap();
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let deleting = tokio::spawn(async move { fs.remove_entry(&access, "/parent").await });
    tokio::time::timeout(WAIT, kv.entered.notified())
        .await
        .unwrap();
    let mut creating = Box::pin(f.fs.mkdir(&f.admin, "/parent/child"));
    assert!(futures::poll!(creating.as_mut()).is_pending());
    kv.resume.notify_one();
    deleting.await.unwrap().unwrap();
    assert_eq!(creating.await.unwrap_err().code(), Code::NotFound);
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 0);
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn reciprocal_directory_moves_terminate_without_cycles() {
    let f = Fixture::new().await;
    f.fs.mkdir(&f.admin, "/a").await.unwrap();
    f.fs.mkdir(&f.admin, "/b").await.unwrap();
    let (a, b) = tokio::time::timeout(WAIT, async {
        tokio::join!(
            f.fs.move_entry(&f.admin, "/a", "/b/a"),
            f.fs.move_entry(&f.admin, "/b", "/a/b"),
        )
    })
    .await
    .unwrap();
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 2);
    f.fs.repo.initialize().await.unwrap();
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn cancelled_content_publication_fences_gc_and_policy_revocation() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let task = f.task(&f.admin.project, "writer").await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    f.create("/file", b"old").await;
    let writer = f.fs.open(&task, "/file", "replace", None).await.unwrap();
    f.fs.write(&task, &writer.handle_id, 0, b"saved")
        .await
        .unwrap();
    f.fs.prepare(&task, &writer.handle_id).await;
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let caller = task.clone();
    let id = writer.handle_id.clone();
    let writing = tokio::spawn(async move { fs.commit(&caller, &id).await });
    tokio::time::timeout(WAIT, kv.entered.notified())
        .await
        .unwrap();
    writing.abort();
    assert!(writing.await.unwrap_err().is_cancelled());
    let mut revoke = Box::pin(f.fs.settings(&f.admin, Some(false)));
    let mut gc = Box::pin(f.fs.collect_garbage());
    assert!(futures::poll!(revoke.as_mut()).is_pending());
    assert!(futures::poll!(gc.as_mut()).is_pending());
    kv.resume.notify_one();
    // Both queued futures must keep being polled, just like independent requests.
    // 两个已排队 future 都必须继续被驱动，模拟独立请求。
    let (revoked, collected) = tokio::time::timeout(WAIT, async { tokio::join!(revoke, gc) })
        .await
        .unwrap();
    assert!(!revoked.unwrap());
    collected.unwrap();
    assert_eq!(f.bytes("/file").await, b"saved");
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    assert_eq!(
        f.fs.close(&task, &writer.handle_id)
            .await
            .unwrap()
            .content_revision,
        2
    );
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn directory_move_validates_only_its_subtree() {
    let mut reads = Vec::new();
    for unrelated in [1, 32] {
        let kv = Arc::new(ObservedKv::default());
        let f = Fixture::with_kv(kv.clone(), 16, 24).await;
        f.fs.mkdir(&f.admin, "/source").await.unwrap();
        f.create("/source/file", b"data").await;
        for index in 0..unrelated {
            f.fs.mkdir(&f.admin, &format!("/other{index}"))
                .await
                .unwrap();
        }
        kv.node_reads.store(0, Ordering::Relaxed);
        f.fs.move_entry(&f.admin, "/source", "/moved")
            .await
            .unwrap();
        reads.push(kv.node_reads.load(Ordering::Relaxed));
        assert_eq!(f.bytes("/moved/file").await, b"data");
        assert_eq!(kv.whole_scans.load(Ordering::Relaxed), 0);
        f.fs.repo.initialize().await.unwrap();
    }
    assert_eq!(reads[0], reads[1]);
}
