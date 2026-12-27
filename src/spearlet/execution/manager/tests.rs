use super::*;
use crate::proto::spearlet::InvokeRequest;
use crate::spearlet::execution::instance;
use crate::spearlet::execution::runtime;
use crate::spearlet::execution::runtime::{Runtime, RuntimeCapabilities, RuntimeType};
use async_trait::async_trait;
use std::collections::HashMap as StdHashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex as StdMutex;
use std::time::{Duration, SystemTime};
use tokio::time::sleep;

// Build the same pending record shape admitted by Invocation::submit.
// 构造与 Invocation::submit 接纳记录一致的初始形态。
fn test_response(id: &str, status: &str) -> crate::spearlet::execution::ExecutionResponse {
    crate::spearlet::execution::ExecutionResponse {
        execution_id: id.into(),
        invocation_id: id.into(),
        task_id: "task".into(),
        function_name: "main".into(),
        instance_id: String::new(),
        output_data: Vec::new(),
        status: status.into(),
        error_message: None,
        execution_time_ms: 0,
        metadata: Default::default(),
        timestamp: SystemTime::now(),
    }
}

#[test]
fn cancellation_survives_late_running_and_completion_until_safe_expiry() {
    let state = ExecutionState::default();
    state.admit(test_response("x", "pending")).unwrap();
    state.start("x", Some("instance")).unwrap();
    assert!(state.cancel("x", Some("deleted")).unwrap());
    assert!(!state.cancel("x", Some("other")).unwrap());
    let mut reason = None;
    assert_eq!(
        state
            .settle("x", RuntimeExecutionStatus::Completed, &mut reason)
            .public_status,
        "cancelled"
    );
    assert_eq!(reason.as_deref(), Some("deleted"));
    assert!(state.start("x", None).is_err());
    state.worker_result(test_response("x", "running"));
    let later = SystemTime::now() + Duration::from_secs(10);
    state.expire(later, Duration::ZERO);
    assert!(state.admit(test_response("x", "pending")).is_err());
    state.runtime_result(test_response("x", "completed"));
    let response = state.get("x").unwrap();
    assert_eq!(response.status, "cancelled");
    assert_eq!(response.error_message.as_deref(), Some("deleted"));
    state.unbind("instance", "x");
    state.expire(later, Duration::ZERO);
    assert!(state.get("x").is_none());
    state.admit(test_response("x", "pending")).unwrap();
    assert_eq!(
        state
            .settle("x", RuntimeExecutionStatus::Timeout, &mut None)
            .public_status,
        "timeout"
    );
    assert!(!state.cancel("x", Some("too late")).unwrap());
}

// Observe archive calls in order without depending on an SMS server.
// 按顺序观测归档调用，无需依赖 SMS 服务。
#[derive(Default, Debug)]
struct CompletionArchive(StdMutex<Vec<String>>);

#[async_trait]
impl ExecutionArchiveWriter for CompletionArchive {
    async fn append_logs(
        &self,
        _: &str,
        seq: u64,
        lines: Vec<ArchiveLogLine>,
    ) -> Result<super::super::archive::ArchiveAppendResult, super::super::archive::ArchiveError>
    {
        let accepted = lines.len() as u64;
        self.0
            .lock()
            .unwrap()
            .extend(lines.into_iter().map(|l| l.message));
        Ok(super::super::archive::ArchiveAppendResult {
            acked_seq: seq + accepted - 1,
            next_seq: seq + accepted,
            truncated: false,
            accepted,
        })
    }
    async fn put_artifact(
        &self,
        _: &str,
        _: super::super::archive::ArchiveArtifact,
    ) -> Result<(), super::super::archive::ArchiveError> {
        unreachable!()
    }
    async fn finalize(&self, _: &str) -> Result<(), super::super::archive::ArchiveError> {
        self.0.lock().unwrap().push("sealed".into());
        Ok(())
    }
}

#[tokio::test]
async fn early_or_late_completion_claims_one_permit_once() {
    let id = "completion-order-test";
    for early in [true, false] {
        let pending = PendingCompletions::default();
        let semaphore = Arc::new(Semaphore::new(1));
        let ctx = InflightAsyncExecution {
            _permit: semaphore.clone().acquire_owned().await.unwrap(),
            invocation_id: "inv".into(),
            task_id: "task".into(),
            function_name: "main".into(),
            instance: Arc::new(TaskInstance::new(
                "task".into(),
                instance::InstanceConfig {
                    task_id: "task".into(),
                    artifact_id: "artifact".into(),
                    runtime_type: RuntimeType::Process,
                    runtime_config: Default::default(),
                    task_config: Default::default(),
                    artifact: None,
                    environment: Default::default(),
                    resource_limits: Default::default(),
                    network_config: Default::default(),
                    max_concurrent_requests: 1,
                    request_timeout_ms: 1000,
                },
            )),
            started_at_ms: 1,
            log_next_seq: 2,
            runtime_log_cursor: 0,
        };
        let event = |status| ExecutionCompletionEvent {
            execution_id: id.into(),
            execution_status: status,
            completed_at_ms: 2,
            duration_ms: 1,
            output: vec![1],
            error_message: None,
            runtime_metadata: Default::default(),
        };
        pending.begin(id);
        let claim = if early {
            assert!(pending
                .record_completion(event(RuntimeExecutionStatus::Failed))
                .is_none());
            assert!(pending
                .record_completion(event(RuntimeExecutionStatus::Cancelled))
                .is_none());
            pending.register_context(id, ctx)
        } else {
            assert!(pending.register_context(id, ctx).is_none());
            pending.record_completion(event(RuntimeExecutionStatus::Failed))
        }
        .unwrap();
        assert_eq!(claim.1.execution_status, RuntimeExecutionStatus::Failed);
        assert!(pending
            .record_completion(event(RuntimeExecutionStatus::Completed))
            .is_none());
        assert_eq!(semaphore.available_permits(), 0);
        let manager = TaskExecutionManager::new(
            Default::default(),
            Arc::new(RuntimeManager::new()),
            Arc::new(Default::default()),
            None,
        )
        .await
        .unwrap();
        let mut manager = manager.as_ref().clone();
        let archive = Arc::new(CompletionArchive::default());
        manager.archive_writer = archive.clone();
        manager
            .executions
            .admit(test_response(id, "running"))
            .unwrap();
        manager.finish_async_execution(claim.0, claim.1).await;
        assert_eq!(
            archive.0.lock().unwrap().as_slice(),
            ["execution_completed status=failed duration_ms=1", "sealed"]
        );
        assert_eq!(manager.get_execution_status(id).unwrap().status, "failed");
        assert_eq!(manager.get_statistics().failed_executions, 1);
        assert_eq!(semaphore.available_permits(), 1);
    }
}

struct DummyRuntime {
    ty: RuntimeType,
}

#[async_trait]
impl Runtime for DummyRuntime {
    fn runtime_type(&self) -> RuntimeType {
        self.ty
    }
    async fn create_instance(
        &self,
        config: &instance::InstanceConfig,
    ) -> super::ExecutionResult<Arc<instance::TaskInstance>> {
        tokio::task::yield_now().await;
        Ok(Arc::new(instance::TaskInstance::new(
            config.task_id.clone(),
            config.clone(),
        )))
    }
    async fn start_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }
    async fn stop_instance(
        &self,
        instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        if let Some(stops) = instance.get_runtime_handle::<AtomicU64>() {
            stops.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
        }
        Ok(())
    }
    async fn execute(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _context: runtime::ExecutionContext,
    ) -> super::ExecutionResult<runtime::RuntimeExecutionResponse> {
        Ok(runtime::RuntimeExecutionResponse::default())
    }
    async fn health_check(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<bool> {
        Ok(true)
    }
    async fn get_metrics(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<StdHashMap<String, serde_json::Value>> {
        Ok(StdHashMap::new())
    }
    async fn scale_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _new_limits: &instance::InstanceResourceLimits,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }
    async fn cleanup_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }
    fn validate_config(&self, _config: &instance::InstanceConfig) -> super::ExecutionResult<()> {
        Ok(())
    }
    fn get_capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities::default()
    }
}

