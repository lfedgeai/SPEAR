//! Standalone registration contracts without SMS servers or background loops.
//! 不启动 SMS 服务器或后台循环的独立注册契约测试。
use super::*;
use crate::proto::sms::{
    task_executable_reference::Target, RegisterTaskRequest, TaskExecutable,
    TaskExecutableReference, TaskObjectReference, TaskSchedulingStrategy, TaskStatus,
};
use crate::storage::kv::{KvStore, MemoryKvStore};

mod application;
mod fault_kv;
mod persistence;
#[cfg(feature = "rocksdb")]
mod rpc_resources;
use fault_kv::FaultKv;

fn fixture(kv: Arc<dyn KvStore>) -> RegistrationWrites {
    RegistrationWrites::new(
        Arc::new(ProjectRepository::new(kv.clone())),
        Arc::new(RwLock::new(TaskRegistry::new())),
        Arc::new(TaskRepository::new(kv.clone())),
        Arc::new(ObjectConsumerRepository::new(kv)),
        Default::default(),
    )
}

async fn input(registration: &RegistrationWrites) -> NewTask {
    NewTask {
        project_id: registration
            .projects
            .create("Project", "", "")
            .await
            .unwrap()
            .project_id,
        endpoint: "  DEMO-Api  ".into(),
        executable: Some(TaskExecutable {
            reference: Some(TaskExecutableReference {
                target: Some(Target::Object(TaskObjectReference {
                    key: "object-a".into(),
                })),
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn request_mapping_moves_collections_without_capacity_sized_allocation() {
    use crate::storage::kv::allocation_tests::measure;
    // Module declarations and re-exports have no runtime allocation operation.
    // 模块声明及重新导出不包含运行时分配操作。
    println!(
        "\nUT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-635", "status":"not_applicable",
            "source":"src/sms/mod.rs:51",
            "reason":"Rust mod/use declarations only; no expression, initializer or function invocation. Runtime implementations are tested separately."
        })
    );
    for (variant, capacity) in [("control", 2), ("stress", 128)] {
        let mut capabilities = Vec::with_capacity(capacity);
        capabilities.extend(["echo".to_string(), "files".to_string()]);
        let request = RegisterTaskRequest {
            capabilities,
            ..Default::default()
        };
        let demand = request.capabilities.len();
        let sizing = request.capabilities.capacity();
        let pointer = request.capabilities.as_ptr();
        assert_eq!(request.capabilities, ["echo", "files"]);
        let (mapped, observed) = measure(async { NewTask::from(request) }).await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-726", "variant":variant,
                "test":"request_mapping_moves_collections_without_capacity_sized_allocation",
                "demand":demand, "sizing":sizing, "metric":"bytes",
                "observed":observed, "status":"completed"
            })
        );
        // Owned Rust field moves preserve buffers regardless of spare capacity.
        // Rust 所有权字段移动保留缓冲区，与剩余容量无关。
        assert_eq!(observed, 0);
        assert_eq!(mapped.capabilities.as_ptr(), pointer);
        assert_eq!(mapped.capabilities.capacity(), sizing);
        assert_eq!(mapped.capabilities, ["echo", "files"]);
    }
}

#[tokio::test]
async fn registration_preserves_fields_and_persists_canonical_defaults() {
    let registration = fixture(Arc::new(MemoryKvStore::new()));
    let mut request = RegisterTaskRequest {
        project_id: input(&registration).await.project_id,
        name: "name".into(),
        description: "first\nsecond\n".into(),
        priority: 7,
        endpoint: " DEMO-Api ".into(),
        version: "v2".into(),
        capabilities: vec!["files".into(), "echo".into()],
        metadata: [("owner".into(), "team".into())].into(),
        config: [("custom".into(), "value\n".into())].into(),
        executable: Some(TaskExecutable {
            args: vec!["--a".into(), "--b".into()],
            ..Default::default()
        }),
        ..Default::default()
    };
    let expected = request.clone();
    let task = registration
        .execute(std::mem::take(&mut request).into())
        .await
        .unwrap();
    assert_eq!(task.name, expected.name);
    assert_eq!(task.description, expected.description);
    assert_eq!(task.priority, expected.priority);
    assert_eq!(task.version, expected.version);
    assert_eq!(task.capabilities, expected.capabilities);
    assert_eq!(task.metadata, expected.metadata);
    assert_eq!(task.executable, expected.executable);
    assert_eq!(task.project_id, expected.project_id);
    assert_eq!(task.endpoint, "demo-api");
    assert_eq!(
        task.config,
        [
            ("custom".into(), "value\n".into()),
            ("mcp.enabled".into(), "true".into()),
            ("mcp.default_enabled_server_ids".into(), "[\"core\"]".into()),
            ("mcp.allowed_server_ids".into(), "[\"core\"]".into()),
        ]
        .into()
    );
    assert_eq!(task.desired_replicas, 1);
    assert_eq!(
        task.scheduling_strategy,
        TaskSchedulingStrategy::Spread as i32
    );
    assert_eq!(task.status, TaskStatus::Registered as i32);
    assert!(uuid::Uuid::parse_str(&task.task_id).is_ok());
    assert!(task.registered_at > 0);
    assert_eq!(task.last_heartbeat, task.registered_at);
    assert_eq!(
        registration
            .registry
            .read()
            .await
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert_eq!(
        registration
            .task_repository
            .get_task(&task.task_id)
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert_eq!(
        registration
            .task_repository
            .resolve_task_by_endpoint("demo-api")
            .await
            .unwrap(),
        Some(task)
    );
}

#[tokio::test]
async fn explicit_policy_and_scheduling_survive_creation() {
    for selected in ["[]", "[\"external\",\"core\"]"] {
        let registration = fixture(Arc::new(MemoryKvStore::new()));
        let mut input = input(&registration).await;
        input.config = [
            ("mcp.enabled".into(), "false".into()),
            ("mcp.default_enabled_server_ids".into(), selected.into()),
            ("mcp.allowed_server_ids".into(), selected.into()),
        ]
        .into();
        let config = input.config.clone();
        input.desired_replicas = 3;
        input.scheduling_strategy = TaskSchedulingStrategy::Spread as i32;
        let task = registration.execute(input).await.unwrap();
        assert_eq!(task.config, config);
        assert_eq!(task.desired_replicas, 3);
        assert_eq!(
            task.scheduling_strategy,
            TaskSchedulingStrategy::Spread as i32
        );
    }
}

#[tokio::test]
async fn invalid_project_or_endpoint_never_writes_task_state() {
    let registration = fixture(Arc::new(MemoryKvStore::new()));
    for id in ["".into(), uuid::Uuid::new_v4().to_string()] {
        assert!(matches!(
            registration
                .execute(NewTask {
                    project_id: id,
                    ..Default::default()
                })
                .await,
            Err(RegistrationError::Project(_))
        ));
    }
    let mut invalid = input(&registration).await;
    invalid.endpoint = "bad/endpoint".into();
    assert!(matches!(
        registration.execute(invalid).await,
        Err(RegistrationError::Rejected(_))
    ));
    assert!(registration
        .task_repository
        .list_tasks()
        .await
        .unwrap()
        .is_empty());
    assert!(registration
        .registry
        .read()
        .await
        .list_tasks()
        .await
        .unwrap()
        .is_empty());
    assert!(registration
        .consumers
        .list_active_consumers("object-a")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn duplicate_endpoint_preserves_original_owner_and_protection() {
    let registration = fixture(Arc::new(MemoryKvStore::new()));
    let first = registration
        .execute(input(&registration).await)
        .await
        .unwrap();
    let second = input(&registration).await;
    assert!(matches!(
        registration.execute(second).await,
        Err(RegistrationError::Rejected(_))
    ));
    assert_eq!(
        registration.task_repository.list_tasks().await.unwrap(),
        vec![first.clone()]
    );
    assert_eq!(
        registration
            .registry
            .read()
            .await
            .list_tasks()
            .await
            .unwrap(),
        vec![first.clone()]
    );
    let consumers = registration
        .consumers
        .list_active_consumers("object-a")
        .await
        .unwrap();
    assert_eq!(consumers.len(), 1);
    assert_eq!(consumers[0].consumer_id, first.task_id);
}
