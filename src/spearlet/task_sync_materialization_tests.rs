//! Preserve artifact identity and cleanup assertions after removing event replay.
//! 移除事件回放后保留 artifact 身份与清理断言。
use crate::proto::sms::{
    task_executable_reference, task_service_server::TaskServiceServer, Task, TaskExecutable,
    TaskExecutableReference, TaskPriority, TaskStatus, TaskUriReference,
};
use crate::sms::service::SmsServiceImpl;
use crate::spearlet::execution::instance;
use crate::spearlet::execution::runtime::{Runtime, RuntimeCapabilities, RuntimeType};
use crate::spearlet::execution::TaskExecutionManagerConfig;
use crate::spearlet::{config::SpearletConfig, execution::TaskExecutionManager};
use async_trait::async_trait;
use sha2::Digest;
use std::collections::HashMap as StdHashMap;
use std::sync::Arc;
use tokio::net::TcpListener;
use tonic::transport::{Channel, Server};

pub(crate) struct DummyRuntime {
    pub(crate) ty: RuntimeType,
}

fn uri_task_executable(uri: &str, checksum_sha256: &str) -> TaskExecutable {
    TaskExecutable {
        r#type: 5,
        reference: Some(TaskExecutableReference {
            target: Some(task_executable_reference::Target::Uri(TaskUriReference {
                uri: uri.to_string(),
            })),
        }),
        name: String::new(),
        checksum_sha256: checksum_sha256.to_string(),
        args: vec![],
        env: std::collections::HashMap::new(),
    }
}

async fn start_task_sms_grpc() -> (tokio::task::JoinHandle<()>, String, Channel) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let sms_service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".to_string(),
        ..Default::default()
    })
    .await
    .unwrap();

    let handle = tokio::spawn(async move {
        Server::builder()
            .add_service(TaskServiceServer::new(sms_service))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });

    let sms_addr = format!("127.0.0.1:{}", addr.port());
    let channel = Channel::from_shared(format!("http://{}", sms_addr))
        .unwrap()
        .connect()
        .await
        .unwrap();
    (handle, sms_addr, channel)
}

#[async_trait]
impl Runtime for DummyRuntime {
    fn runtime_type(&self) -> RuntimeType {
        self.ty
    }
    async fn create_instance(
        &self,
        config: &instance::InstanceConfig,
    ) -> crate::spearlet::execution::ExecutionResult<Arc<instance::TaskInstance>> {
        Ok(Arc::new(instance::TaskInstance::new(
            config.task_id.clone(),
            config.clone(),
        )))
    }
    async fn start_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> crate::spearlet::execution::ExecutionResult<()> {
        Ok(())
    }
    async fn stop_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> crate::spearlet::execution::ExecutionResult<()> {
        Ok(())
    }
    async fn execute(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _context: crate::spearlet::execution::runtime::ExecutionContext,
    ) -> crate::spearlet::execution::ExecutionResult<
        crate::spearlet::execution::runtime::RuntimeExecutionResponse,
    > {
        Ok(crate::spearlet::execution::runtime::RuntimeExecutionResponse::default())
    }
    async fn health_check(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> crate::spearlet::execution::ExecutionResult<bool> {
        Ok(true)
    }
    async fn get_metrics(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> crate::spearlet::execution::ExecutionResult<StdHashMap<String, serde_json::Value>> {
        Ok(StdHashMap::new())
    }
    async fn scale_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
        _new_limits: &instance::InstanceResourceLimits,
    ) -> crate::spearlet::execution::ExecutionResult<()> {
        Ok(())
    }
    async fn cleanup_instance(
        &self,
        _instance: &Arc<instance::TaskInstance>,
    ) -> crate::spearlet::execution::ExecutionResult<()> {
        Ok(())
    }
    fn validate_config(
        &self,
        _config: &instance::InstanceConfig,
    ) -> crate::spearlet::execution::ExecutionResult<()> {
        Ok(())
    }
    fn get_capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities::default()
    }
}

#[tokio::test]
async fn test_snapshot_existing_task_uses_task_id_and_checksum_artifact_id() {
    let mut rm = crate::spearlet::execution::runtime::RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);
    let mgr = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        rm,
        Arc::new(SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let mut meta = std::collections::HashMap::new();
    meta.insert("version".to_string(), "v1".to_string());
    let sms_task = Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: "task-x".to_string(),
        name: "t".to_string(),
        description: String::new(),
        status: TaskStatus::Registered as i32,
        priority: TaskPriority::Normal as i32,
        endpoint: String::new(),
        version: "v1".to_string(),
        capabilities: vec![],
        registered_at: chrono::Utc::now().timestamp(),
        last_heartbeat: chrono::Utc::now().timestamp(),
        metadata: meta,
        config: std::collections::HashMap::new(),
        executable: Some(uri_task_executable("http://example/bin", "deadbeef")),
        result_uris: Vec::new(),
        last_result_uri: String::new(),
        last_result_status: String::new(),
        last_completed_at: 0,
        last_result_metadata: std::collections::HashMap::new(),
        deletion_requested_at: 0,
        deletion_reason: String::new(),
        desired_replicas: 1,
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
    };
    let task = mgr
        .materialize_local_task_from_sms_snapshot(&sms_task)
        .await
        .unwrap();
    task.set_status(crate::spearlet::execution::task::TaskStatus::Ready);

    let local_task = mgr.get_task_by_id("task-x").expect("task should exist");
    assert_eq!(
        local_task.status(),
        crate::spearlet::execution::task::TaskStatus::Ready
    );
    assert!(mgr.get_artifact_by_id("deadbeef").is_some());
}

