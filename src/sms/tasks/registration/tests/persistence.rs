//! Compensation, cancellation and restart contracts / 补偿、取消与重启契约。
use super::*;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::time::timeout;

#[tokio::test]
async fn failed_writes_remove_projection_but_retain_existing_protection() {
    for (prefix, snapshots, protections) in [
        ("object_consumer:object:", 0, 0),
        ("object_consumer:task:", 0, 0),
        ("task:snapshot:", 0, 1),
        ("task:endpoint:", 1, 1),
    ] {
        let kv = Arc::new(FaultKv::default());
        let registration = fixture(kv.clone());
        let input = input(&registration).await;
        *kv.fail_prefix.lock().unwrap() = Some(prefix);
        let result = registration.execute(input).await;
        if prefix.starts_with("object_consumer:") {
            assert!(matches!(result, Err(RegistrationError::Consumers(_))));
        } else {
            assert!(matches!(result, Err(RegistrationError::Snapshot(_))));
        }
        assert!(registration
            .registry
            .read()
            .await
            .list_tasks()
            .await
            .unwrap()
            .is_empty());
        let persisted = registration.task_repository.list_tasks().await.unwrap();
        assert_eq!(persisted.len(), snapshots);
        let consumers = registration
            .consumers
            .list_active_consumers("object-a")
            .await
            .unwrap();
        assert_eq!(consumers.len(), protections);
        assert!(registration
            .task_repository
            .resolve_task_by_endpoint("demo-api")
            .await
            .unwrap()
            .is_none());
        if let Some(task) = persisted.first() {
            assert_eq!(consumers[0].consumer_id, task.task_id);
        }
    }
}

#[tokio::test]
async fn cancellation_keeps_membership_and_projection_locked_until_commit() {
    let kv = Arc::new(FaultKv::default());
    let registration = fixture(kv.clone());
    let input = input(&registration).await;
    let project_id = input.project_id.clone();
    kv.pause_snapshot.store(true, Ordering::Release);
    let worker = registration.clone();
    let caller = tokio::spawn(async move { worker.execute(input).await });
    timeout(Duration::from_secs(2), kv.entered.notified())
        .await
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert!(registration.projects.membership.try_write().is_err());
    assert!(registration.registry.try_read().is_err());
    // The same write guard gates Project deletion; no sleep-based race.
    // Project 删除使用同一写锁，不依赖 sleep 制造竞争。
    let projects = registration.projects.clone();
    let snapshots = registration.task_repository.clone();
    let deleting = tokio::spawn(async move {
        let guard = projects.membership.clone().write_owned().await;
        let tasks = snapshots.list_tasks().await.unwrap();
        if tasks.iter().any(|t| t.project_id == project_id) {
            return false;
        }
        projects
            .delete_unreferenced(&project_id, guard)
            .await
            .unwrap();
        true
    });
    // Closing admission must wait for the orphaned RPC's durable commit.
    // 关闭准入必须等待已失去 RPC 调用方的写入完成持久化。
    let mut drain = Box::pin(registration.mutation_tracker.drain());
    assert!(futures::poll!(&mut drain).is_pending());
    kv.resume.notify_one();
    timeout(Duration::from_secs(2), drain).await.unwrap();
    assert!(!timeout(Duration::from_secs(2), deleting)
        .await
        .unwrap()
        .unwrap());
    let tasks = registration.task_repository.list_tasks().await.unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(
        registration
            .registry
            .read()
            .await
            .list_tasks()
            .await
            .unwrap(),
        tasks
    );
    assert_eq!(
        registration
            .consumers
            .list_active_consumers("object-a")
            .await
            .unwrap()[0]
            .consumer_id,
        tasks[0].task_id
    );
    assert!(registration
        .projects
        .get(&tasks[0].project_id)
        .await
        .is_ok());
    registration.mutation_tracker.drain().await;
    assert!(matches!(
        registration.mutation_tracker.spawn(async {}),
        Err(SmsError::ServiceUnavailable(_))
    ));
}

#[tokio::test]
async fn deletion_winning_membership_lock_rejects_registration() {
    let registration = fixture(Arc::new(MemoryKvStore::new()));
    let input = input(&registration).await;
    let guard = registration.projects.membership.clone().write_owned().await;
    let worker = registration.clone();
    let project_id = input.project_id.clone();
    let caller = tokio::spawn(async move { worker.execute(input).await });
    registration
        .projects
        .delete_unreferenced(&project_id, guard)
        .await
        .unwrap();
    assert!(matches!(
        caller.await.unwrap(),
        Err(RegistrationError::Project(SmsError::NotFound(_)))
    ));
    assert!(registration
        .task_repository
        .list_tasks()
        .await
        .unwrap()
        .is_empty());
    assert!(registration
        .consumers
        .list_active_consumers("object-a")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn cancelled_registration_still_compensates_a_later_write_failure() {
    let kv = Arc::new(FaultKv::default());
    let registration = fixture(kv.clone());
    let input = input(&registration).await;
    kv.pause_snapshot.store(true, Ordering::Release);
    *kv.fail_prefix.lock().unwrap() = Some("task:endpoint:");
    let worker = registration.clone();
    let caller = tokio::spawn(async move { worker.execute(input).await });
    timeout(Duration::from_secs(2), kv.entered.notified())
        .await
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert!(registration.registry.try_read().is_err());
    kv.resume.notify_one();
    // Acquiring the writer's guard proves compensation has reached its boundary.
    // 获取写入方的锁证明补偿已到达完成边界。
    let registry = timeout(Duration::from_secs(2), registration.registry.read())
        .await
        .unwrap();
    assert!(registry.list_tasks().await.unwrap().is_empty());
    assert!(registration.projects.membership.try_write().is_ok());
    let snapshots = registration.task_repository.list_tasks().await.unwrap();
    assert_eq!(snapshots.len(), 1);
    let protection = registration
        .consumers
        .list_active_consumers("object-a")
        .await
        .unwrap();
    assert_eq!(protection.len(), 1);
    assert_eq!(protection[0].consumer_id, snapshots[0].task_id);
    assert!(registration
        .task_repository
        .resolve_task_by_endpoint("demo-api")
        .await
        .unwrap()
        .is_none());
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn reopened_rocksdb_restores_task_endpoint_and_object_protection() {
    use crate::storage::kv::RocksDbKvStore;
    let directory = tempfile::tempdir().unwrap();
    let task = {
        let kv = Arc::new(RocksDbKvStore::new(directory.path()).unwrap());
        let registration = fixture(kv.clone());
        let task = registration
            .execute(input(&registration).await)
            .await
            .unwrap();
        kv.sync().await.unwrap();
        task
    };
    let registration = fixture(Arc::new(RocksDbKvStore::new(directory.path()).unwrap()));
    assert_eq!(
        registration
            .task_repository
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert_eq!(
        registration
            .task_repository
            .resolve_task_by_endpoint("demo-api")
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert_eq!(
        registration
            .projects
            .get(&task.project_id)
            .await
            .unwrap()
            .project_id,
        task.project_id
    );
    let consumers = registration
        .consumers
        .list_active_consumers("object-a")
        .await
        .unwrap();
    assert_eq!(consumers.len(), 1);
    assert_eq!(consumers[0].consumer_id, task.task_id);
    registration
        .registry
        .write()
        .await
        .restore_persisted_tasks(registration.task_repository.list_tasks().await.unwrap())
        .await
        .unwrap();
    assert_eq!(
        registration
            .registry
            .read()
            .await
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task)
    );
}
