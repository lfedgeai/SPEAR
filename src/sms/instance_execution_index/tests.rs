//! Index behavior contracts / 索引行为契约。

use super::{
    is_instance_active_and_fresh, InstanceExecutionIndex, StoredExecutionSummary,
    IDX_INSTANCE_RECENT_EXECUTIONS_PREFIX,
};
use crate::proto::sms::{Execution, ExecutionStatus, Instance, InstanceStatus};
use crate::storage::kv::{serialization, KvStore};
use std::sync::Arc;

#[tokio::test]
async fn replays_and_conflicts_do_not_refresh_received_time() {
    let index = InstanceExecutionIndex::default();
    let mut report = Instance {
        instance_id: "i".into(),
        task_id: "t".into(),
        node_uuid: "n".into(),
        status: InstanceStatus::Idle as i32,
        updated_at_ms: 50_000,
        ..Default::default()
    };
    assert!(!index.observe(4, 10, false, report.clone()).await.unwrap().0);
    assert!(index.observe(4, 10, true, report.clone()).await.unwrap().0);
    assert!(index.observe(4, 99, false, report.clone()).await.unwrap().0);
    report.status = InstanceStatus::Terminating as i32;
    assert!(
        !index
            .observe(4, 100, false, report.clone())
            .await
            .unwrap()
            .0
    );
    assert_eq!(
        index.get_instance("i").await.unwrap().unwrap().last_seen_ms,
        10
    );
    report.updated_at_ms = 100;
    assert!(
        index
            .observe(5, 101, false, report.clone())
            .await
            .unwrap()
            .0
    );
    report.status = InstanceStatus::Running as i32;
    assert!(!index.observe(6, 102, true, report).await.unwrap().0);
    assert_eq!(
        index.get_instance("i").await.unwrap().unwrap().last_seen_ms,
        101
    );
}

#[tokio::test]
async fn retirement_can_arrive_before_first_observation() {
    use super::RetirementReason::RuntimeStopped;
    use crate::proto::sms::RetirementOutcome::*;
    let index = InstanceExecutionIndex::default();
    assert_eq!(
        index
            .retire("i", "t", "n", RuntimeStopped, 10)
            .await
            .unwrap(),
        Applied
    );
    assert_eq!(
        index
            .retire("i", "t", "other", RuntimeStopped, 11)
            .await
            .unwrap(),
        OwnerConflict
    );
    assert_eq!(
        index
            .retire("i", "t", "n", RuntimeStopped, 12)
            .await
            .unwrap(),
        AlreadyRetired
    );
    let report = Instance {
        instance_id: "i".into(),
        task_id: "t".into(),
        node_uuid: "n".into(),
        status: InstanceStatus::Idle as i32,
        ..Default::default()
    };
    assert_eq!(
        index.observe(u64::MAX, 99, true, report).await.unwrap(),
        (false, 10)
    );
    assert!(index.list_all_instances().await.unwrap().is_empty());
}

#[tokio::test]
async fn get_instance_returns_latest_stored_instance() {
    let idx = InstanceExecutionIndex::default();
    let inst = Instance {
        instance_id: "inst-1".to_string(),
        task_id: "task-1".to_string(),
        node_uuid: "node-1".to_string(),
        status: InstanceStatus::Running as i32,
        created_at_ms: 10,
        updated_at_ms: 20,
        last_seen_ms: 20,
        current_execution_id: "exe-1".to_string(),
        metadata: std::collections::HashMap::new(),
        bootstrapped: false,
    };

    idx.observe_instance(inst.clone()).await.unwrap();

    let stored = idx.get_instance("inst-1").await.unwrap().unwrap();
    assert_eq!(stored.instance_id, inst.instance_id);
    assert_eq!(stored.task_id, inst.task_id);
    assert_eq!(stored.node_uuid, inst.node_uuid);
    assert_eq!(stored.status, inst.status);
    assert_eq!(stored.current_execution_id, inst.current_execution_id);
}

