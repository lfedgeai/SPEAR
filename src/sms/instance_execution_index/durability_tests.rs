//! Verify the public index boundary, including interrupted durable commits.
//! 验证索引公开边界，包括被中断的持久提交。
use super::test_kv::FaultKv;
use super::*;
use crate::proto::sms::ExecutionStatus;
use std::sync::atomic::Ordering;

fn execution(id: &str, clock: i64) -> Execution {
    Execution {
        execution_id: id.into(),
        invocation_id: format!("inv-{id}"),
        task_id: "task".into(),
        node_uuid: "node".into(),
        instance_id: format!("inst-{id}"),
        status: ExecutionStatus::Running as i32,
        started_at_ms: clock,
        updated_at_ms: clock,
        ..Default::default()
    }
}

// Membership comes from an independent node observation. / 成员关系来自独立的节点观测。
fn observed(execution: &Execution) -> Instance {
    Instance {
        instance_id: execution.instance_id.clone(),
        task_id: execution.task_id.clone(),
        node_uuid: execution.node_uuid.clone(),
        status: InstanceStatus::Running as i32,
        created_at_ms: execution.started_at_ms,
        updated_at_ms: execution.updated_at_ms,
        last_seen_ms: execution.updated_at_ms,
        ..Default::default()
    }
}

#[tokio::test]
async fn task_page_capacity_tracks_page_demand_not_membership_size() {
    for (variant, count) in [("control", 16), ("stress", 512)] {
        let idx = InstanceExecutionIndex::default();
        for n in 0..count {
            idx.observe_instance(Instance {
                instance_id: n.to_string(),
                task_id: "task".into(),
                node_uuid: "node".into(),
                status: InstanceStatus::Running as i32,
                created_at_ms: 1,
                updated_at_ms: 100,
                last_seen_ms: 100,
                ..Default::default()
            })
            .await
            .unwrap();
        }
        let limit = 4;
        let (page, _) = idx
            .list_task_instances("task", 100, limit, "")
            .await
            .unwrap();
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-626", "variant": variant, "status": "completed",
                "test": "task_page_capacity_tracks_page_demand_not_membership_size",
                "demand": limit, "sizing": count, "metric": "capacity", "observed": page.capacity()
            })
        );
        // Slice iteration has an exact size hint; returned storage must fit the requested page.
        // 切片迭代器具有精确长度提示，返回存储容量应匹配请求页大小。
        assert_eq!(page.len(), limit);
        assert_eq!(page.capacity(), limit);
    }
}

async fn snapshot(kv: &dyn KvStore) -> Vec<(String, Vec<u8>)> {
    let mut values: Vec<_> = kv
        .scan_prefix("")
        .await
        .unwrap()
        .into_iter()
        .map(|p| (p.key, p.value))
        .collect();
    values.sort();
    values
}

#[cfg(feature = "rocksdb")]
#[tokio::test(flavor = "current_thread")]
async fn execution_commit_allocations_are_independent_of_task_membership() {
    let mut bytes = Vec::new();
    for (variant, members) in [("control", 1), ("stress", 64)] {
        let idx = InstanceExecutionIndex::default();
        for n in 0..members {
            idx.observe_instance(observed(&execution(&n.to_string(), 100)))
                .await
                .unwrap();
        }
        let exe = execution("new", 100);
        let demand = usize::from(!exe.execution_id.is_empty());
        let sizing = idx.task_members(&exe.task_id).await.unwrap().len();
        let (result, observed) =
            crate::storage::kv::allocation_tests::measure(idx.upsert_execution_record(exe)).await;
        assert!(result.unwrap().0);
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({"id":"allocation-2","variant":variant,"status":"completed","test":"execution_commit_allocations_are_independent_of_task_membership","demand":demand,"sizing":sizing,"metric":"bytes","observed":observed})
        );
        bytes.push(observed);
    }
    // The execution batch must not load the owner's member vector.
    // 执行批次不得读取所属任务的成员列表。
    assert!(bytes[0] > 0);
    assert_eq!(bytes[0], bytes[1]);
}

