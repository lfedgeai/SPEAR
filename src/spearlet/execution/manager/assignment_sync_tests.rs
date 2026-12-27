//! Verify snapshot safety using real gRPC calls and controlled responses.
//! 通过真实 gRPC 调用和受控响应验证快照安全性。
use super::*;
use crate::proto::sms::TaskPlacementAssignment;
use crate::spearlet::task_assignments::tests::{Harness, SnapshotRequest};
use tonic::Status;

fn assignment(request: &SnapshotRequest, task_id: &str) -> TaskPlacementAssignment {
    TaskPlacementAssignment {
        task_id: task_id.into(),
        node_uuid: request.node_uuid.clone(),
        desired_instances: 0,
        generation: 1,
        updated_at_ms: 1,
    }
}

fn reconcile(manager: &Arc<TaskExecutionManager>) -> tokio::task::JoinHandle<ExecutionResult<()>> {
    let manager = manager.clone();
    tokio::spawn(async move { manager.reconcile_assignments_from_sms(None).await })
}

#[tokio::test]
async fn failed_read_preserves_targets_and_later_snapshot_recovers() {
    let mut harness = Harness::new().await;
    harness.manager.replicas.desired.insert("task".into(), 2);
    let first = reconcile(&harness.manager);
    harness
        .next()
        .await
        .reply
        .send(Err(Status::unavailable("offline")))
        .unwrap();
    assert!(matches!(
        first.await.unwrap(),
        Err(ExecutionError::RuntimeError { .. })
    ));
    assert_eq!(*harness.manager.replicas.desired.get("task").unwrap(), 2);

    let second = reconcile(&harness.manager);
    let request = harness.next().await;
    let snapshot = vec![assignment(&request, "task")];
    request.reply.send(Ok(snapshot)).unwrap();
    second.await.unwrap().unwrap();
    assert_eq!(*harness.manager.replicas.desired.get("task").unwrap(), 0);

    // A target may outlive a failed materialization. A valid empty node snapshot clears it.
    // 物化失败后可能仅留下目标；有效的节点空快照也必须清除这种目标。
    harness
        .manager
        .replicas
        .desired
        .insert("unmaterialized".into(), 3);
    assert!(harness.manager.get_task_by_id("unmaterialized").is_none());
    let third = reconcile(&harness.manager);
    harness.next().await.reply.send(Ok(vec![])).unwrap();
    third.await.unwrap().unwrap();
    assert_eq!(
        *harness
            .manager
            .replicas
            .desired
            .get("unmaterialized")
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn invalid_snapshots_do_not_partially_apply() {
    let mut harness = Harness::new().await;
    harness.manager.replicas.desired.insert("task".into(), 2);
    for invalid in ["node", "duplicate", "empty"] {
        let run = reconcile(&harness.manager);
        let request = harness.next().await;
        let valid = assignment(&request, "task");
        let mut bad = valid.clone();
        match invalid {
            "node" => bad.node_uuid = "another-node".into(),
            "empty" => bad.task_id = "".into(),
            _ => {}
        }
        request.reply.send(Ok(vec![valid, bad])).unwrap();
        match run.await.unwrap() {
            Err(ExecutionError::InvalidRequest { message }) => {
                assert_eq!(message, "invalid node task assignment snapshot");
            }
            result => panic!("expected invalid snapshot, got {result:?}"),
        }
        assert_eq!(*harness.manager.replicas.desired.get("task").unwrap(), 2);
        assert_eq!(harness.manager.replicas.desired.len(), 1);
    }
}

#[tokio::test]
async fn read_timeout_preserves_targets_and_releases_sync_lock() {
    let mut harness = Harness::new().await;
    harness.manager.replicas.desired.insert("task".into(), 2);
    let run = reconcile(&harness.manager);
    let stalled = harness.next().await;
    // Pause only after the socket request arrived, avoiding timer/IO auto-advance races.
    // 请求到达后才暂停时钟，避免自动推进时间与网络 I/O 竞争。
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(11)).await;
    match run.await.unwrap() {
        Err(ExecutionError::RuntimeError { message }) => {
            assert_eq!(message, "list_node_task_assignments timed out");
        }
        result => panic!("expected timeout, got {result:?}"),
    }
    tokio::time::resume();
    drop(stalled);
    assert_eq!(*harness.manager.replicas.desired.get("task").unwrap(), 2);
    let retry = reconcile(&harness.manager);
    let request = harness.next().await;
    let snapshot = vec![assignment(&request, "task")];
    request.reply.send(Ok(snapshot)).unwrap();
    retry.await.unwrap().unwrap();
    assert_eq!(*harness.manager.replicas.desired.get("task").unwrap(), 0);
}

#[tokio::test]
async fn concurrent_reconciliation_serializes_fetch_and_apply() {
    let mut harness = Harness::new().await;
    let first = reconcile(&harness.manager);
    let request = harness.next().await;
    let clone = harness.manager.as_ref().clone();
    let second = clone.reconcile_assignments_from_sms(None);
    tokio::pin!(second);
    assert!(futures::poll!(&mut second).is_pending());
    assert!(harness.requests.try_recv().is_err());
    request.reply.send(Ok(vec![])).unwrap();
    first.await.unwrap().unwrap();
    let respond = async {
        let request = harness.next().await;
        let snapshot = vec![assignment(&request, "task")];
        request.reply.send(Ok(snapshot)).unwrap();
    };
    let (result, ()) = tokio::join!(second, respond);
    result.unwrap();
    assert_eq!(*harness.manager.replicas.desired.get("task").unwrap(), 0);
}

#[tokio::test]
async fn filtered_empty_snapshot_only_clears_requested_target() {
    let mut harness = Harness::new().await;
    harness.manager.replicas.desired.insert("task".into(), 2);
    harness.manager.replicas.desired.insert("other".into(), 3);
    let manager = harness.manager.clone();
    let run =
        tokio::spawn(async move { manager.reconcile_assignments_from_sms(Some("task")).await });
    harness.next().await.reply.send(Ok(vec![])).unwrap();
    run.await.unwrap().unwrap();
    assert_eq!(*harness.manager.replicas.desired.get("task").unwrap(), 0);
    assert_eq!(*harness.manager.replicas.desired.get("other").unwrap(), 3);
}
