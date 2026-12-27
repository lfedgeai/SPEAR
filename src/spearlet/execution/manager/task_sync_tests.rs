//! Real Task RPC tests without EventsService or assignment subscriptions.
//! 不启动 EventsService 或分配订阅的真实 Task RPC 测试。
use super::*;
use crate::proto::sms::{
    self,
    task_service_server::{TaskService, TaskServiceServer},
};
use crate::spearlet::task_sync_materialization_tests::DummyRuntime;
use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{Request, Response, Status};

type Reply = oneshot::Sender<Result<sms::GetTaskResponse, Status>>;
struct TaskServer(mpsc::UnboundedSender<(String, Reply)>);

// Unused RPCs are explicitly rejected; reads go through the real tonic transport.
// 显式拒绝未使用的 RPC；读取经过真实 tonic 传输。
#[tonic::async_trait]
impl TaskService for TaskServer {
    async fn get_task(
        &self,
        request: Request<sms::GetTaskRequest>,
    ) -> Result<Response<sms::GetTaskResponse>, Status> {
        let (tx, rx) = oneshot::channel();
        self.0.send((request.into_inner().task_id, tx)).unwrap();
        rx.await
            .map_err(|_| Status::unavailable("test closed"))?
            .map(Response::new)
    }
    async fn register_task(
        &self,
        _: Request<sms::RegisterTaskRequest>,
    ) -> Result<Response<sms::RegisterTaskResponse>, Status> {
        Err(Status::unimplemented("unused"))
    }
    async fn list_tasks(
        &self,
        _: Request<sms::ListTasksRequest>,
    ) -> Result<Response<sms::ListTasksResponse>, Status> {
        Err(Status::unimplemented("unused"))
    }
    async fn unregister_task(
        &self,
        _: Request<sms::UnregisterTaskRequest>,
    ) -> Result<Response<sms::UnregisterTaskResponse>, Status> {
        Err(Status::unimplemented("unused"))
    }
    async fn delete_task(
        &self,
        _: Request<sms::DeleteTaskRequest>,
    ) -> Result<Response<sms::DeleteTaskResponse>, Status> {
        Err(Status::unimplemented("unused"))
    }
    async fn complete_task_deletion(
        &self,
        _: Request<sms::CompleteTaskDeletionRequest>,
    ) -> Result<Response<sms::CompleteTaskDeletionResponse>, Status> {
        Err(Status::unavailable("ack lost"))
    }
    async fn resolve_endpoint(
        &self,
        _: Request<sms::ResolveEndpointRequest>,
    ) -> Result<Response<sms::ResolveEndpointResponse>, Status> {
        Err(Status::unimplemented("unused"))
    }
    async fn update_task_status(
        &self,
        _: Request<sms::UpdateTaskStatusRequest>,
    ) -> Result<Response<sms::UpdateTaskStatusResponse>, Status> {
        Err(Status::unimplemented("unused"))
    }
    async fn update_task_result(
        &self,
        _: Request<sms::UpdateTaskResultRequest>,
    ) -> Result<Response<sms::UpdateTaskResultResponse>, Status> {
        Err(Status::unimplemented("unused"))
    }
}

pub(crate) struct Harness {
    pub(crate) manager: Arc<TaskExecutionManager>,
    pub(crate) requests: mpsc::UnboundedReceiver<(String, Reply)>,
    server: tokio::task::JoinHandle<()>,
}

