//! Exercise polling against an assignment-only server, without any event service.
//! 使用仅提供分配查询的服务验证轮询，不启动事件服务。
use super::*;
use crate::proto::sms::{
    task_placement_assignment_service_server::{
        TaskPlacementAssignmentService, TaskPlacementAssignmentServiceServer,
    },
    ListNodeTaskAssignmentsRequest, ListNodeTaskAssignmentsResponse, ListTaskAssignmentsRequest,
    ListTaskAssignmentsResponse, TaskPlacementAssignment,
};
use crate::spearlet::config::SpearletConfig;
use crate::spearlet::execution::{runtime::RuntimeManager, TaskExecutionManagerConfig};
use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{Request, Response, Status};

pub(crate) struct SnapshotRequest {
    pub node_uuid: String,
    pub reply: oneshot::Sender<Result<Vec<TaskPlacementAssignment>, Status>>,
}

struct AssignmentServer(mpsc::UnboundedSender<SnapshotRequest>);

#[tonic::async_trait]
impl TaskPlacementAssignmentService for AssignmentServer {
    async fn list_node_task_assignments(
        &self,
        request: Request<ListNodeTaskAssignmentsRequest>,
    ) -> Result<Response<ListNodeTaskAssignmentsResponse>, Status> {
        let (reply, received) = oneshot::channel();
        self.0
            .send(SnapshotRequest {
                node_uuid: request.into_inner().node_uuid,
                reply,
            })
            .unwrap();
        let assignments = received
            .await
            .map_err(|_| Status::unavailable("test closed"))??;
        Ok(Response::new(ListNodeTaskAssignmentsResponse {
            assignments,
        }))
    }

    async fn list_task_assignments(
        &self,
        _: Request<ListTaskAssignmentsRequest>,
    ) -> Result<Response<ListTaskAssignmentsResponse>, Status> {
        Err(Status::unimplemented("not used"))
    }
}

pub(crate) struct Harness {
    pub manager: Arc<TaskExecutionManager>,
    pub requests: mpsc::UnboundedReceiver<SnapshotRequest>,
    server: tokio::task::JoinHandle<()>,
}

impl Harness {
    pub async fn new() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (tx, requests) = mpsc::unbounded_channel();
        let server = tokio::spawn(async move {
            tonic::transport::Server::builder()
                .add_service(TaskPlacementAssignmentServiceServer::new(AssignmentServer(
                    tx,
                )))
                .serve_with_incoming(TcpListenerStream::new(listener))
                .await
                .unwrap();
        });
        let channel = tonic::transport::Endpoint::from_shared(format!("http://{address}"))
            .unwrap()
            .connect_lazy();
        let manager = TaskExecutionManager::new(
            TaskExecutionManagerConfig::default(),
            Arc::new(RuntimeManager::new()),
            Arc::new(SpearletConfig::default()),
            Some(channel),
        )
        .await
        .unwrap();
        Self {
            manager,
            requests,
            server,
        }
    }

    pub async fn next(&mut self) -> SnapshotRequest {
        tokio::time::timeout(Duration::from_secs(3), self.requests.recv())
            .await
            .unwrap()
            .unwrap()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
    }
}

#[tokio::test]
async fn polling_retries_failed_reads_without_an_event_service() {
    let mut harness = Harness::new().await;
    let controller = Arc::new(TaskAssignmentReconciler::new(harness.manager.clone()));
    let worker = controller.clone();
    let run = tokio::spawn(async move { worker.run(Duration::from_millis(20)).await });
    let first = harness.next().await;
    assert_eq!(
        first.node_uuid,
        SpearletConfig::default().compute_node_uuid()
    );
    first
        .reply
        .send(Err(Status::unavailable("offline")))
        .unwrap();
    let second = harness.next().await;
    assert_eq!(second.node_uuid, first.node_uuid);
    second.reply.send(Ok(Vec::new())).unwrap();
    let third = harness.next().await;
    controller.shutdown();
    // Finish the current read/application, then stop without another poll.
    // 完成本轮读取和应用后停止，不再发起下一轮轮询。
    assert!(!run.is_finished());
    third.reply.send(Ok(Vec::new())).unwrap();
    tokio::time::timeout(Duration::from_secs(3), run)
        .await
        .unwrap()
        .unwrap();
    assert!(harness.requests.try_recv().is_err());
}

#[tokio::test]
async fn shutdown_before_start_prevents_initial_poll() {
    let mut harness = Harness::new().await;
    let controller = TaskAssignmentReconciler::new(harness.manager.clone());
    controller.shutdown();
    tokio::time::timeout(
        Duration::from_secs(1),
        controller.run(Duration::from_secs(15)),
    )
    .await
    .unwrap();
    assert!(harness.requests.try_recv().is_err());
}
