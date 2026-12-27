//! Exercise the worker without EventsService or TaskPlacementAssignmentService.
//! 不启动事件服务或分配服务，验证工作循环。
use super::*;
use crate::spearlet::execution::manager::task_sync_tests::Harness;

#[tokio::test]
async fn startup_polls_and_shutdown_finishes_current_cleanup() {
    let mut harness = Harness::new().await;
    harness.add("a").await;
    let controller = Arc::new(TaskStateReconciler::new(harness.manager.clone()));
    let mut group = crate::spearlet::controller::ControllerGroup::new();
    group.register(controller);
    let owner = group.start();
    let (id, reply) = harness.next().await;
    assert_eq!(id, "a");
    let mut drain = Box::pin(owner.shutdown());
    assert!(futures::poll!(&mut drain).is_pending());
    reply
        .send(Ok(crate::proto::sms::GetTaskResponse {
            found: false,
            item: None,
        }))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), drain)
        .await
        .unwrap()
        .unwrap();
    assert!(harness.manager.get_task_by_id("a").is_none());
    assert!(harness.requests.try_recv().is_err());
}

#[tokio::test]
async fn shutdown_before_run_does_not_query_or_delete() {
    let mut harness = Harness::new().await;
    harness.add("a").await;
    let controller = TaskStateReconciler::new(harness.manager.clone());
    controller.shutdown();
    tokio::time::timeout(Duration::from_secs(2), controller.run())
        .await
        .unwrap();
    assert!(harness.requests.try_recv().is_err());
    assert!(harness.manager.get_task_by_id("a").is_some());
}