#[cfg(feature = "rocksdb")]
#[tokio::test(flavor = "current_thread")]
async fn recent_limit_does_not_preallocate_unused_history() {
    // Warm the executor before comparing identical demand at different configured limits.
    // 先预热执行器，再比较不同配置上限下相同实际需求的分配。
    InstanceExecutionIndex::default()
        .upsert_execution_record(execution("warm", 100))
        .await
        .unwrap();
    let mut observations = Vec::new();
    for (variant, sizing) in [("control", 16), ("stress", 512)] {
        let idx = InstanceExecutionIndex::new(
            Arc::new(crate::storage::kv::MemoryKvStore::new()),
            sizing,
            1000,
        );
        let input = execution("one", 100);
        let demand = usize::from(!input.execution_id.is_empty());
        let (result, observed) =
            crate::storage::kv::allocation_tests::measure(idx.upsert_execution_record(input)).await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-629", "variant": variant, "status": "completed",
                "test": "recent_limit_does_not_preallocate_unused_history",
                "demand": demand, "sizing": sizing, "metric": "bytes", "observed": observed
            })
        );
        assert_eq!(result.unwrap(), (true, 100));
        assert!(observed > 0);
        observations.push(observed);
    }
    // The limit is a truncation threshold, not an allocation request (Vec::truncate contract).
    // 上限仅是截断阈值，并非分配请求（Vec::truncate 契约）。
    assert_eq!(observations[0], observations[1]);
}

#[tokio::test]
async fn rejected_updates_and_deletes_leave_every_key_unchanged() {
    let kv = Arc::new(FaultKv::default());
    let idx = InstanceExecutionIndex::new(kv.clone(), 2, 1000);
    let exe = execution("one", 100);
    idx.upsert_execution_record(exe.clone()).await.unwrap();
    let before = snapshot(kv.as_ref()).await;
    kv.reject.store(true, Ordering::Release);
    let mut updated = exe.clone();
    updated.status = ExecutionStatus::Completed as i32;
    updated.updated_at_ms = 200;
    assert!(idx.upsert_execution_record(updated).await.is_err());
    assert!(idx.delete_execution_record("one").await.is_err());
    assert!(idx
        .retire(
            &exe.instance_id,
            "task",
            "node",
            RetirementReason::RuntimeStopped,
            200
        )
        .await
        .is_err());
    assert_eq!(snapshot(kv.as_ref()).await, before);
}

#[tokio::test]
async fn unknown_commit_blocks_reads_and_writes_until_sync_recovers() {
    let kv = Arc::new(FaultKv::default());
    let idx = InstanceExecutionIndex::new(kv.clone(), 2, 1000);
    kv.unknown.store(true, Ordering::Release);
    assert!(idx
        .upsert_execution_record(execution("one", 100))
        .await
        .is_err());
    assert!(idx.get_execution("one").await.is_err());
    assert!(idx.get_instance("inst-one").await.is_err());
    assert!(idx.list_task_instances("task", 100, 10, "").await.is_err());
    assert!(idx
        .list_instance_executions("inst-one", 10, "")
        .await
        .is_err());
    assert!(idx.list_executions(None, None, 10, "").await.is_err());
    assert!(idx
        .upsert_execution_record(execution("two", 200))
        .await
        .is_err());
    kv.sync_failed.store(false, Ordering::Release);
    assert_eq!(
        idx.get_execution("one").await.unwrap(),
        Some(execution("one", 100))
    );
    assert_eq!(
        idx.list_instance_executions("inst-one", 10, "")
            .await
            .unwrap()
            .executions
            .len(),
        1
    );
}

#[tokio::test]
async fn cancelled_request_holds_guard_until_native_commit_finishes() {
    let kv = Arc::new(FaultKv::default());
    let idx = InstanceExecutionIndex::new(kv.clone(), 2, 1000);
    kv.pause.store(true, Ordering::Release);
    let writer = idx.clone();
    let request =
        tokio::spawn(async move { writer.upsert_execution_record(execution("one", 100)).await });
    kv.entered.notified().await;
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    assert!(idx.uncertain.try_lock().is_err());
    kv.resume.notify_one();
    assert_eq!(
        idx.get_execution("one").await.unwrap(),
        Some(execution("one", 100))
    );
}

