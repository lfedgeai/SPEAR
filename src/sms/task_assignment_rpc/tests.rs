//! Verify that assignment state, not the notification log, is authoritative.
//! 验证分配状态是权威来源，不依赖通知日志。
use super::*;
use crate::proto::spearlet::ReconcileTaskAssignmentsNowRequest;
use crate::sms::services::task_assignment_service::AssignmentReplaceResult;
use crate::sms::tasks::placement::affected_nodes;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Periodic reconciliation uses persisted deletion intent even when no ACK arrives.
/// 周期对账根据持久化删除意图收尾，不依赖删除确认送达。
#[tokio::test]
async fn periodic_reconciliation_completes_deletion_without_ack() {
    use crate::proto::sms::{Instance, InstanceStatus, TaskStatus};
    let service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    let task = Task {
        task_id: "pending".into(),
        status: TaskStatus::Deleting as i32,
        deletion_requested_at: 1,
        ..Default::default()
    };
    service
        .tasks
        .test_registry()
        .write()
        .await
        .register_task(task.clone())
        .await
        .unwrap();
    service
        .tasks
        .test_task_repository()
        .upsert_task(&task)
        .await
        .unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let instance = Instance {
        instance_id: "active".into(),
        task_id: task.task_id.clone(),
        node_uuid: "node".into(),
        status: InstanceStatus::Running as i32,
        created_at_ms: now,
        updated_at_ms: now,
        last_seen_ms: now,
        ..Default::default()
    };
    use crate::proto::sms::instance_registry_service_server::InstanceRegistryService;
    // This member predates the persisted deletion intent. / 此成员在持久化删除意图前已登记。
    service
        .instance_execution_index
        .observe_instance(instance.clone())
        .await
        .unwrap();
    service
        .report_instance(Request::new(crate::proto::sms::InstanceObservation {
            sequence: 1,
            snapshot: Some(instance),
        }))
        .await
        .unwrap();
    service.reconcile_all_task_assignments().await.unwrap();
    assert!(service
        .tasks
        .test_task_repository()
        .get_task("pending")
        .await
        .unwrap()
        .is_some());
    service
        .retire_instance(Request::new(crate::proto::sms::RetireInstanceRequest {
            instance_id: "active".into(),
            task_id: "pending".into(),
            node_uuid: "node".into(),
        }))
        .await
        .unwrap();
    // No CompleteTaskDeletion call: the next periodic pass must finish the work.
    // 不调用 CompleteTaskDeletion：下一轮周期扫描必须完成收尾。
    service.reconcile_all_task_assignments().await.unwrap();
    assert!(service
        .tasks
        .test_task_repository()
        .get_task("pending")
        .await
        .unwrap()
        .is_none());
    assert!(service
        .tasks
        .test_registry()
        .read()
        .await
        .get_task("pending")
        .await
        .unwrap()
        .is_none());
    service.reconcile_all_task_assignments().await.unwrap();
    assert!(service
        .task_assignment_service
        .list_task_assignments("pending")
        .await
        .is_empty());
}
use crate::proto::sms::{Node, TaskPlacementAssignment};
use crate::proto::spearlet::{
    instance_service_server::{InstanceService, InstanceServiceServer},
    DestroyInstanceRequest, DestroyInstanceResponse, ReconcileTaskAssignmentsNowResponse,
};
use crate::sms::services::task_assignment_service::TaskAssignmentService;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_stream::wrappers::TcpListenerStream;

struct NotificationServer {
    assignments: Arc<TaskAssignmentService>,
    observed: mpsc::UnboundedSender<(String, Vec<TaskPlacementAssignment>)>,
}

#[tonic::async_trait]
impl InstanceService for NotificationServer {
    async fn destroy_instance(
        &self,
        _: Request<DestroyInstanceRequest>,
    ) -> Result<Response<DestroyInstanceResponse>, Status> {
        Err(Status::unimplemented("not used"))
    }

    async fn reconcile_task_assignments_now(
        &self,
        request: Request<ReconcileTaskAssignmentsNowRequest>,
    ) -> Result<Response<ReconcileTaskAssignmentsNowResponse>, Status> {
        let task_id = request.into_inner().task_id;
        let snapshot = self.assignments.list_task_assignments(&task_id).await;
        self.observed.send((task_id, snapshot)).unwrap();
        // A failed hint must not roll back committed placement state.
        // 提示失败不能回滚已经提交的分配状态。
        Err(Status::unavailable("notification unavailable"))
    }
}

#[test]
fn affected_nodes_include_removed_placements_without_duplicates() {
    let item = |node: &str| TaskPlacementAssignment {
        node_uuid: node.into(),
        ..Default::default()
    };
    let result = AssignmentReplaceResult {
        upserts: vec![item("a"), item("b"), item("a")],
        deletes: vec![item("b"), item("c")],
        ..Default::default()
    };
    assert_eq!(
        affected_nodes(&result),
        HashSet::from(["a".into(), "b".into(), "c".into()])
    );
    assert!(affected_nodes(&AssignmentReplaceResult::default()).is_empty());
}

#[tokio::test]
async fn notification_observes_committed_upsert_and_removal_without_event_log() {
    let service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (observed, mut received) = mpsc::unbounded_channel();
    let server = NotificationServer {
        assignments: service.task_assignment_service.clone(),
        observed,
    };
    let handle = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(InstanceServiceServer::new(server))
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    service
        .node_service
        .write()
        .await
        .register_node(Node {
            uuid: "node".into(),
            ip_address: "127.0.0.1".into(),
            port: address.port() as i32,
            // Keep health monitoring from changing the notification destination.
            // 避免健康检查改变通知目标的状态。
            status: "online".into(),
            last_heartbeat: chrono::Utc::now().timestamp(),
            ..Default::default()
        })
        .await
        .unwrap();
    service
        .task_placement()
        .replace("task", HashMap::from([("node".into(), 2)]), 42)
        .await;
    let (task_id, assignments) = tokio::time::timeout(Duration::from_secs(3), received.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task_id, "task");
    assert_eq!(
        assignments,
        vec![TaskPlacementAssignment {
            task_id: "task".into(),
            node_uuid: "node".into(),
            desired_instances: 2,
            generation: 1,
            updated_at_ms: 42,
        }]
    );
    assert_eq!(
        service
            .task_assignment_service
            .list_node_assignments("node")
            .await,
        assignments
    );
    service.task_placement().remove("task", 43).await;
    let (task_id, assignments) = tokio::time::timeout(Duration::from_secs(3), received.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task_id, "task");
    assert!(assignments.is_empty());
    assert!(service
        .task_assignment_service
        .list_node_assignments("node")
        .await
        .is_empty());
    handle.abort();
}

#[tokio::test]
async fn absent_notification_destination_keeps_queryable_assignments() {
    let service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    service
        .task_placement()
        .replace("task", HashMap::from([("offline".into(), 3)]), 7)
        .await;
    let response = TaskPlacementAssignmentServiceTrait::list_node_task_assignments(
        &service,
        Request::new(ListNodeTaskAssignmentsRequest {
            node_uuid: "offline".into(),
        }),
    )
    .await
    .unwrap()
    .into_inner();
    assert_eq!(
        response.assignments,
        vec![TaskPlacementAssignment {
            task_id: "task".into(),
            node_uuid: "offline".into(),
            desired_instances: 3,
            generation: 1,
            updated_at_ms: 7,
        }]
    );
}