#[tokio::test]
async fn execution_history_does_not_require_an_instance_report() {
    let idx = InstanceExecutionIndex::default();
    let running = Execution {
        execution_id: "exe-synthetic-1".to_string(),
        invocation_id: "inv-1".to_string(),
        task_id: "task-synthetic-1".to_string(),
        function_name: "main".to_string(),
        node_uuid: "node-1".to_string(),
        instance_id: "inst-synthetic-1".to_string(),
        status: ExecutionStatus::Running as i32,
        started_at_ms: 100,
        completed_at_ms: 0,
        log_ref: None,
        metadata: std::collections::HashMap::new(),
        updated_at_ms: 100,
    };

    idx.upsert_execution_record(running.clone()).await.unwrap();
    assert!(idx
        .get_instance(&running.instance_id)
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        idx.get_execution(&running.execution_id).await.unwrap(),
        Some(running.clone())
    );

    let terminal = Execution {
        status: ExecutionStatus::Failed as i32,
        completed_at_ms: 200,
        updated_at_ms: 200,
        ..running.clone()
    };

    idx.upsert_execution_record(terminal.clone()).await.unwrap();
    let stored = idx.get_instance(&terminal.instance_id).await.unwrap();
    assert!(stored.is_none());

    let (instances, _) = idx
        .list_task_instances(&terminal.task_id, 200, 10, "")
        .await
        .unwrap();
    assert!(instances.is_empty());
    idx.upsert_execution_record(terminal.clone()).await.unwrap();
    assert!(idx
        .get_instance(&terminal.instance_id)
        .await
        .unwrap()
        .is_none());
}

#[test]
fn instance_activity_requires_non_terminated_and_fresh_status() {
    assert!(is_instance_active_and_fresh(
        InstanceStatus::Running as i32,
        1_000,
        1_100,
        500,
    ));
    assert!(!is_instance_active_and_fresh(
        InstanceStatus::Terminated as i32,
        1_000,
        1_100,
        500,
    ));
    assert!(!is_instance_active_and_fresh(
        InstanceStatus::Running as i32,
        1_000,
        2_000,
        500,
    ));
}

#[tokio::test]
async fn delete_instance_removes_active_instance_and_blocks_stale_upsert() {
    let idx = InstanceExecutionIndex::default();
    let running = Instance {
        instance_id: "inst-delete-1".to_string(),
        task_id: "task-delete-1".to_string(),
        node_uuid: "node-1".to_string(),
        status: InstanceStatus::Running as i32,
        created_at_ms: 100,
        updated_at_ms: 100,
        last_seen_ms: 100,
        current_execution_id: String::new(),
        metadata: std::collections::HashMap::new(),
        bootstrapped: false,
    };

    idx.observe_instance(running.clone()).await.unwrap();

    let (instances, _) = idx
        .list_task_instances("task-delete-1", 100, 10, "")
        .await
        .unwrap();
    assert_eq!(instances.len(), 1);

    let delete_payload = Instance {
        updated_at_ms: 200,
        last_seen_ms: 200,
        ..running.clone()
    };

    use super::RetirementReason::*;
    use crate::proto::sms::RetirementOutcome::*;
    for (reason, now, expected) in [
        (OwnerDeletedUnconfirmed, 200, Applied),
        (RuntimeStopped, 201, Applied),
        (RuntimeStopped, 202, AlreadyRetired),
    ] {
        assert_eq!(
            idx.retire(
                &delete_payload.instance_id,
                &delete_payload.task_id,
                &running.node_uuid,
                reason,
                now
            )
            .await
            .unwrap(),
            expected
        );
    }
    for clock in [150, 200, 300] {
        let late = Instance {
            updated_at_ms: clock,
            ..running.clone()
        };
        assert_eq!(idx.observe_instance(late).await.unwrap(), (false, 200));
    }

    assert!(idx.get_instance("inst-delete-1").await.unwrap().is_none());
    let (instances, _) = idx
        .list_task_instances("task-delete-1", 200, 10, "")
        .await
        .unwrap();
    assert!(instances.is_empty());

    let stale_running = Instance {
        updated_at_ms: 150,
        last_seen_ms: 150,
        ..running
    };

    idx.observe_instance(stale_running.clone()).await.unwrap();

    assert!(idx.get_instance("inst-delete-1").await.unwrap().is_none());
    let (instances, _) = idx
        .list_task_instances("task-delete-1", 200, 10, "")
        .await
        .unwrap();
    assert!(instances.is_empty());
}