#[tokio::test]
async fn test_snapshot_artifact_id_hashes_uri_when_no_checksum() {
    let mut rm = crate::spearlet::execution::runtime::RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);
    let mgr = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        rm,
        Arc::new(SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let uri = "http://example/abc";
    let sms_task = Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: "task-y".to_string(),
        name: "t".to_string(),
        description: String::new(),
        status: TaskStatus::Registered as i32,
        priority: TaskPriority::Normal as i32,
        endpoint: String::new(),
        version: "v1".to_string(),
        capabilities: vec![],
        registered_at: chrono::Utc::now().timestamp(),
        last_heartbeat: chrono::Utc::now().timestamp(),
        metadata: std::collections::HashMap::new(),
        config: std::collections::HashMap::new(),
        executable: Some(uri_task_executable(uri, "")),
        result_uris: Vec::new(),
        last_result_uri: String::new(),
        last_result_status: String::new(),
        last_completed_at: 0,
        last_result_metadata: std::collections::HashMap::new(),
        deletion_requested_at: 0,
        deletion_reason: String::new(),
        desired_replicas: 1,
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
    };
    let task = mgr
        .materialize_local_task_from_sms_snapshot(&sms_task)
        .await
        .unwrap();
    task.set_status(crate::spearlet::execution::task::TaskStatus::Ready);

    let d = sha2::Sha256::digest(uri.as_bytes());
    let expected: String = d.iter().map(|b| format!("{:02x}", b)).collect();
    assert!(mgr.get_task_by_id("task-y").is_some());
    assert!(mgr.get_artifact_by_id(&expected).is_some());
}

#[tokio::test]
async fn test_cleanup_removes_local_task_runtime() {
    let mut rm = crate::spearlet::execution::runtime::RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let rm = Arc::new(rm);
    let mgr = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        rm,
        Arc::new(SpearletConfig::default()),
        None,
    )
    .await
    .unwrap();

    let sms_task = Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: "task-z".to_string(),
        name: "t".to_string(),
        description: String::new(),
        status: TaskStatus::Registered as i32,
        priority: TaskPriority::Normal as i32,
        endpoint: String::new(),
        version: "v1".to_string(),
        capabilities: vec![],
        registered_at: chrono::Utc::now().timestamp(),
        last_heartbeat: chrono::Utc::now().timestamp(),
        metadata: std::collections::HashMap::new(),
        config: std::collections::HashMap::new(),
        executable: Some(uri_task_executable("http://example/delete", "deadbeef2")),
        result_uris: Vec::new(),
        last_result_uri: String::new(),
        last_result_status: String::new(),
        last_completed_at: 0,
        last_result_metadata: std::collections::HashMap::new(),
        deletion_requested_at: 0,
        deletion_reason: String::new(),
        desired_replicas: 1,
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
    };
    mgr.materialize_local_task_from_sms_snapshot(&sms_task)
        .await
        .unwrap();
    assert!(mgr.get_task_by_id("task-z").is_some());

    mgr.delete_task_runtime("task-z", Some("authoritative deletion".into()))
        .await
        .unwrap();
    assert!(mgr.get_task_by_id("task-z").is_none());
}

#[tokio::test]
async fn test_missing_local_task_is_not_recreated() {
    let (sms_handle, sms_addr, sms_channel) = start_task_sms_grpc().await;
    let mut rm = crate::spearlet::execution::runtime::RuntimeManager::new();
    rm.register_runtime(
        RuntimeType::Process,
        Box::new(DummyRuntime {
            ty: RuntimeType::Process,
        }),
    )
    .unwrap();
    let cfg = SpearletConfig {
        sms_grpc_addr: sms_addr,
        ..Default::default()
    };
    let mgr = TaskExecutionManager::new(
        TaskExecutionManagerConfig::default(),
        Arc::new(rm),
        Arc::new(cfg.clone()),
        Some(sms_channel),
    )
    .await
    .unwrap();

    let result = mgr.reconcile_local_task_state("missing-task").await;

    assert!(result.is_ok());
    assert!(mgr.get_task_by_id("missing-task").is_none());
    sms_handle.abort();
}
