//! Mutually exclusive liveness categories and heartbeat boundaries.
//! 互斥的存活分类与心跳边界。
use super::*;

fn instance(status: i32, last_seen_ms: i64) -> Instance {
    Instance {
        status,
        last_seen_ms,
        ..Default::default()
    }
}

#[test]
fn overview_categories_preserve_unknown_and_exclude_terminated() {
    let records = [
        instance(InstanceStatus::Running as i32, 1_000),
        instance(InstanceStatus::Idle as i32, 900),
        instance(InstanceStatus::Running as i32, 899),
        instance(InstanceStatus::Idle as i32, 0),
        instance(InstanceStatus::Running as i32, 1_001),
        instance(InstanceStatus::Unknown as i32, 1_000),
        instance(999, 1_000),
        instance(InstanceStatus::Terminating as i32, 0),
        instance(InstanceStatus::Terminating as i32, 1_001),
        instance(InstanceStatus::Terminating as i32, 900),
        instance(InstanceStatus::Terminating as i32, 899),
        instance(InstanceStatus::Terminated as i32, 1_000),
    ];
    assert_eq!(
        summarize(&records, 1_000, 100, &Default::default()),
        InstanceOverview {
            total: 11,
            running: 1,
            idle: 1,
            stale: 1,
            terminating: 1,
            stale_terminating: 1,
            unknown: 6,
            ..Default::default()
        }
    );
}

#[test]
fn termination_pages_filter_before_paging_and_count_every_record() {
    let mut records: Vec<_> = (0..21)
        .map(|i| Instance {
            instance_id: format!("{i:02}"),
            ..instance(InstanceStatus::Terminating as i32, 899)
        })
        .collect();
    records.push(Instance {
        instance_id: "fresh".into(),
        ..instance(InstanceStatus::Terminating as i32, 900)
    });
    let page = |stale, after: &str| {
        summarize(
            &records,
            1000,
            100,
            &GetInstanceOverviewRequest {
                stale_terminating: Some(stale),
                after_instance_id: after.into(),
            },
        )
    };
    let first = page(true, "");
    assert_eq!(first.records.len(), 20);
    assert_eq!(first.next_after_instance_id, "19");
    let last = page(true, &first.next_after_instance_id);
    assert_eq!(
        last.records,
        vec![TerminationRecord {
            instance_id: "20".into(),
            last_seen_ms: 899
        }]
    );
    assert!(last.next_after_instance_id.is_empty());
    assert_eq!(
        (last.total, last.stale_terminating, last.terminating),
        (22, 21, 1)
    );
    assert_eq!(
        page(false, "").records,
        vec![TerminationRecord {
            instance_id: "fresh".into(),
            last_seen_ms: 900
        }]
    );
}

#[test]
fn overview_empty_is_a_real_zero_snapshot() {
    assert_eq!(
        summarize(&[], 1_000, 100, &Default::default()),
        InstanceOverview::default()
    );
}

#[test]
fn overview_does_not_mutate_persisted_records() {
    let records = vec![instance(InstanceStatus::Running as i32, 1)];
    let before = records.clone();
    assert_eq!(
        summarize(&records, 1_000, 100, &Default::default()).stale,
        1
    );
    assert_eq!(records, before);
}

#[tokio::test]
async fn overview_excludes_completed_projections_without_deleting_records() {
    use crate::proto::sms::{Execution, ExecutionStatus};
    use crate::sms::instance_execution_index::InstanceExecutionIndex;
    let index = InstanceExecutionIndex::default();
    for (id, created_at_ms, execution_task) in [
        ("projection", 0, "task"),
        ("reported", 1, "task"),
        ("mismatched", 0, "other-task"),
    ] {
        index
            .upsert_instance_record(Instance {
                instance_id: id.into(),
                task_id: "task".into(),
                node_uuid: "test-node".into(),
                created_at_ms,
                current_execution_id: id.into(),
                status: InstanceStatus::Running as i32,
                last_seen_ms: 1_000,
                ..Default::default()
            })
            .await
            .unwrap();
        index
            .upsert_execution_record(Execution {
                execution_id: id.into(),
                instance_id: id.into(),
                task_id: execution_task.into(),
                node_uuid: "test-node".into(),
                status: ExecutionStatus::Completed as i32,
                ..Default::default()
            })
            .await
            .unwrap();
    }
    // Terminal submission already removed the synthetic row; the query must change nothing.
    // 终态提交已移除派生行；概览查询自身不能再修改任何记录。
    let before = index.list_all_instances().await.unwrap();
    assert_eq!(before.len(), 2);
    assert!(index.get_instance("projection").await.unwrap().is_none());
    assert_eq!(
        read(&index, 1_000, &Default::default()).await.unwrap(),
        InstanceOverview {
            total: 2,
            running: 2,
            ..Default::default()
        }
    );
    assert_eq!(index.list_all_instances().await.unwrap(), before);
}
