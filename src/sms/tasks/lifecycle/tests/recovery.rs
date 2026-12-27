//! Recovery uses the same completion entry point after reopening persisted metadata.
//! 重开持久元数据后，恢复仍使用同一个完成入口。
use super::*;

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn durable_absence_and_cleanup_intent_survive_rocksdb_reopen() {
    use crate::storage::kv::RocksDbKvStore;
    let database = tempfile::tempdir().unwrap();
    {
        let kv = Arc::new(RocksDbKvStore::new(database.path()).unwrap());
        let (app, _root) = fixture(kv).await;
        seed(&app, TaskStatus::Deleting).await;
        // Model process exit after durable removal but before consumer release.
        // 模拟持久删除后、consumer 释放前进程退出。
        app.tasks
            .task_repository
            .delete_task_durable("task")
            .await
            .unwrap();
    }
    {
        let kv = Arc::new(RocksDbKvStore::new(database.path()).unwrap());
        let (app, _root) = fixture(kv).await;
        assert!(app
            .tasks
            .task_repository
            .get_task("task")
            .await
            .unwrap()
            .is_none());
        assert_eq!(
            app.tasks
                .task_repository
                .pending_deletion_cleanup()
                .await
                .unwrap(),
            ["task"]
        );
        assert_eq!(
            app.tasks
                .object_consumer_repository
                .list_active_consumers("object")
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(app
            .complete_deletion("task".into())
            .await
            .unwrap()
            .is_complete());
    }
    let kv = Arc::new(RocksDbKvStore::new(database.path()).unwrap());
    let snapshots = TaskRepository::new(kv.clone());
    assert!(snapshots.get_task("task").await.unwrap().is_none());
    assert!(snapshots
        .pending_deletion_cleanup()
        .await
        .unwrap()
        .is_empty());
    assert!(ObjectConsumerRepository::new(kv)
        .list_active_consumers("object")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn force_request_does_not_bypass_active_instance_protection() {
    use crate::proto::sms::{Instance, InstanceStatus};
    let (app, _root) = fixture(Arc::new(MemoryKvStore::new())).await;
    seed(&app, TaskStatus::Registered).await;
    let now = chrono::Utc::now().timestamp_millis();
    app.index
        .upsert_instance_record(Instance {
            instance_id: "instance".into(),
            task_id: "task".into(),
            node_uuid: "node".into(),
            status: InstanceStatus::Running as i32,
            created_at_ms: now,
            updated_at_ms: now,
            last_seen_ms: now,
            ..Default::default()
        })
        .await
        .unwrap();
    let outcome = app
        .request_deletion("task".into(), "unregister".into(), true)
        .await
        .unwrap();
    let DeletionOutcome::Pending { task, .. } = outcome else {
        panic!("active instance must block completion")
    };
    assert_eq!(task.status, TaskStatus::Deleting as i32);
    assert_eq!(task.desired_replicas, 0);
    assert_eq!(
        task.metadata.get("delete_force").map(String::as_str),
        Some("true")
    );
    assert_eq!(
        app.tasks
            .object_consumer_repository
            .list_active_consumers("object")
            .await
            .unwrap()
            .len(),
        1
    );
}