#[tokio::test]
async fn cloned_writers_preserve_all_memberships_and_histories() {
    let idx = InstanceExecutionIndex::default();
    let mut workers = Vec::new();
    for n in 0..32 {
        let writer = idx.clone();
        workers.push(tokio::spawn(async move {
            let exe = execution(&n.to_string(), 100);
            writer.observe_instance(observed(&exe)).await.unwrap();
            writer.upsert_execution_record(exe).await.unwrap()
        }));
    }
    for worker in workers {
        assert!(worker.await.unwrap().0);
    }
    assert_eq!(
        idx.list_task_instances("task", 100, 100, "")
            .await
            .unwrap()
            .0
            .len(),
        32
    );
    assert_eq!(
        idx.list_executions(Some("task"), None, 100, "")
            .await
            .unwrap()
            .0
            .len(),
        32
    );
}

#[tokio::test]
async fn stale_execution_cannot_rewrite_any_view_or_resurrect_instance() {
    let kv = Arc::new(FaultKv::default());
    let idx = InstanceExecutionIndex::new(kv.clone(), 2, 1000);
    let running = execution("one", 100);
    idx.upsert_execution_record(running.clone()).await.unwrap();
    let mut done = running.clone();
    done.status = ExecutionStatus::Completed as i32;
    done.updated_at_ms = 200;
    done.completed_at_ms = 200;
    idx.upsert_execution_record(done).await.unwrap();
    let before = snapshot(kv.as_ref()).await;
    assert_eq!(
        idx.upsert_execution_record(running).await.unwrap(),
        (false, 200)
    );
    assert_eq!(snapshot(kv.as_ref()).await, before);
    assert!(idx.get_instance("inst-one").await.unwrap().is_none());
}

#[tokio::test]
async fn execution_reports_preserve_real_instance_metadata_and_heartbeat() {
    let idx = InstanceExecutionIndex::default();
    let inst = Instance {
        instance_id: "inst-one".into(),
        task_id: "task".into(),
        node_uuid: "node".into(),
        created_at_ms: 10,
        updated_at_ms: 100,
        last_seen_ms: 100,
        status: InstanceStatus::Running as i32,
        bootstrapped: true,
        metadata: HashMap::from([("owner".into(), "runtime".into())]),
        ..Default::default()
    };
    idx.observe_instance(inst.clone()).await.unwrap();
    idx.upsert_execution_record(execution("one", 200))
        .await
        .unwrap();
    assert_eq!(idx.get_instance("inst-one").await.unwrap(), Some(inst));
}

