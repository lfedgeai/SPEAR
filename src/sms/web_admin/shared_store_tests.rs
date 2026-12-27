//! Shared runtime dependency regression tests.
//! 共享运行时依赖回归测试。
use super::*;
use crate::proto::sms::{
    task_executable_reference, ExecutableType, Task, TaskExecutable, TaskExecutableReference,
    TaskObjectReference, TaskSchedulingStrategy, TaskStatus,
};
use crate::sms::session_trigger_store::{
    GatewayTriggerCallKind, SessionTriggerStoreLimits, TriggerSourceKind,
};
use std::sync::Arc;
use tempfile::tempdir;

fn object_task(task_id: &str, object_key: &str) -> Task {
    Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: task_id.to_string(),
        name: "demo-task".to_string(),
        description: "demo".to_string(),
        status: TaskStatus::Registered as i32,
        priority: 0,
        endpoint: "demo-endpoint".to_string(),
        version: "v1".to_string(),
        capabilities: vec!["echo".to_string()],
        registered_at: 1,
        last_heartbeat: 1,
        metadata: Default::default(),
        config: Default::default(),
        executable: Some(TaskExecutable {
            r#type: ExecutableType::Wasm as i32,
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Object(
                    TaskObjectReference {
                        key: object_key.to_string(),
                    },
                )),
            }),
            name: "demo".to_string(),
            checksum_sha256: String::new(),
            args: Vec::new(),
            env: Default::default(),
        }),
        result_uris: Vec::new(),
        last_result_uri: String::new(),
        last_result_status: String::new(),
        last_completed_at: 0,
        last_result_metadata: Default::default(),
        deletion_requested_at: 0,
        deletion_reason: String::new(),
        desired_replicas: 1,
        scheduling_strategy: TaskSchedulingStrategy::Spread as i32,
    }
}

#[tokio::test]
async fn build_gateway_state_reuses_shared_session_trigger_store() {
    let root_dir = tempdir().expect("create temp blob root");
    let blob_store: SharedBlobStore = crate::sms::blob_store::local_fs_blob_store(
        root_dir.path().display().to_string(),
        std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
            std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
        )),
    )
    .await
    .expect("initialize test Objects store");
    let shared_store = SessionTriggerStore::with_limits(SessionTriggerStoreLimits::default());
    let shared_registry = ExecutionStreamRegistry::new();
    let server = WebAdminServer::new(
        "127.0.0.1:50051".parse().expect("parse grpc addr"),
        Arc::new(crate::sms::config::SmsConfig::default()),
        1024,
        blob_store.clone(),
        shared_store.clone(),
        shared_registry.clone(),
        crate::sms::object_consumers::test_object_consumer_repository(),
    );
    let channel = tonic::transport::Channel::from_static("http://127.0.0.1:50051").connect_lazy();
    let state = server
        .build_gateway_state(channel, CancellationToken::new())
        .await;
    // Admin must retain the runtime-owned object store identity.
    // Admin 必须保留运行时对象存储的实例身份。
    assert!(Arc::ptr_eq(&state.blob_store, &blob_store));
    assert!(Arc::ptr_eq(
        &state.object_consumer_repository,
        &server.object_consumer_repository
    ));
    let trigger = state.session_trigger_store.create_trigger(
        Some("session-1"),
        "task-1",
        TriggerSourceKind::System,
        GatewayTriggerCallKind::DefaultEntry,
        "main",
        0,
    );

    assert!(shared_store.get_trigger(&trigger.trigger_id).is_some());
    assert_eq!(
        shared_registry.shared_identity(),
        state.execution_stream_registry.shared_identity()
    );
}

#[tokio::test]
async fn build_gateway_state_reuses_injected_object_consumer_repository() {
    let root_dir = tempdir().expect("create temp blob root");
    let blob_store: SharedBlobStore = crate::sms::blob_store::local_fs_blob_store(
        root_dir.path().display().to_string(),
        std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
            std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
        )),
    )
    .await
    .expect("initialize test Objects store");
    let shared_repo = crate::sms::object_consumers::test_object_consumer_repository();
    let server = WebAdminServer::new(
        "127.0.0.1:50051".parse().expect("parse grpc addr"),
        Arc::new(crate::sms::config::SmsConfig::default()),
        1024,
        blob_store,
        SessionTriggerStore::with_limits(SessionTriggerStoreLimits::default()),
        ExecutionStreamRegistry::new(),
        shared_repo.clone(),
    );
    let channel = tonic::transport::Channel::from_static("http://127.0.0.1:50051").connect_lazy();
    let state = server
        .build_gateway_state(channel, CancellationToken::new())
        .await;
    let object_key = uuid::Uuid::new_v4().to_string();

    shared_repo
        .sync_task_consumers(&object_task("task-1", &object_key))
        .await
        .expect("persist shared task consumer");
    let visible = state
        .object_consumer_repository
        .list_active_consumers(&object_key)
        .await
        .expect("list active consumers");

    assert!(Arc::ptr_eq(&state.object_consumer_repository, &shared_repo));
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].consumer_id, "task-1");
}
