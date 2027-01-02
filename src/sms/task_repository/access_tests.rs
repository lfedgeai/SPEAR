//! Deterministic lease exclusion, cancellation, and keyed-entry reclamation.
//! 确定性验证租约互斥、取消与键控条目回收。
use super::*;
use crate::{proto::sms::Task, sms::task_repository::TaskRepository, storage::MemoryKvStore};

#[tokio::test]
async fn task_leases_share_reads_and_exclude_only_the_same_task() {
    let access = TaskAccess::default();
    let first = access.read("first").await;
    let second = access.read("first").await;
    let mut writer = Box::pin(access.write("first"));
    assert!(futures::poll!(writer.as_mut()).is_pending());
    let other = access.write("other").await;
    drop(other);
    drop(first);
    assert!(futures::poll!(writer.as_mut()).is_pending());
    drop(second);
    let writer = writer.await;
    let mut reader = Box::pin(access.read("first"));
    assert!(futures::poll!(reader.as_mut()).is_pending());
    drop(writer);
    drop(reader.await);
    assert!(access.locks.is_empty());
}

#[tokio::test]
async fn cancelled_waiters_do_not_split_or_leak_task_locks() {
    let access = TaskAccess::default();
    let owner = access.write("task").await;
    let mut waiting = Box::pin(access.read("task"));
    assert!(futures::poll!(waiting.as_mut()).is_pending());
    drop(waiting);
    let mut successor = Box::pin(access.write("task"));
    assert!(futures::poll!(successor.as_mut()).is_pending());
    drop(owner);
    drop(successor.await);
    assert!(access.locks.is_empty());
    for _ in 0..64 {
        drop(access.read("task").await);
        assert!(access.locks.is_empty());
    }
}

#[tokio::test]
async fn repository_snapshot_mutations_wait_for_access_lease() {
    let repo = TaskRepository::new(Arc::new(MemoryKvStore::new()));
    let task = Task {
        task_id: "task".into(),
        ..Default::default()
    };
    repo.upsert_task(&task).await.unwrap();
    let lease = repo.access_lease("task").await;
    let mut changed = task.clone();
    changed.description = "changed".into();
    let mut update = Box::pin(repo.upsert_task(&changed));
    assert!(futures::poll!(update.as_mut()).is_pending());
    assert_eq!(repo.get_task("task").await.unwrap(), Some(task));
    repo.upsert_task(&Task {
        task_id: "other".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    drop(lease);
    update.await.unwrap();
    assert_eq!(repo.get_task("task").await.unwrap(), Some(changed));

    let lease = repo.access_lease("task").await;
    let mut deletion = Box::pin(repo.delete_task_durable("task"));
    assert!(futures::poll!(deletion.as_mut()).is_pending());
    assert!(repo.task_exists("task").await.unwrap());
    drop(lease);
    assert!(deletion.await.unwrap());
    assert!(!repo.task_exists("task").await.unwrap());
    assert!(repo.cleanup_pending("task").await.unwrap());
    assert!(repo.access.locks.is_empty());
}