#[tokio::test]
async fn moving_and_deleting_execution_cleans_all_indexes_without_read_side_writes() {
    let kv = Arc::new(FaultKv::default());
    let idx = InstanceExecutionIndex::new(kv.clone(), 2, 1000);
    idx.upsert_execution_record(execution("one", 100))
        .await
        .unwrap();
    let mut moved = execution("one", 200);
    moved.instance_id = "new-instance".into();
    idx.upsert_execution_record(moved.clone()).await.unwrap();
    assert!(idx.get_instance("inst-one").await.unwrap().is_none());
    assert!(idx
        .list_instance_executions("inst-one", 10, "")
        .await
        .unwrap()
        .executions
        .is_empty());
    assert!(idx
        .list_task_instances("task", 200, 10, "")
        .await
        .unwrap()
        .0
        .is_empty());
    assert_eq!(
        idx.list_instance_executions("new-instance", 10, "")
            .await
            .unwrap()
            .executions
            .len(),
        1
    );
    let before = snapshot(kv.as_ref()).await;
    assert!(idx
        .list_task_instances("task", 5000, 10, "")
        .await
        .unwrap()
        .0
        .is_empty());
    assert_eq!(snapshot(kv.as_ref()).await, before);
    assert_eq!(
        idx.delete_execution_record("one").await.unwrap(),
        Some(moved)
    );
    assert!(idx
        .list_executions(None, None, 10, "")
        .await
        .unwrap()
        .0
        .is_empty());
    assert!(idx
        .list_instance_executions("new-instance", 10, "")
        .await
        .unwrap()
        .executions
        .is_empty());
    assert!(idx
        .list_task_instances("task", 200, 10, "")
        .await
        .unwrap()
        .0
        .is_empty());
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn rocksdb_reopen_keeps_records_and_all_query_indexes() {
    let dir = tempfile::tempdir().unwrap();
    {
        let kv = Arc::new(crate::storage::kv::RocksDbKvStore::new(dir.path()).unwrap());
        let idx = InstanceExecutionIndex::new(kv, 2, 1000);
        idx.observe_instance(observed(&execution("one", 100)))
            .await
            .unwrap();
        idx.upsert_execution_record(execution("one", 100))
            .await
            .unwrap();
    }
    let kv = Arc::new(crate::storage::kv::RocksDbKvStore::new(dir.path()).unwrap());
    let idx = InstanceExecutionIndex::new(kv, 2, 1000);
    assert_eq!(
        idx.get_execution("one").await.unwrap(),
        Some(execution("one", 100))
    );
    assert_eq!(
        idx.list_executions(Some("task"), None, 10, "")
            .await
            .unwrap()
            .0
            .len(),
        1
    );
    assert_eq!(
        idx.list_instance_executions("inst-one", 10, "")
            .await
            .unwrap()
            .executions
            .len(),
        1
    );
    assert_eq!(
        idx.list_task_instances("task", 100, 10, "")
            .await
            .unwrap()
            .0
            .len(),
        1
    );
}

#[tokio::test]
async fn task_reassignment_replaces_history_and_removes_old_instance_ownership() {
    let idx = InstanceExecutionIndex::default();
    idx.upsert_execution_record(execution("one", 100))
        .await
        .unwrap();
    let mut reassigned = execution("one", 200);
    reassigned.task_id = "other-task".into();
    reassigned.status = ExecutionStatus::Completed as i32;
    idx.upsert_execution_record(reassigned.clone())
        .await
        .unwrap();
    assert!(idx
        .list_executions(Some("task"), None, 10, "")
        .await
        .unwrap()
        .0
        .is_empty());
    assert_eq!(
        idx.list_executions(Some("other-task"), None, 10, "")
            .await
            .unwrap()
            .0,
        vec![reassigned]
    );
    assert!(idx
        .list_task_instances("task", 200, 10, "")
        .await
        .unwrap()
        .0
        .is_empty());
    assert!(idx.get_instance("inst-one").await.unwrap().is_none());
}

#[tokio::test]
async fn instance_reassignment_cannot_change_membership() {
    let kv = Arc::new(FaultKv::default());
    let idx = InstanceExecutionIndex::new(kv.clone(), 2, 1000);
    let mut inst = Instance {
        instance_id: "inst".into(),
        task_id: "before".into(),
        node_uuid: "node".into(),
        created_at_ms: 1,
        updated_at_ms: 100,
        last_seen_ms: 100,
        status: InstanceStatus::Running as i32,
        ..Default::default()
    };
    idx.observe_instance(inst.clone()).await.unwrap();
    let before = snapshot(kv.as_ref()).await;
    inst.task_id = "after".into();
    inst.updated_at_ms = 200;
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        idx.observe_instance(inst.clone()).await.unwrap(),
        (false, 100)
    );
    assert_eq!(snapshot(kv.as_ref()).await, before);
    kv.reject.store(false, Ordering::Release);
    assert_eq!(idx.observe_instance(inst).await.unwrap(), (false, 100));
    assert!(idx
        .list_task_instances("after", 200, 10, "")
        .await
        .unwrap()
        .0
        .is_empty());
    assert_eq!(
        idx.list_task_instances("before", 200, 10, "")
            .await
            .unwrap()
            .0
            .len(),
        1
    );
}