struct DelayedRuntime {
    ty: RuntimeType,
    delay_ms: u64,
    payload: Vec<u8>,
}

#[async_trait]
impl Runtime for DelayedRuntime {
    fn runtime_type(&self) -> RuntimeType {
        self.ty
    }
    async fn create_instance(
        &self,
        config: &instance::InstanceConfig,
    ) -> super::ExecutionResult<Arc<instance::TaskInstance>> {
        Ok(Arc::new(instance::TaskInstance::new(
            config.task_id.clone(),
            config.clone(),
        )))
    }
    async fn start_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }
    async fn stop_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }
    async fn execute(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        context: runtime::ExecutionContext,
    ) -> super::ExecutionResult<runtime::RuntimeExecutionResponse> {
        sleep(Duration::from_millis(self.delay_ms)).await;
        Ok(runtime::RuntimeExecutionResponse::new_sync(
            context.execution_id,
            self.payload.clone(),
            self.delay_ms,
        ))
    }
    async fn health_check(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<bool> {
        Ok(true)
    }
    async fn get_metrics(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<StdHashMap<String, serde_json::Value>> {
        Ok(StdHashMap::new())
    }
    async fn scale_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _new_limits: &instance::InstanceResourceLimits,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }
    async fn cleanup_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }
    fn validate_config(&self, _config: &instance::InstanceConfig) -> super::ExecutionResult<()> {
        Ok(())
    }
    fn get_capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities::default()
    }
}

#[tokio::test]
async fn test_task_execution_manager_creation() {
    let config = TaskExecutionManagerConfig::default();
    let runtime_manager = Arc::new(RuntimeManager::new());

    let manager = TaskExecutionManager::new(
        config,
        runtime_manager,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await;
    assert!(manager.is_ok());
}

#[tokio::test]
async fn worker_owner_closes_admission_and_wakes_queued_requests() {
    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig {
            max_concurrent_executions: 1,
            ..Default::default()
        },
        Arc::new(RuntimeManager::new()),
        Arc::new(Default::default()),
        None,
    )
    .await
    .unwrap();
    let entry = manager.invocation().clone();
    let request = |id: &str| InvokeRequest {
        execution_id: id.into(),
        task_id: "task".into(),
        ..Default::default()
    };
    assert!(matches!(
        entry.submit(request("before")).await,
        Err(ExecutionError::RuntimeError { .. })
    ));
    assert!(manager.get_execution_status("before").is_none());
    let workers = ExecutionWorkers::start(manager.clone()).unwrap();
    assert!(matches!(
        ExecutionWorkers::start(manager.clone()),
        Err(ExecutionError::InvalidConfiguration { .. })
    ));
    let permit = manager.execution_semaphore.acquire().await.unwrap();
    let mut queued = Box::pin(entry.submit(request("queued-shutdown")));
    assert!(futures::poll!(&mut queued).is_pending());
    assert_eq!(manager.get_statistics().pending_executions, 1);
    // Keep the permit held: only shutdown can wake this request.
    // 保持占用许可：只有关闭操作能唤醒该请求。
    timeout(Duration::from_secs(3), workers.shutdown())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        queued.await,
        Err(ExecutionError::ExecutionTerminated { .. })
    ));
    assert_eq!(
        manager
            .get_execution_status("queued-shutdown")
            .unwrap()
            .status,
        "cancelled"
    );
    assert!(entry.submit(request("after")).await.is_err());
    assert!(manager.get_execution_status("after").is_none());
    assert!(ExecutionWorkers::start(manager.clone()).is_err());
    drop(permit);
}

#[tokio::test]
async fn test_execution_statistics() {
    let mut stats = ExecutionStatistics::default();
    assert_eq!(stats.total_executions, 0);
    assert_eq!(stats.successful_executions, 0);
    assert_eq!(stats.failed_executions, 0);

    stats.total_executions = 10;
    stats.successful_executions = 8;
    stats.failed_executions = 2;
    stats.total_execution_time_ms = 5000;
    stats.average_execution_time_ms = 500.0;

    assert_eq!(stats.total_executions, 10);
    assert_eq!(stats.successful_executions, 8);
    assert_eq!(stats.failed_executions, 2);
}

#[test]
fn test_task_execution_manager_config() {
    let config = TaskExecutionManagerConfig::default();
    assert_eq!(config.max_concurrent_executions, 1000);
    assert_eq!(config.max_artifacts, 100);
    assert_eq!(config.max_tasks_per_artifact, 10);
    assert_eq!(config.max_instances_per_task, 50);
}

#[tokio::test]
async fn test_list_executions_page_returns_true_total_and_slice() {
    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        Arc::new(RuntimeManager::new()),
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    for n in 0..3 {
        manager
            .executions
            .admit(crate::spearlet::execution::ExecutionResponse {
                execution_id: format!("exe-{n}"),
                invocation_id: format!("inv-{n}"),
                task_id: "task-page".to_string(),
                function_name: "main".to_string(),
                instance_id: "inst-1".to_string(),
                output_data: Vec::new(),
                status: "completed".to_string(),
                error_message: None,
                execution_time_ms: 10,
                metadata: StdHashMap::new(),
                timestamp: SystemTime::UNIX_EPOCH + Duration::from_secs((10 + n) as u64),
            })
            .unwrap();
    }

    let (page, total) = manager.list_executions_page(Some("task-page"), None, 2, 0);
    assert_eq!(total, 3);
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].execution_id, "exe-2");
    assert_eq!(page[1].execution_id, "exe-1");

    let (tail, total_tail) = manager.list_executions_page(Some("task-page"), None, 2, 2);
    assert_eq!(total_tail, 3);
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].execution_id, "exe-0");
}