impl Harness {
    pub(crate) async fn new() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, requests) = mpsc::unbounded_channel();
        let server = tokio::spawn(async move {
            tonic::transport::Server::builder()
                .add_service(TaskServiceServer::new(TaskServer(tx)))
                .serve_with_incoming(TcpListenerStream::new(listener))
                .await
                .unwrap();
        });
        let channel = tonic::transport::Endpoint::from_shared(format!("http://{addr}"))
            .unwrap()
            .connect_lazy();
        let mut runtimes = RuntimeManager::new();
        runtimes
            .register_runtime(
                RuntimeType::Process,
                Box::new(DummyRuntime {
                    ty: RuntimeType::Process,
                }),
            )
            .unwrap();
        let manager = TaskExecutionManager::new(
            TaskExecutionManagerConfig::default(),
            Arc::new(runtimes),
            Arc::new(crate::spearlet::config::SpearletConfig::default()),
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
    pub(crate) async fn add(&self, id: &str) -> Arc<Task> {
        let task = self
            .manager
            .materialize_local_task_from_sms_snapshot(&snapshot(id, sms::TaskStatus::Registered))
            .await
            .unwrap();
        // Model an initialized local task, not an abandoned initialization.
        // 模拟已初始化的本地任务，而非被空闲清理回收的未完成初始化。
        task.set_status(super::super::task::TaskStatus::Ready);
        task
    }
    pub(crate) async fn next(&mut self) -> (String, Reply) {
        timeout(Duration::from_secs(2), self.requests.recv())
            .await
            .unwrap()
            .unwrap()
    }
    fn run(&self) -> tokio::task::JoinHandle<ExecutionResult<()>> {
        let manager = self.manager.clone();
        tokio::spawn(async move { manager.reconcile_local_task_states().await })
    }
}
impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn snapshot(id: &str, status: sms::TaskStatus) -> sms::Task {
    sms::Task {
        task_id: id.into(),
        status: status as i32,
        desired_replicas: 1,
        executable: Some(sms::TaskExecutable {
            checksum_sha256: format!("artifact-{id}"),
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn response(id: &str, status: sms::TaskStatus) -> sms::GetTaskResponse {
    sms::GetTaskResponse {
        found: true,
        item: Some(sms::TaskView {
            task: Some(snapshot(id, status)),
            operational_state: None,
        }),
    }
}

#[tokio::test]
async fn deleting_snapshot_cleans_instances_task_and_artifact_membership_without_events() {
    let mut h = Harness::new().await;
    let task = h.add("a").await;
    h.manager
        .reconcile_task_replica_assignment("a", 2)
        .await
        .unwrap();
    assert_eq!(task.instance_count(), 2);
    let run = h.run();
    let (id, reply) = h.next().await;
    assert_eq!(id, "a");
    reply
        .send(Ok(response("a", sms::TaskStatus::Deleting)))
        .unwrap();
    run.await.unwrap().unwrap();
    assert!(h.manager.get_task_by_id("a").is_none());
    assert!(h.manager.list_instances().is_empty());
    assert_eq!(
        h.manager
            .get_artifact_by_id("artifact-a")
            .unwrap()
            .task_count(),
        0
    );
    assert_eq!(task.status(), super::super::task::TaskStatus::Stopped);
    assert!(!h.manager.replicas.desired.contains_key("a"));
    h.manager.reconcile_local_task_states().await.unwrap();
    assert!(h.requests.try_recv().is_err());
}

#[tokio::test]
async fn missing_task_is_cleaned_but_live_zero_replica_task_is_retained() {
    let mut h = Harness::new().await;
    let task = h.add("a").await;
    h.manager
        .reconcile_task_replica_assignment("a", 0)
        .await
        .unwrap();
    let live = h.run();
    h.next()
        .await
        .1
        .send(Ok(response("a", sms::TaskStatus::Active)))
        .unwrap();
    live.await.unwrap().unwrap();
    assert!(Arc::ptr_eq(&task, &h.manager.get_task_by_id("a").unwrap()));
    let missing = h.run();
    h.next()
        .await
        .1
        .send(Ok(sms::GetTaskResponse {
            found: false,
            item: None,
        }))
        .unwrap();
    missing.await.unwrap().unwrap();
    assert!(h.manager.get_task_by_id("a").is_none());
}

#[tokio::test]
async fn failed_and_invalid_reads_preserve_local_state() {
    let mut h = Harness::new().await;
    let task = h.add("a").await;
    let cases = [
        Err(Status::unavailable("offline")),
        Ok(sms::GetTaskResponse {
            found: true,
            item: None,
        }),
        Ok(sms::GetTaskResponse {
            found: true,
            item: Some(sms::TaskView::default()),
        }),
        Ok(response("wrong", sms::TaskStatus::Deleting)),
        Ok(response("a", sms::TaskStatus::Unknown)),
        Ok(sms::GetTaskResponse {
            found: false,
            item: response("a", sms::TaskStatus::Deleting).item,
        }),
    ];
    for (index, value) in cases.into_iter().enumerate() {
        let run = h.run();
        h.next().await.1.send(value).unwrap();
        let error = run.await.unwrap().unwrap_err();
        if index > 0 {
            assert!(
                matches!(error, ExecutionError::InvalidRequest { message } if message == "invalid task state snapshot")
            );
        } else {
            assert!(matches!(error, ExecutionError::RuntimeError { .. }));
        }
        assert!(Arc::ptr_eq(&task, &h.manager.get_task_by_id("a").unwrap()));
        assert_eq!(
            h.manager
                .get_artifact_by_id("artifact-a")
                .unwrap()
                .task_count(),
            1
        );
    }
}

#[tokio::test]
async fn timeout_preserves_task_and_later_poll_recovers() {
    let mut h = Harness::new().await;
    h.add("a").await;
    let run = h.run();
    let pending = h.next().await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(6)).await;
    assert!(
        matches!(run.await.unwrap(), Err(ExecutionError::RuntimeError { message }) if message == "get_task timed out")
    );
    tokio::time::resume();
    drop(pending);
    assert!(h.manager.get_task_by_id("a").is_some());
    let retry = h.run();
    h.next()
        .await
        .1
        .send(Ok(response("a", sms::TaskStatus::Deleting)))
        .unwrap();
    retry.await.unwrap().unwrap();
    assert!(h.manager.get_task_by_id("a").is_none());
}

#[tokio::test]
async fn one_failed_task_does_not_block_another_deletion() {
    let mut h = Harness::new().await;
    h.add("a").await;
    h.add("b").await;
    let run = h.run();
    for _ in 0..2 {
        let (id, reply) = h.next().await;
        let value = if id == "a" {
            Err(Status::unavailable("offline"))
        } else {
            Ok(response(&id, sms::TaskStatus::Deleting))
        };
        reply.send(value).unwrap();
    }
    assert!(run.await.unwrap().is_err());
    assert!(h.manager.get_task_by_id("a").is_some());
    assert!(h.manager.get_task_by_id("b").is_none());
}

#[tokio::test]
async fn local_temporary_tasks_are_never_queried_or_deleted() {
    let mut h = Harness::new().await;
    let sms_task = h.add("template").await;
    let mut spec = sms_task.spec.clone();
    spec.invocation_type = super::super::artifact::InvocationType::NewTask;
    let artifact = h
        .manager
        .get_artifact_by_id(sms_task.artifact_id())
        .unwrap();
    h.manager
        .create_task_with_id("temporary".into(), &artifact, spec)
        .unwrap();
    h.manager
        .delete_task_runtime("template", None)
        .await
        .unwrap();
    h.manager.reconcile_local_task_states().await.unwrap();
    assert!(h.requests.try_recv().is_err());
    assert!(h.manager.get_task_by_id("temporary").is_some());
}