#[tokio::test]
async fn list_executions_uses_started_at_index_for_pagination() {
    let idx = InstanceExecutionIndex::default();
    for (execution_id, started_at_ms) in [("exe-1", 100), ("exe-2", 300), ("exe-3", 200)] {
        idx.upsert_execution_record(Execution {
            execution_id: execution_id.to_string(),
            invocation_id: format!("inv-{}", execution_id),
            task_id: "task-1".to_string(),
            function_name: "main".to_string(),
            node_uuid: "node-1".to_string(),
            instance_id: "inst-1".to_string(),
            status: ExecutionStatus::Completed as i32,
            started_at_ms,
            completed_at_ms: started_at_ms + 10,
            log_ref: None,
            metadata: std::collections::HashMap::new(),
            updated_at_ms: started_at_ms + 20,
        })
        .await
        .unwrap();
    }

    let (page1, token1) = idx.list_executions(None, None, 2, "").await.unwrap();
    assert_eq!(
        page1
            .iter()
            .map(|e| e.execution_id.as_str())
            .collect::<Vec<_>>(),
        vec!["exe-2", "exe-3"]
    );
    assert!(!token1.is_empty());

    let (page2, token2) = idx.list_executions(None, None, 2, &token1).await.unwrap();
    assert_eq!(
        page2
            .iter()
            .map(|e| e.execution_id.as_str())
            .collect::<Vec<_>>(),
        vec!["exe-1"]
    );
    assert!(token2.is_empty());
}

#[tokio::test]
async fn late_running_report_cannot_reopen_terminal_execution() {
    let idx = InstanceExecutionIndex::default();
    let running = Execution {
        execution_id: "exe-synth".to_string(),
        invocation_id: "inv-synth".to_string(),
        task_id: "task-synth".to_string(),
        function_name: "main".to_string(),
        node_uuid: "node-synth".to_string(),
        instance_id: "inst-synth".to_string(),
        status: ExecutionStatus::Running as i32,
        started_at_ms: 100,
        completed_at_ms: 0,
        log_ref: None,
        metadata: std::collections::HashMap::new(),
        updated_at_ms: 100,
    };

    idx.upsert_execution_record(running.clone()).await.unwrap();

    assert!(idx.get_instance("inst-synth").await.unwrap().is_none());

    let failed = Execution {
        status: ExecutionStatus::Failed as i32,
        completed_at_ms: 130,
        updated_at_ms: 130,
        ..running.clone()
    };

    idx.upsert_execution_record(failed.clone()).await.unwrap();
    assert_eq!(
        idx.upsert_execution_record(Execution {
            updated_at_ms: 140,
            ..running
        })
        .await
        .unwrap(),
        (false, 130)
    );
    assert_eq!(idx.get_execution("exe-synth").await.unwrap(), Some(failed));

    assert!(idx.get_instance("inst-synth").await.unwrap().is_none());
    let (instances, _) = idx
        .list_task_instances("task-synth", 130, 10, "")
        .await
        .unwrap();
    assert!(instances.is_empty());
}

#[tokio::test]
async fn terminal_execution_preserves_entire_node_observation() {
    let idx = InstanceExecutionIndex::default();
    let reported = Instance {
        instance_id: "inst-reported".to_string(),
        task_id: "task-reported".to_string(),
        node_uuid: "node-reported".to_string(),
        status: InstanceStatus::Running as i32,
        created_at_ms: 90,
        updated_at_ms: 100,
        last_seen_ms: 100,
        current_execution_id: "exe-reported".to_string(),
        metadata: std::collections::HashMap::new(),
        bootstrapped: false,
    };
    idx.observe_instance(reported.clone()).await.unwrap();

    let completed = Execution {
        execution_id: "exe-reported".to_string(),
        invocation_id: "inv-reported".to_string(),
        task_id: "task-reported".to_string(),
        function_name: "main".to_string(),
        node_uuid: "node-reported".to_string(),
        instance_id: "inst-reported".to_string(),
        status: ExecutionStatus::Completed as i32,
        started_at_ms: 95,
        completed_at_ms: 120,
        log_ref: None,
        metadata: std::collections::HashMap::new(),
        updated_at_ms: 120,
    };

    idx.upsert_execution_record(completed.clone())
        .await
        .unwrap();

    let stored = idx.get_instance("inst-reported").await.unwrap().unwrap();
    assert_eq!(stored, reported);
    let (instances, _) = idx
        .list_task_instances("task-reported", 120, 10, "")
        .await
        .unwrap();
    assert_eq!(instances.len(), 1);
    assert_eq!(
        instances[0].current_execution_id,
        reported.current_execution_id
    );
}

#[tokio::test]
async fn list_task_instances_keeps_full_active_projection_beyond_previous_cap() {
    let idx = InstanceExecutionIndex::default();
    let now_ms = 1_000_i64;

    for n in 0..300 {
        let inst = Instance {
            instance_id: format!("inst-{n}"),
            task_id: "task-many".to_string(),
            node_uuid: format!("node-{}", n % 5),
            status: InstanceStatus::Running as i32,
            created_at_ms: now_ms - 10,
            updated_at_ms: now_ms + n as i64,
            last_seen_ms: now_ms + n as i64,
            current_execution_id: String::new(),
            metadata: std::collections::HashMap::new(),
            bootstrapped: false,
        };
        idx.observe_instance(inst.clone()).await.unwrap();
    }

    let mut page_token = String::new();
    let mut total = 0usize;
    loop {
        let (page, next) = idx
            .list_task_instances("task-many", now_ms + 1_000, 80, &page_token)
            .await
            .unwrap();
        total += page.len();
        if next.is_empty() {
            break;
        }
        page_token = next;
    }

    assert_eq!(total, 300);
}