#[tokio::test]
async fn invocation_handles_share_admission_and_defaults() {
    let executions = Arc::new(ExecutionState::default());
    let (completion, _events) = mpsc::unbounded_channel();
    let entry = Invocation::new(executions.clone(), completion);
    let mut queue = entry.open();
    assert!(matches!(
        entry.submit(InvokeRequest::default()).await,
        Err(ExecutionError::InvalidRequest { .. })
    ));
    let second = entry.clone();
    for (handle, id) in [(entry, "req-0"), (second, "req-1")] {
        let request = InvokeRequest {
            task_id: "task".into(),
            input: Some(crate::proto::spearlet::Payload {
                data: vec![7; 4096],
                ..Default::default()
            }),
            ..Default::default()
        };
        // Compare buffer identity across admission, not just equivalent bytes.
        // 对比准入前后的缓冲区地址，而不仅是字节内容。
        let payload_address = request.input.as_ref().unwrap().data.as_ptr();
        let mut submission = Box::pin(handle.submit(request));
        assert!(futures::poll!(&mut submission).is_pending());
        let item = queue.try_recv().unwrap();
        assert_eq!(item.execution_context.payload.as_ptr(), payload_address);
        assert_eq!(item.execution_context.execution_id, id);
        assert_eq!(item.invocation_id, id);
        assert_eq!(
            item.execution_context.function_name,
            DEFAULT_ENTRY_FUNCTION_NAME
        );
        assert!(item.execution_context.wait);
        assert!(matches!(
            handle
                .submit(InvokeRequest {
                    execution_id: id.into(),
                    task_id: "task".into(),
                    ..Default::default()
                })
                .await,
            Err(ExecutionError::InvalidRequest { .. })
        ));
        assert!(matches!(
            queue.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        // Complete the oneshot independently of runtime selection.
        // 单独验证单次响应的交付，不依赖运行时选择。
        item.response_sender
            .send(Ok(executions.get(id).unwrap()))
            .unwrap();
        assert_eq!(submission.await.unwrap().execution_id, id);
    }
}

#[tokio::test]
async fn closed_invocation_queue_settles_admission() {
    let executions = Arc::new(ExecutionState::default());
    let (completion, _events) = mpsc::unbounded_channel();
    let handle = Invocation::new(executions.clone(), completion);
    drop(handle.open());
    assert!(matches!(
        handle
            .submit(InvokeRequest {
                task_id: "task".into(),
                ..Default::default()
            })
            .await,
        Err(ExecutionError::RuntimeError { .. })
    ));
    assert_eq!(executions.get("req-0").unwrap().status, "failed");
    assert_eq!(executions.counts(), (0, 0));
}

#[tokio::test]
async fn test_execution_status_tracking() {
    let mut rm = RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DelayedRuntime {
            ty: RuntimeType::Process,
            delay_ms: 200,
            payload: b"ok".to_vec(),
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);

    let cfg = TaskExecutionManagerConfig {
        max_concurrent_executions: 1,
        ..Default::default()
    };
    let manager = TaskExecutionManager::new(
        cfg,
        rm,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let spec_local = crate::spearlet::execution::artifact::ArtifactSpec {
        name: "artifact-long".to_string(),
        version: "1.0.0".to_string(),
        description: None,
        runtime_type: RuntimeType::Process,
        runtime_config: StdHashMap::new(),
        location: None,
        checksum_sha256: None,
        environment: StdHashMap::new(),
        resource_limits: Default::default(),
        invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
        max_execution_timeout_ms: 30000,
        labels: StdHashMap::new(),
    };
    let artifact = manager
        .ensure_artifact_with_id("artifact-long".to_string(), spec_local)
        .unwrap();

    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task_spec = TaskSpec {
        name: "task-long".to_string(),
        task_type: TaskType::HttpHandler,
        runtime_type: artifact.spec.runtime_type,
        entry_point: "main".to_string(),
        handler_config: StdHashMap::new(),
        task_config: StdHashMap::new(),
        environment: artifact.spec.environment.clone(),
        invocation_type: artifact.spec.invocation_type.clone(),
        min_instances: 1,
        max_instances: 10,
        target_concurrency: 100,
        scaling_config: ScalingConfig::default(),
        health_check: HealthCheckConfig::default(),
        timeout_config: TimeoutConfig::default(),
    };
    manager
        .ensure_task_with_id("task-long".to_string(), &artifact, task_spec)
        .unwrap();
    let task = manager.get_task_by_id("task-long").unwrap();
    manager.create_instance_for_task(&task).await.unwrap();

    let req = crate::proto::spearlet::InvokeRequest {
        invocation_id: "inv-long-1".to_string(),
        execution_id: "exec-long-1".to_string(),
        task_id: "task-long".to_string(),
        function_name: crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME.to_string(),
        input: Some(crate::proto::spearlet::Payload {
            content_type: "application/octet-stream".to_string(),
            data: Vec::new(),
        }),
        headers: StdHashMap::new(),
        environment: StdHashMap::new(),
        timeout_ms: 0,
        session_id: String::new(),
        mode: crate::proto::spearlet::ExecutionMode::Async as i32,
        force_new_instance: false,
        metadata: StdHashMap::new(),
    };

    // Hold the only permit so cancellation must win before runtime dispatch.
    // 持有唯一许可，确保取消发生在运行时分发之前。
    let permit = manager
        .execution_semaphore
        .clone()
        .acquire_owned()
        .await
        .unwrap();
    let workers = ExecutionWorkers::start(manager.clone()).unwrap();
    let mut queued = Box::pin(manager.invocation().submit(InvokeRequest {
        execution_id: "cancel-queued".into(),
        ..req.clone()
    }));
    assert!(futures::poll!(&mut queued).is_pending());
    manager
        .request_execution_termination("cancel-queued", Some("queue cancellation".into()))
        .await
        .unwrap();
    drop(permit);
    assert!(matches!(
        queued.await,
        Err(ExecutionError::ExecutionTerminated { .. })
    ));
    assert_eq!(
        manager
            .get_execution_status("cancel-queued")
            .unwrap()
            .status,
        "cancelled"
    );
    let entry = manager.invocation().clone();
    let h = tokio::spawn(async move { entry.submit(req).await });

    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if let Some(s) = manager.get_execution_status("exec-long-1") {
                let status =
                    crate::spearlet::execution::execution_status::ExecutionPublicStatus::from_public_str(
                        &s.status,
                    );
                if matches!(
                    status,
                    crate::spearlet::execution::execution_status::ExecutionPublicStatus::Running
                ) {
                    break;
                }
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    workers.shutdown().await.unwrap();
    let final_resp = h.await.unwrap().unwrap();
    assert_eq!(final_resp.execution_id, "exec-long-1");
    assert_eq!(final_resp.status, "completed");
    assert_eq!(final_resp.output_data, b"ok".to_vec());

    let stored = manager.get_execution_status("exec-long-1").unwrap();
    assert_eq!(stored.status, "completed");
}

#[tokio::test]
async fn test_invocation_requires_preprovisioned_instance() {
    let mut rm = RuntimeManager::new();
    let _ = rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    );
    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        Arc::new(rm),
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let artifact = manager
        .ensure_artifact_with_id(
            "artifact-preprovision".to_string(),
            crate::spearlet::execution::artifact::ArtifactSpec {
                name: "artifact-preprovision".to_string(),
                version: "1.0.0".to_string(),
                description: None,
                runtime_type: RuntimeType::Process,
                runtime_config: StdHashMap::new(),
                location: None,
                checksum_sha256: None,
                environment: StdHashMap::new(),
                resource_limits: Default::default(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                max_execution_timeout_ms: 30_000,
                labels: StdHashMap::new(),
            },
        )
        .unwrap();
    manager
        .ensure_task_with_id(
            "task-preprovision".to_string(),
            &artifact,
            crate::spearlet::execution::task::TaskSpec {
                name: "task-preprovision".to_string(),
                task_type: crate::spearlet::execution::task::TaskType::HttpHandler,
                runtime_type: RuntimeType::Process,
                entry_point: "main".to_string(),
                handler_config: StdHashMap::new(),
                task_config: StdHashMap::new(),
                environment: StdHashMap::new(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                min_instances: 0,
                max_instances: 10,
                target_concurrency: 100,
                scaling_config: crate::spearlet::execution::task::ScalingConfig::default(),
                health_check: crate::spearlet::execution::task::HealthCheckConfig::default(),
                timeout_config: crate::spearlet::execution::task::TimeoutConfig::default(),
            },
        )
        .unwrap();

    let _workers = ExecutionWorkers::start(manager.clone()).unwrap();
    let error = manager
        .invocation()
        .submit(crate::proto::spearlet::InvokeRequest {
            invocation_id: "inv-preprovision".to_string(),
            execution_id: "exec-preprovision".to_string(),
            task_id: "task-preprovision".to_string(),
            function_name: crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME.to_string(),
            input: None,
            headers: StdHashMap::new(),
            environment: StdHashMap::new(),
            timeout_ms: 0,
            session_id: String::new(),
            mode: crate::proto::spearlet::ExecutionMode::Sync as i32,
            force_new_instance: false,
            metadata: StdHashMap::new(),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, ExecutionError::SchedulingError { .. }));
}

#[tokio::test]
async fn test_reconcile_task_replica_assignment_creates_instances() {
    let mut rm = RuntimeManager::new();
    let _ = rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    );
    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig {
            max_instances_per_task: 2,
            ..Default::default()
        },
        Arc::new(rm),
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();
    let artifact = manager
        .ensure_artifact_with_id(
            "artifact-reconcile".to_string(),
            crate::spearlet::execution::artifact::ArtifactSpec {
                name: "artifact-reconcile".to_string(),
                version: "1.0.0".to_string(),
                description: None,
                runtime_type: RuntimeType::Process,
                runtime_config: StdHashMap::new(),
                location: None,
                checksum_sha256: None,
                environment: StdHashMap::new(),
                resource_limits: Default::default(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                max_execution_timeout_ms: 30_000,
                labels: StdHashMap::new(),
            },
        )
        .unwrap();
    manager
        .ensure_task_with_id(
            "task-reconcile".to_string(),
            &artifact,
            crate::spearlet::execution::task::TaskSpec {
                name: "task-reconcile".to_string(),
                task_type: crate::spearlet::execution::task::TaskType::HttpHandler,
                runtime_type: RuntimeType::Process,
                entry_point: "main".to_string(),
                handler_config: StdHashMap::new(),
                task_config: StdHashMap::new(),
                environment: StdHashMap::new(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                min_instances: 0,
                max_instances: 10,
                target_concurrency: 100,
                scaling_config: crate::spearlet::execution::task::ScalingConfig::default(),
                health_check: crate::spearlet::execution::task::HealthCheckConfig::default(),
                timeout_config: crate::spearlet::execution::task::TimeoutConfig::default(),
            },
        )
        .unwrap();

    manager
        .reconcile_task_replica_assignment("task-reconcile", 2)
        .await
        .unwrap();

    let task = manager.get_task_by_id("task-reconcile").unwrap();
    assert_eq!(task.instance_count(), 2);
    assert_eq!(manager.list_instances().len(), 2);

    // Repeated snapshots preserve existing replicas; an empty snapshot scales down, not deletes.
    // 重复快照保留已有副本；空快照仅缩容，不删除 Task。
    let initial_ids: std::collections::HashSet<_> = manager
        .list_instances()
        .iter()
        .map(|instance| instance.id().to_string())
        .collect();
    manager
        .reconcile_node_task_assignments(&StdHashMap::from([("task-reconcile".into(), 2)]))
        .await
        .unwrap();
    assert_eq!(
        manager
            .list_instances()
            .iter()
            .map(|instance| instance.id().to_string())
            .collect::<std::collections::HashSet<_>>(),
        initial_ids
    );
    manager
        .reconcile_node_task_assignments(&StdHashMap::new())
        .await
        .unwrap();
    assert_eq!(task.instance_count(), 0);
    assert!(manager.list_instances().is_empty());
    assert!(manager.get_task_by_id("task-reconcile").is_some());
    assert_eq!(*manager.replicas.desired.get("task-reconcile").unwrap(), 0);
    manager
        .reconcile_node_task_assignments(&StdHashMap::new())
        .await
        .unwrap();
    assert!(manager.list_instances().is_empty());
    // A direct create and reconciliation use the same per-task capacity budget.
    // 直接创建与副本对账共用同一 Task 的容量约束。
    let (a, b, c) = tokio::join!(
        manager.create_instance_for_task(&task),
        manager.create_instance_for_task(&task),
        manager.create_instance_for_task(&task)
    );
    let results = [a, b, c];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 2);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(ExecutionError::ResourceExhausted { .. })))
            .count(),
        1
    );
    assert_eq!(
        manager
            .scheduler
            .list_instances_for_task(&task.id)
            .await
            .len(),
        2
    );
    assert!(manager.get_task_by_id("task-reconcile").is_some());
    assert_eq!(*manager.replicas.desired.get("task-reconcile").unwrap(), 0);
    manager
        .reconcile_node_task_assignments(&StdHashMap::new())
        .await
        .unwrap();
    assert!(manager.list_instances().is_empty());

    // Drop the waiting caller after admission; the next lock holder must see a complete replica.
    // 接纳后丢弃等待方，下一个持锁方仍须看到已完整注册的副本。
    let mut caller = Box::pin(manager.create_instance_for_task(&task));
    assert!(futures::poll!(&mut caller).is_pending());
    drop(caller);
    let _guard = manager.replicas.lock(task.id()).await;
    assert_eq!(task.instance_count(), 1);
    assert_eq!(manager.list_instances().len(), 1);
    assert_eq!(
        manager
            .scheduler
            .list_instances_for_task(&task.id)
            .await
            .len(),
        1
    );
    // A creation queued behind this lock must not publish a replacement during shutdown.
    // 停机时在此锁后排队的创建操作不能发布替代实例。
    let workers = ExecutionWorkers::start(manager.clone()).unwrap();
    let mut late = Box::pin(manager.create_instance_for_task(&task));
    assert!(futures::poll!(&mut late).is_pending());
    workers.stop_admission();
    drop(_guard);
    let (result, drained) = tokio::join!(late, workers.shutdown());
    assert!(matches!(result, Err(ExecutionError::RuntimeError { .. })));
    drained.unwrap();
    assert!(manager.list_instances().is_empty());
    assert_eq!(task.instance_count(), 0);
}

#[tokio::test]
async fn test_underprovisioned_task_is_reconciled_back_to_desired_replicas() {
    let mut rm = RuntimeManager::new();
    let _ = rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    );
    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        Arc::new(rm),
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();
    let artifact = manager
        .ensure_artifact_with_id(
            "artifact-self-heal".to_string(),
            crate::spearlet::execution::artifact::ArtifactSpec {
                name: "artifact-self-heal".to_string(),
                version: "1.0.0".to_string(),
                description: None,
                runtime_type: RuntimeType::Process,
                runtime_config: StdHashMap::new(),
                location: None,
                checksum_sha256: None,
                environment: StdHashMap::new(),
                resource_limits: Default::default(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                max_execution_timeout_ms: 30_000,
                labels: StdHashMap::new(),
            },
        )
        .unwrap();
    manager
        .ensure_task_with_id(
            "task-self-heal".to_string(),
            &artifact,
            crate::spearlet::execution::task::TaskSpec {
                name: "task-self-heal".to_string(),
                task_type: crate::spearlet::execution::task::TaskType::HttpHandler,
                runtime_type: RuntimeType::Process,
                entry_point: "main".to_string(),
                handler_config: StdHashMap::new(),
                task_config: StdHashMap::new(),
                environment: StdHashMap::new(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                min_instances: 0,
                max_instances: 10,
                target_concurrency: 100,
                scaling_config: crate::spearlet::execution::task::ScalingConfig::default(),
                health_check: crate::spearlet::execution::task::HealthCheckConfig::default(),
                timeout_config: crate::spearlet::execution::task::TimeoutConfig::default(),
            },
        )
        .unwrap();

    manager
        .reconcile_task_replica_assignment("task-self-heal", 2)
        .await
        .unwrap();
    let initial_instances: Vec<_> = manager
        .list_instances()
        .into_iter()
        .map(|instance| instance.id().to_string())
        .collect();
    assert_eq!(initial_instances.len(), 2);

    manager
        .drain_and_destroy_instance(&initial_instances[0], Some("manual delete".to_string()))
        .await
        .unwrap();
    manager
        .ensure_task_meets_desired_replicas("task-self-heal")
        .await
        .unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let task = manager.get_task_by_id("task-self-heal").unwrap();
            if task.instance_count() == 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    let task = manager.get_task_by_id("task-self-heal").unwrap();
    let current_instances: Vec<_> = task
        .instances
        .iter()
        .map(|entry| entry.key().clone())
        .collect();
    assert_eq!(current_instances.len(), 2);
    assert!(!current_instances
        .iter()
        .any(|id| id == &initial_instances[0]));

    manager
        .drain_and_destroy_instance(&current_instances[0], None)
        .await
        .unwrap();
    let guard = manager.replicas.lock(task.id()).await;
    // Queue a new assignment ahead of repair while the old target is still visible.
    // 在旧目标仍可见时，先排入新分配，再排入后台修复。
    let assignment = manager.reconcile_task_replica_assignment(task.id(), 0);
    let repair = manager.ensure_task_meets_desired_replicas(task.id());
    tokio::pin!(assignment, repair);
    assert!(futures::poll!(&mut assignment).is_pending());
    assert!(futures::poll!(&mut repair).is_pending());
    assert_eq!(*manager.replicas.desired.get(task.id()).unwrap(), 2);
    drop(guard);
    let (a, b) = tokio::join!(assignment, repair);
    a.unwrap();
    b.unwrap();
    assert_eq!(task.instance_count(), 0);
    assert_eq!(*manager.replicas.desired.get(task.id()).unwrap(), 0);
}

#[tokio::test]
async fn test_stop_instance_removes_from_task_and_manager() {
    let mut rm = RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);

    let config = TaskExecutionManagerConfig::default();
    let manager = TaskExecutionManager::new(
        config,
        rm,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let spec_local = crate::spearlet::execution::artifact::ArtifactSpec {
        name: "artifact-test".to_string(),
        version: "1.0.0".to_string(),
        description: None,
        runtime_type: RuntimeType::Process,
        runtime_config: StdHashMap::new(),
        location: None,
        checksum_sha256: None,
        environment: StdHashMap::new(),
        resource_limits: Default::default(),
        invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
        max_execution_timeout_ms: 30000,
        labels: StdHashMap::new(),
    };
    let artifact = manager
        .ensure_artifact_with_id("artifact-test".to_string(), spec_local)
        .unwrap();
    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task_spec = TaskSpec {
        name: "task-test".to_string(),
        task_type: TaskType::HttpHandler,
        runtime_type: artifact.spec.runtime_type,
        entry_point: "main".to_string(),
        handler_config: StdHashMap::new(),
        task_config: StdHashMap::new(),
        environment: artifact.spec.environment.clone(),
        invocation_type: artifact.spec.invocation_type.clone(),
        min_instances: 1,
        max_instances: 10,
        target_concurrency: 100,
        scaling_config: ScalingConfig::default(),
        health_check: HealthCheckConfig::default(),
        timeout_config: TimeoutConfig::default(),
    };
    let task = manager
        .ensure_task_with_id("task-test".to_string(), &artifact, task_spec)
        .unwrap();
    let instance = manager.create_instance_for_task(&task).await.unwrap();

    assert_eq!(task.instance_count(), 1);
    assert!(manager.get_instance(&instance.id().to_string()).is_some());

    // Both workers may hold the same idle candidate; only one may retire it.
    // 两个工作线程可能持有同一个空闲候选实例，但只能摘除一次。
    let stops = Arc::new(AtomicU64::new(0));
    instance.set_runtime_handle(stops.clone());
    let (first, second) = tokio::join!(
        manager.retire_instance(&instance, StopCause::Idle(Duration::ZERO)),
        manager.retire_instance(&instance, StopCause::Idle(Duration::ZERO))
    );
    first.unwrap();
    second.unwrap();
    assert_eq!(stops.load(Ordering::SeqCst), 1);

    assert_eq!(task.instance_count(), 0);
    assert!(task.get_instance(instance.id()).is_none());
    assert!(manager.get_instance(&instance.id().to_string()).is_none());
}

#[tokio::test]
async fn test_destroy_instance_clears_active_execution_registry() {
    let mut rm = RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);

    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        rm,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let artifact = manager
        .ensure_artifact_with_id(
            "artifact-destroy".to_string(),
            crate::spearlet::execution::artifact::ArtifactSpec {
                name: "artifact-destroy".to_string(),
                version: "1.0.0".to_string(),
                description: None,
                runtime_type: RuntimeType::Process,
                runtime_config: StdHashMap::new(),
                location: None,
                checksum_sha256: None,
                environment: StdHashMap::new(),
                resource_limits: Default::default(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                max_execution_timeout_ms: 30000,
                labels: StdHashMap::new(),
            },
        )
        .unwrap();

    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task = manager
        .ensure_task_with_id(
            "task-destroy".to_string(),
            &artifact,
            TaskSpec {
                name: "task-destroy".to_string(),
                task_type: TaskType::HttpHandler,
                runtime_type: RuntimeType::Process,
                entry_point: "main".to_string(),
                handler_config: StdHashMap::new(),
                task_config: StdHashMap::new(),
                environment: StdHashMap::new(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                min_instances: 1,
                max_instances: 1,
                target_concurrency: 1,
                scaling_config: ScalingConfig::default(),
                health_check: HealthCheckConfig::default(),
                timeout_config: TimeoutConfig::default(),
            },
        )
        .unwrap();

    let instance = manager.create_instance_for_task(&task).await.unwrap();
    instance.set_status(InstanceStatus::Running);
    let started_at_ms = chrono::Utc::now().timestamp_millis();
    let _workers = ExecutionWorkers::start(manager.clone()).unwrap();
    let mut log_next_seq = 1;
    manager
        .executions
        .admit(test_response("exec-destroy-1", "pending"))
        .unwrap();
    manager
        .begin_execution_tracking(
            &instance,
            "inv-destroy-1",
            "main",
            "exec-destroy-1",
            started_at_ms,
            &mut log_next_seq,
        )
        .await
        .unwrap();

    assert_eq!(
        manager.executions.active_ids(instance.id()),
        vec!["exec-destroy-1".to_string()]
    );

    manager
        .delete_task_runtime(task.id(), Some("test destroy".to_string()))
        .await
        .unwrap();

    // Deletion can stop the instance before execute returns Running.
    // 删除可能先于 execute 返回 Running 停止实例。
    let permit = Arc::new(Semaphore::new(1));
    manager
        .handle_running_response(
            outcome::StartedInvocation {
                execution_id: "exec-destroy-1".into(),
                invocation_id: "inv-destroy-1".into(),
                task_id: task.id().into(),
                function_name: "main".into(),
                instance: instance.clone(),
                started_at_ms,
                log_next_seq,
            },
            Default::default(),
            permit.clone().acquire_owned().await.unwrap(),
        )
        .await;
    let _released = tokio::time::timeout(Duration::from_secs(3), permit.acquire())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(manager.get_statistics().failed_executions, 1);
    let execution = manager.get_execution_status("exec-destroy-1").unwrap();
    assert_eq!(instance.current_execution_id(), None);
    assert_eq!(execution.status, "cancelled");
    assert_eq!(
        execution.error_message.as_deref(),
        Some("instance destroyed: test destroy")
    );
    assert!(manager.get_instance(&instance.id().to_string()).is_none());
    assert!(manager.executions.active_ids(instance.id()).is_empty());
    assert!(
        crate::spearlet::execution::host_api::termination::instance_termination_registry()
            .read_termination_request(instance.id())
            .is_none()
    );
}

#[tokio::test]
async fn test_destroy_instance_marks_instance_stopping_before_runtime_stop() {
    use crate::spearlet::execution::instance::InstanceStatus;
    use std::sync::atomic::{AtomicU8, Ordering};

    struct StopStatusRuntime {
        ty: RuntimeType,
        observed_status: Arc<AtomicU8>,
    }

    #[async_trait]
    impl Runtime for StopStatusRuntime {
        fn runtime_type(&self) -> RuntimeType {
            self.ty
        }
        async fn create_instance(
            &self,
            config: &instance::InstanceConfig,
        ) -> super::ExecutionResult<Arc<instance::TaskInstance>> {
            Ok(Arc::new(instance::TaskInstance::new(
                config.task_id.clone(),
                config.clone(),
            )))
        }
        async fn start_instance(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        async fn stop_instance(
            &self,
            instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<()> {
            let code = match instance.status() {
                InstanceStatus::Stopping => 1,
                InstanceStatus::Running => 2,
                InstanceStatus::Stopped => 3,
                _ => 0,
            };
            self.observed_status.store(code, Ordering::SeqCst);
            Ok(())
        }
        async fn execute(
            &self,
            _instance: &Arc<instance::TaskInstance>,
            _context: runtime::ExecutionContext,
        ) -> super::ExecutionResult<runtime::RuntimeExecutionResponse> {
            Ok(runtime::RuntimeExecutionResponse::default())
        }
        async fn health_check(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<bool> {
            Ok(true)
        }
        async fn get_metrics(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<StdHashMap<String, serde_json::Value>> {
            Ok(StdHashMap::new())
        }
        async fn scale_instance(
            &self,
            _instance: &Arc<instance::TaskInstance>,
            _new_limits: &instance::InstanceResourceLimits,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        async fn cleanup_instance(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        fn validate_config(
            &self,
            _config: &instance::InstanceConfig,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        fn get_capabilities(&self) -> RuntimeCapabilities {
            RuntimeCapabilities::default()
        }
    }

    let observed_status = Arc::new(AtomicU8::new(0));
    let mut rm = RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(StopStatusRuntime {
            ty: RuntimeType::Process,
            observed_status: observed_status.clone(),
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);

    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        rm,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let artifact = manager
        .ensure_artifact_with_id(
            "artifact-destroy-status".to_string(),
            crate::spearlet::execution::artifact::ArtifactSpec {
                name: "artifact-destroy-status".to_string(),
                version: "1.0.0".to_string(),
                description: None,
                runtime_type: RuntimeType::Process,
                runtime_config: StdHashMap::new(),
                location: None,
                checksum_sha256: None,
                environment: StdHashMap::new(),
                resource_limits: Default::default(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                max_execution_timeout_ms: 30000,
                labels: StdHashMap::new(),
            },
        )
        .unwrap();

    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task = manager
        .ensure_task_with_id(
            "task-destroy-status".to_string(),
            &artifact,
            TaskSpec {
                name: "task-destroy-status".to_string(),
                task_type: TaskType::HttpHandler,
                runtime_type: RuntimeType::Process,
                entry_point: "main".to_string(),
                handler_config: StdHashMap::new(),
                task_config: StdHashMap::new(),
                environment: StdHashMap::new(),
                invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
                min_instances: 1,
                max_instances: 1,
                target_concurrency: 1,
                scaling_config: ScalingConfig::default(),
                health_check: HealthCheckConfig::default(),
                timeout_config: TimeoutConfig::default(),
            },
        )
        .unwrap();

    let instance = manager.create_instance_for_task(&task).await.unwrap();
    instance.set_status(InstanceStatus::Running);

    manager
        .drain_and_destroy_instance(instance.id(), Some("status transition".to_string()))
        .await
        .unwrap();

    assert_eq!(observed_status.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_cleanup_loop_removes_task_from_artifact() {
    let mut rm = RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);

    let cfg = TaskExecutionManagerConfig {
        cleanup_interval_ms: 10,
        task_idle_timeout_ms: 1,
        ..Default::default()
    };

    let manager = TaskExecutionManager::new(
        cfg,
        rm,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let spec_local = crate::spearlet::execution::artifact::ArtifactSpec {
        name: "artifact-cleanup".to_string(),
        version: "1.0.0".to_string(),
        description: None,
        runtime_type: RuntimeType::Process,
        runtime_config: StdHashMap::new(),
        location: None,
        checksum_sha256: None,
        environment: StdHashMap::new(),
        resource_limits: Default::default(),
        invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
        max_execution_timeout_ms: 30000,
        labels: StdHashMap::new(),
    };
    let artifact = manager
        .ensure_artifact_with_id("artifact-cleanup".to_string(), spec_local)
        .unwrap();
    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task_spec = TaskSpec {
        name: "task-cleanup".to_string(),
        task_type: TaskType::HttpHandler,
        runtime_type: artifact.spec.runtime_type,
        entry_point: "main".to_string(),
        handler_config: StdHashMap::new(),
        task_config: StdHashMap::new(),
        environment: artifact.spec.environment.clone(),
        invocation_type: artifact.spec.invocation_type.clone(),
        min_instances: 1,
        max_instances: 10,
        target_concurrency: 100,
        scaling_config: ScalingConfig::default(),
        health_check: HealthCheckConfig::default(),
        timeout_config: TimeoutConfig::default(),
    };
    let task = manager
        .ensure_task_with_id("task-cleanup".to_string(), &artifact, task_spec)
        .unwrap();
    let task_id = task.id().to_string();

    let workers = ExecutionWorkers::start(manager.clone()).unwrap();

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    workers.shutdown().await.unwrap();

    assert!(manager.get_task_by_id(&task_id).is_none());
    assert!(artifact.get_task(&task_id).is_none());
}

#[tokio::test]
async fn test_get_or_create_task_uses_desired_task_id() {
    let mut rm = RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);

    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        rm,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let spec_local = crate::spearlet::execution::artifact::ArtifactSpec {
        name: "artifact-fixed".to_string(),
        version: "1.0.0".to_string(),
        description: None,
        runtime_type: RuntimeType::Process,
        runtime_config: StdHashMap::new(),
        location: Some("file:///bin/foo".to_string()),
        checksum_sha256: None,
        environment: StdHashMap::new(),
        resource_limits: Default::default(),
        invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
        max_execution_timeout_ms: 30000,
        labels: StdHashMap::new(),
    };
    let artifact = manager
        .ensure_artifact_with_id("artifact-fixed".to_string(), spec_local)
        .unwrap();
    let desired = "sms-task-123".to_string();
    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task_spec = TaskSpec {
        name: desired.clone(),
        task_type: TaskType::HttpHandler,
        runtime_type: artifact.spec.runtime_type,
        entry_point: "main".to_string(),
        handler_config: StdHashMap::new(),
        task_config: StdHashMap::new(),
        environment: artifact.spec.environment.clone(),
        invocation_type: artifact.spec.invocation_type.clone(),
        min_instances: 1,
        max_instances: 10,
        target_concurrency: 100,
        scaling_config: ScalingConfig::default(),
        health_check: HealthCheckConfig::default(),
        timeout_config: TimeoutConfig::default(),
    };
    let task = manager
        .ensure_task_with_id(desired.clone(), &artifact, task_spec)
        .unwrap();
    assert_eq!(task.id(), desired);
    assert!(manager.get_task_by_id(&desired).is_some());
}

#[tokio::test]
async fn test_health_check_failure_triggers_cascade_removal() {
    use std::sync::atomic::{AtomicBool, Ordering};

    struct FailingRuntime {
        ty: RuntimeType,
        fail: Arc<AtomicBool>,
    }

    #[async_trait]
    impl Runtime for FailingRuntime {
        fn runtime_type(&self) -> RuntimeType {
            self.ty
        }
        async fn create_instance(
            &self,
            config: &instance::InstanceConfig,
        ) -> super::ExecutionResult<Arc<instance::TaskInstance>> {
            Ok(Arc::new(instance::TaskInstance::new(
                config.task_id.clone(),
                config.clone(),
            )))
        }
        async fn start_instance(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        async fn stop_instance(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<()> {
            if self.fail.load(Ordering::SeqCst) {
                return Err(ExecutionError::RuntimeError {
                    message: "runtime not responding".into(),
                });
            }
            Ok(())
        }
        async fn execute(
            &self,
            _instance: &Arc<instance::TaskInstance>,
            _context: runtime::ExecutionContext,
        ) -> super::ExecutionResult<runtime::RuntimeExecutionResponse> {
            Ok(runtime::RuntimeExecutionResponse {
                execution_status: RuntimeExecutionStatus::Running,
                ..Default::default()
            })
        }
        async fn health_check(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<bool> {
            if self.fail.load(Ordering::SeqCst) {
                Err(super::ExecutionError::HealthCheckFailed {
                    message: "fail".to_string(),
                })
            } else {
                Ok(true)
            }
        }
        async fn get_metrics(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<StdHashMap<String, serde_json::Value>> {
            Ok(StdHashMap::new())
        }
        async fn scale_instance(
            &self,
            _instance: &Arc<instance::TaskInstance>,
            _new_limits: &instance::InstanceResourceLimits,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        async fn cleanup_instance(
            &self,
            _instance: &Arc<instance::TaskInstance>,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        fn validate_config(
            &self,
            _config: &instance::InstanceConfig,
        ) -> super::ExecutionResult<()> {
            Ok(())
        }
        fn get_capabilities(&self) -> RuntimeCapabilities {
            RuntimeCapabilities::default()
        }
    }

    let mut rm = RuntimeManager::new();
    let fail_flag = Arc::new(AtomicBool::new(false));
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(FailingRuntime {
            ty: RuntimeType::Process,
            fail: fail_flag.clone(),
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);

    let cfg = TaskExecutionManagerConfig {
        health_check_interval_ms: 60_000,
        ..Default::default()
    };

    let manager = TaskExecutionManager::new(
        cfg,
        rm,
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let spec_local = crate::spearlet::execution::artifact::ArtifactSpec {
        name: "artifact-hc".to_string(),
        version: "1.0.0".to_string(),
        description: None,
        runtime_type: RuntimeType::Process,
        runtime_config: StdHashMap::new(),
        location: None,
        checksum_sha256: None,
        environment: StdHashMap::new(),
        resource_limits: Default::default(),
        invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
        max_execution_timeout_ms: 30000,
        labels: StdHashMap::new(),
    };
    let artifact = manager
        .ensure_artifact_with_id("artifact-hc".to_string(), spec_local)
        .unwrap();
    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task_spec = TaskSpec {
        name: "task-hc".to_string(),
        task_type: TaskType::HttpHandler,
        runtime_type: artifact.spec.runtime_type,
        entry_point: "main".to_string(),
        handler_config: StdHashMap::new(),
        task_config: StdHashMap::new(),
        environment: artifact.spec.environment.clone(),
        invocation_type: artifact.spec.invocation_type.clone(),
        min_instances: 1,
        max_instances: 10,
        target_concurrency: 100,
        scaling_config: ScalingConfig::default(),
        health_check: HealthCheckConfig::default(),
        timeout_config: TimeoutConfig::default(),
    };
    let task = manager
        .ensure_task_with_id("task-hc".to_string(), &artifact, task_spec)
        .unwrap();
    let instance = manager.create_instance_for_task(&task).await.unwrap();

    let permits = manager.execution_semaphore.available_permits();
    let id = "exec-unhealthy-no-callback";
    let workers = ExecutionWorkers::start(manager.clone()).unwrap();
    let ack = manager
        .invocation()
        .submit(InvokeRequest {
            task_id: task.id().into(),
            execution_id: id.into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(ack.status, "running");
    assert_eq!(manager.execution_semaphore.available_permits(), permits - 1);
    // A stale idle scan must not evict an execution whose runtime metrics still say idle.
    // 即使运行时指标仍为空闲，过期的扫描也不得摘除已开始执行的实例。
    manager
        .retire_instance(&instance, StopCause::Idle(Duration::ZERO))
        .await
        .unwrap();
    assert!(manager.get_instance(&instance.id).is_some());
    assert_eq!(manager.get_execution_status(id).unwrap().status, "running");
    fail_flag.store(true, Ordering::SeqCst);
    manager.process_health_checks_once().await;
    manager.process_health_checks_once().await;
    manager.process_health_checks_once().await;

    assert!(manager.get_instance(&instance.id).is_some());
    assert_eq!(manager.execution_semaphore.available_permits(), permits - 1);
    assert_eq!(manager.get_execution_status(id).unwrap().status, "running");
    assert!(matches!(
        manager.bind_running_instance(&instance, "late").await,
        Err(ExecutionError::InstanceDestroyed { .. })
    ));
    // Native health recovered, but the failed stop must still finish with its original cause.
    // 原生健康探测已经恢复，但未完成的停止仍须按最初原因收尾。
    fail_flag.store(false, Ordering::SeqCst);
    manager.process_health_checks_once().await;
    assert!(manager.get_instance(&instance.id().to_string()).is_none());
    assert!(task.get_instance(instance.id()).is_none());
    timeout(Duration::from_secs(3), async {
        while manager.execution_semaphore.available_permits() != permits {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let result = manager.get_execution_status(id).unwrap();
    assert_eq!(result.status, "failed");
    assert_eq!(
        result.error_message.as_deref(),
        Some("instance health check failed")
    );
    manager
        .handle_instance_lifecycle_event(InstanceLifecycleEvent {
            instance: instance.clone(),
            state: InstanceLifecycleState::Ready,
            occurred_at_ms: chrono::Utc::now().timestamp_millis(),
            reason: None,
            phase: None,
            runtime_metadata: Default::default(),
        })
        .await;
    assert_eq!(instance.status(), InstanceStatus::Stopped);
    // Retirement at shutdown must deliver terminal state even without a native callback.
    // 停机摘除实例时，即使原生运行时没有回调，也必须交付终态。
    let replacement = manager.create_instance_for_task(&task).await.unwrap();
    let ack = manager
        .invocation()
        .submit(InvokeRequest {
            execution_id: "shutdown-async".into(),
            task_id: task.id().into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(ack.status, "running");
    workers.shutdown().await.unwrap();
    assert_eq!(
        manager
            .get_execution_status("shutdown-async")
            .unwrap()
            .status,
        "cancelled"
    );
    assert!(manager.get_instance(&replacement.id).is_none());
    assert_eq!(manager.execution_semaphore.available_permits(), permits);
}

struct LifecycleFailRuntime {
    crash: Arc<tokio::sync::Notify>,
    lifecycle_sender:
        Arc<StdMutex<Option<tokio::sync::mpsc::UnboundedSender<runtime::InstanceLifecycleEvent>>>>,
}

#[async_trait]
impl Runtime for LifecycleFailRuntime {
    fn runtime_type(&self) -> RuntimeType {
        RuntimeType::Process
    }

    fn bind_instance_lifecycle_sender(
        &mut self,
        sender: tokio::sync::mpsc::UnboundedSender<runtime::InstanceLifecycleEvent>,
    ) {
        *self.lifecycle_sender.lock().expect("lock lifecycle sender") = Some(sender);
    }

    async fn create_instance(
        &self,
        config: &instance::InstanceConfig,
    ) -> super::ExecutionResult<Arc<instance::TaskInstance>> {
        Ok(Arc::new(instance::TaskInstance::new(
            config.task_id.clone(),
            config.clone(),
        )))
    }

    async fn start_instance(
        &self,
        instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        let sender = self
            .lifecycle_sender
            .lock()
            .expect("lock lifecycle sender")
            .clone()
            .expect("lifecycle sender bound");
        let instance = instance.clone();
        let crash = self.crash.clone();
        tokio::spawn(async move {
            crash.notified().await;
            let _ = sender.send(runtime::InstanceLifecycleEvent {
                instance,
                state: runtime::InstanceLifecycleState::FatalExit,
                occurred_at_ms: chrono::Utc::now().timestamp_millis(),
                reason: Some("simulated runtime crash".to_string()),
                phase: Some("test".to_string()),
                runtime_metadata: StdHashMap::new(),
            });
        });
        Ok(())
    }

    async fn stop_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }

    async fn execute(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _context: runtime::ExecutionContext,
    ) -> super::ExecutionResult<runtime::RuntimeExecutionResponse> {
        Ok(runtime::RuntimeExecutionResponse {
            execution_status: RuntimeExecutionStatus::Running,
            ..Default::default()
        })
    }

    async fn health_check(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<bool> {
        Ok(true)
    }

    async fn get_metrics(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<StdHashMap<String, serde_json::Value>> {
        Ok(StdHashMap::new())
    }

    async fn scale_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _new_limits: &instance::InstanceResourceLimits,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }

    async fn cleanup_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }

    fn validate_config(&self, _config: &instance::InstanceConfig) -> super::ExecutionResult<()> {
        Ok(())
    }

    fn get_capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities::default()
    }
}

struct StartFailureCleanupRuntime {
    wrong_task: Arc<std::sync::atomic::AtomicBool>,
    cleanup_calls: Arc<std::sync::atomic::AtomicUsize>,
    stop_calls: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait]
impl Runtime for StartFailureCleanupRuntime {
    fn runtime_type(&self) -> RuntimeType {
        RuntimeType::Process
    }

    async fn create_instance(
        &self,
        config: &instance::InstanceConfig,
    ) -> super::ExecutionResult<Arc<instance::TaskInstance>> {
        Ok(Arc::new(instance::TaskInstance::new(
            if self.wrong_task.load(Ordering::SeqCst) {
                "wrong-task".into()
            } else {
                config.task_id.clone()
            },
            config.clone(),
        )))
    }

    async fn start_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        if self.wrong_task.load(Ordering::SeqCst) {
            return Ok(());
        }
        Err(ExecutionError::RuntimeError {
            message: "simulated startup failure".to_string(),
        })
    }

    async fn stop_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        self.stop_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    async fn execute(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _context: runtime::ExecutionContext,
    ) -> super::ExecutionResult<runtime::RuntimeExecutionResponse> {
        Ok(runtime::RuntimeExecutionResponse::default())
    }

    async fn health_check(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<bool> {
        Ok(true)
    }

    async fn get_metrics(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<StdHashMap<String, serde_json::Value>> {
        Ok(StdHashMap::new())
    }

    async fn scale_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _new_limits: &instance::InstanceResourceLimits,
    ) -> super::ExecutionResult<()> {
        Ok(())
    }

    async fn cleanup_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> super::ExecutionResult<()> {
        self.cleanup_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn validate_config(&self, _config: &instance::InstanceConfig) -> super::ExecutionResult<()> {
        Ok(())
    }

    fn get_capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities::default()
    }
}

#[tokio::test]
async fn runtime_fatal_exit_event_removes_registered_instance() {
    let mut rm = RuntimeManager::new();
    let crash = Arc::new(tokio::sync::Notify::new());
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(LifecycleFailRuntime {
            crash: crash.clone(),
            lifecycle_sender: Arc::new(StdMutex::new(None)),
        }),
    )
    .unwrap();
    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        Arc::new(rm),
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let spec_local = crate::spearlet::execution::artifact::ArtifactSpec {
        name: "artifact-lifecycle".to_string(),
        version: "1.0.0".to_string(),
        description: None,
        runtime_type: RuntimeType::Process,
        runtime_config: StdHashMap::new(),
        location: None,
        checksum_sha256: None,
        environment: StdHashMap::new(),
        resource_limits: Default::default(),
        invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
        max_execution_timeout_ms: 30000,
        labels: StdHashMap::new(),
    };
    let artifact = manager
        .ensure_artifact_with_id("artifact-lifecycle".to_string(), spec_local)
        .unwrap();
    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task_spec = TaskSpec {
        name: "task-lifecycle".to_string(),
        task_type: TaskType::HttpHandler,
        runtime_type: artifact.spec.runtime_type,
        entry_point: "main".to_string(),
        handler_config: StdHashMap::new(),
        task_config: StdHashMap::new(),
        environment: artifact.spec.environment.clone(),
        invocation_type: artifact.spec.invocation_type.clone(),
        min_instances: 1,
        max_instances: 10,
        target_concurrency: 100,
        scaling_config: ScalingConfig::default(),
        health_check: HealthCheckConfig::default(),
        timeout_config: TimeoutConfig::default(),
    };
    let task = manager
        .ensure_task_with_id("task-lifecycle".to_string(), &artifact, task_spec)
        .unwrap();
    let instance = manager.create_instance_for_task(&task).await.unwrap();

    instance.set_status(InstanceStatus::Running);
    let id = "fatal-inflight";
    let _workers = ExecutionWorkers::start(manager.clone()).unwrap();
    let ack = manager
        .invocation()
        .submit(crate::proto::spearlet::InvokeRequest {
            execution_id: id.into(),
            task_id: task.id().into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(ack.status, "running");
    assert_eq!(manager.get_statistics().completed_executions, 0);
    crash.notify_one();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if manager.get_execution_status(id).unwrap().is_completed()
                && manager.get_instance(&instance.id).is_none()
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let result = manager.get_execution_status(id).unwrap();
    assert_eq!(result.status, "failed");
    assert_eq!(
        result.error_message.as_deref(),
        Some("simulated runtime crash")
    );
    assert_eq!(manager.get_statistics().completed_executions, 1);
    assert_eq!(manager.get_statistics().failed_executions, 1);

    assert!(manager.get_instance(&instance.id().to_string()).is_none());
    assert!(task.get_instance(instance.id()).is_none());
}

#[tokio::test]
async fn start_failure_triggers_runtime_cleanup_before_registration() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let cleanup_calls = Arc::new(AtomicUsize::new(0));
    let stop_calls = Arc::new(AtomicUsize::new(0));
    let wrong_task = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut rm = RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(StartFailureCleanupRuntime {
            wrong_task: wrong_task.clone(),
            cleanup_calls: cleanup_calls.clone(),
            stop_calls: stop_calls.clone(),
        }),
    )
    .unwrap();
    let manager = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        Arc::new(rm),
        Arc::new(crate::spearlet::config::SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let spec_local = crate::spearlet::execution::artifact::ArtifactSpec {
        name: "artifact-start-failure".to_string(),
        version: "1.0.0".to_string(),
        description: None,
        runtime_type: RuntimeType::Process,
        runtime_config: StdHashMap::new(),
        location: None,
        checksum_sha256: None,
        environment: StdHashMap::new(),
        resource_limits: Default::default(),
        invocation_type: crate::spearlet::execution::artifact::InvocationType::ExistingTask,
        max_execution_timeout_ms: 30000,
        labels: StdHashMap::new(),
    };
    let artifact = manager
        .ensure_artifact_with_id("artifact-start-failure".to_string(), spec_local)
        .unwrap();
    use crate::spearlet::execution::task::{
        HealthCheckConfig, ScalingConfig, TaskSpec, TaskType, TimeoutConfig,
    };
    let task_spec = TaskSpec {
        name: "task-start-failure".to_string(),
        task_type: TaskType::HttpHandler,
        runtime_type: artifact.spec.runtime_type,
        entry_point: "main".to_string(),
        handler_config: StdHashMap::new(),
        task_config: StdHashMap::new(),
        environment: artifact.spec.environment.clone(),
        invocation_type: artifact.spec.invocation_type.clone(),
        min_instances: 1,
        max_instances: 10,
        target_concurrency: 100,
        scaling_config: ScalingConfig::default(),
        health_check: HealthCheckConfig::default(),
        timeout_config: TimeoutConfig::default(),
    };
    let task = manager
        .ensure_task_with_id("task-start-failure".to_string(), &artifact, task_spec)
        .unwrap();

    let error = manager.create_instance_for_task(&task).await.unwrap_err();
    match error {
        ExecutionError::RuntimeError { message } => {
            assert!(message.contains("simulated startup failure"));
        }
        other => panic!("expected RuntimeError, got {:?}", other),
    }
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);
    assert_eq!(stop_calls.load(Ordering::SeqCst), 1);
    assert_eq!(task.instance_count(), 0);
    // A started handle rejected by task registration also needs native cleanup.
    // Task 登记拒绝已经启动的句柄时，也必须释放原生资源。
    wrong_task.store(true, Ordering::SeqCst);
    assert!(matches!(
        manager.create_instance_for_task(&task).await,
        Err(ExecutionError::InvalidConfiguration { .. })
    ));
    assert_eq!(stop_calls.load(Ordering::SeqCst), 2);
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(task.instance_count(), 0);
    assert!(manager.list_instances().is_empty());
    assert!(manager.scheduler.list_instances().is_empty());
}