#[tokio::test]
async fn list_instance_executions_surfaces_retention_watermark_after_eviction() {
    let idx = InstanceExecutionIndex::new(
        Arc::new(crate::storage::kv::MemoryKvStore::new()),
        2,
        120_000,
    );

    for (execution_id, started_at_ms) in [("exe-1", 100), ("exe-2", 200), ("exe-3", 300)] {
        idx.upsert_execution_record(Execution {
            execution_id: execution_id.to_string(),
            invocation_id: format!("inv-{}", execution_id),
            task_id: "task-retention".to_string(),
            function_name: "main".to_string(),
            node_uuid: "node-1".to_string(),
            instance_id: "inst-retention".to_string(),
            status: ExecutionStatus::Completed as i32,
            started_at_ms,
            completed_at_ms: started_at_ms + 10,
            log_ref: None,
            metadata: std::collections::HashMap::new(),
            updated_at_ms: started_at_ms + 20,
        })
        .await
        .unwrap();
    }

    let page = idx
        .list_instance_executions("inst-retention", 10, "")
        .await
        .unwrap();
    assert_eq!(
        page.executions
            .iter()
            .map(|execution| execution.execution_id.as_str())
            .collect::<Vec<_>>(),
        vec!["exe-3", "exe-2"]
    );
    assert!(page.retention.retention_limited);
    assert_eq!(page.retention.evicted_before_started_at_ms, 100);
    assert_eq!(page.retention.retention_limit, 2);
    assert!(page.next_page_token.is_empty());
}

#[tokio::test]
async fn list_instance_executions_reads_current_payload_without_retention() {
    let kv: Arc<dyn KvStore> = Arc::new(crate::storage::kv::MemoryKvStore::new());
    let idx = InstanceExecutionIndex::new(kv.clone(), 2, 120_000);
    let legacy_key = format!("{}{}", IDX_INSTANCE_RECENT_EXECUTIONS_PREFIX, "inst-legacy");
    let legacy_value = serialization::serialize(&super::StoredRecentExecutionsView {
        summaries: vec![StoredExecutionSummary {
            execution_id: "exe-legacy".to_string(),
            task_id: "task-legacy".to_string(),
            status: ExecutionStatus::Completed as i32,
            started_at_ms: 100,
            completed_at_ms: 120,
            function_name: "main".to_string(),
        }],
        retention: None,
    })
    .unwrap();
    kv.put(&legacy_key, &legacy_value).await.unwrap();

    let page = idx
        .list_instance_executions("inst-legacy", 10, "")
        .await
        .unwrap();
    assert_eq!(page.executions.len(), 1);
    assert_eq!(page.executions[0].execution_id, "exe-legacy");
    assert!(!page.retention.retention_limited);
    assert_eq!(page.retention.evicted_before_started_at_ms, 0);
    assert_eq!(page.retention.retention_limit, 2);
}

#[tokio::test]
async fn list_executions_filters_by_task_and_status() {
    let idx = InstanceExecutionIndex::default();
    for (execution_id, task_id, status, started_at_ms) in [
        ("exe-a", "task-a", ExecutionStatus::Completed as i32, 100),
        ("exe-b", "task-b", ExecutionStatus::Completed as i32, 200),
        ("exe-c", "task-a", ExecutionStatus::Failed as i32, 300),
    ] {
        idx.upsert_execution_record(Execution {
            execution_id: execution_id.to_string(),
            invocation_id: format!("inv-{}", execution_id),
            task_id: task_id.to_string(),
            function_name: "main".to_string(),
            node_uuid: "node-1".to_string(),
            instance_id: "inst-1".to_string(),
            status,
            started_at_ms,
            completed_at_ms: started_at_ms + 10,
            log_ref: None,
            metadata: std::collections::HashMap::new(),
            updated_at_ms: started_at_ms + 20,
        })
        .await
        .unwrap();
    }

    let (page, token) = idx
        .list_executions(Some("task-a"), Some("completed"), 10, "")
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].execution_id, "exe-a");
    assert!(token.is_empty());
}
