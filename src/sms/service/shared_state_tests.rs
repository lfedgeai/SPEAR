//! Shared runtime dependency regression tests.
//! 共享运行时依赖回归测试。
use super::{SmsProcessSharedState, SmsServiceImpl};
use crate::proto::sms::NodeBackendSnapshot;
use crate::sms::config::SmsConfig;
use crate::sms::services::{NodeService, ResourceService};
use std::collections::HashMap;
use std::sync::Arc;
use tempfile::tempdir;
use tokio::sync::RwLock;

/// Build an isolated in-memory SMS config for constructor tests /
/// 为构造器测试构建隔离的内存 SMS 配置
fn test_memory_config(data_dir: &str) -> Arc<SmsConfig> {
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".to_string();
    config.database.path = data_dir.to_string();
    Arc::new(config)
}

#[tokio::test]
async fn maintenance_shutdown_waits_for_active_cleanup() {
    let data_dir = tempdir().unwrap();
    let nodes = Arc::new(RwLock::new(NodeService::new()));
    let service = SmsServiceImpl::new(
        nodes.clone(),
        Arc::new(ResourceService::new()),
        test_memory_config(data_dir.path().to_str().unwrap()),
    )
    .await
    .unwrap();
    let node = crate::proto::sms::Node {
        uuid: "stale".into(),
        status: "online".into(),
        ..Default::default()
    };
    nodes.write().await.register_node(node).await.unwrap();
    // A queued writer bars subsequent readers on Tokio's fair RwLock.
    // Tokio 公平读写锁上的写等待者会阻止后续读取，由此确定清理已开始。
    let held = nodes.read().await;
    let owner = crate::sms::maintenance::SmsMaintenance::start(&service);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while nodes.try_read().is_ok() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let mut shutdown = Box::pin(owner.shutdown());
    assert!(futures::poll!(&mut shutdown).is_pending());
    drop(held);
    tokio::time::timeout(std::time::Duration::from_secs(5), shutdown)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        nodes
            .read()
            .await
            .get_node("stale")
            .await
            .unwrap()
            .unwrap()
            .status,
        "offline"
    );
}

#[tokio::test]
async fn blob_store_accessor_reuses_runtime_instance() {
    let disk = tempdir().unwrap();
    let mut config = SmsConfig::default();
    // Keep both content namespaces inside this fixture.
    // 两个内容命名空间均限制在本测试目录内。
    config.database.db_type = "memory".into();
    config.database.path = disk.path().join("metadata").display().to_string();
    config.object_storage.local_fs.root_dir = disk.path().join("objects").display().to_string();
    config.project_fs.storage = crate::sms::project_fs::config::ContentStorage::Local {
        root: disk.path().join("project-fs").display().to_string(),
    };
    let service = SmsServiceImpl::new(
        Arc::new(RwLock::new(NodeService::new())),
        Arc::new(ResourceService::new()),
        Arc::new(config),
    )
    .await
    .unwrap();
    let store = service.blob_store();
    assert!(Arc::ptr_eq(&store, &service.blob_store));
    assert!(Arc::ptr_eq(&store, &service.clone().blob_store()));
    drop(service);
    // Listener ownership keeps the store usable after the service handle is dropped.
    // 服务句柄释放后，listener 持有的对象存储仍可使用。
    assert!(store.status().await.unwrap().healthy);
}

#[tokio::test]
async fn new_with_process_shared_state_reuses_injected_control_plane_state() {
    let data_dir = tempdir().expect("create sms shared-state temp dir");
    let config = test_memory_config(&data_dir.path().display().to_string());
    let shared_state = SmsProcessSharedState::new();

    let service_a = SmsServiceImpl::new_with_process_shared_state(
        Arc::new(RwLock::new(NodeService::new())),
        Arc::new(ResourceService::new()),
        config.clone(),
        shared_state.clone(),
    )
    .await
    .unwrap();
    let service_b = SmsServiceImpl::new_with_process_shared_state(
        Arc::new(RwLock::new(NodeService::new())),
        Arc::new(ResourceService::new()),
        config,
        shared_state,
    )
    .await
    .unwrap();

    service_a
        .task_assignment_service
        .replace_task_assignments(
            "task-1",
            HashMap::from([(String::from("node-1"), 2u32)]),
            42,
        )
        .await;

    let assignments = service_b
        .task_assignment_service
        .list_task_assignments("task-1")
        .await;
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].node_uuid, "node-1");
    assert_eq!(assignments[0].desired_instances, 2);

    {
        let mut snapshots = service_a.backend_registry.snapshots.write().await;
        snapshots.insert(
            "node-1".to_string(),
            NodeBackendSnapshot {
                node_uuid: "node-1".to_string(),
                revision: 7,
                reported_at_ms: 99,
                backends: Vec::new(),
            },
        );
    }

    let snapshots = service_b.backend_registry.snapshots.read().await;
    assert_eq!(snapshots.get("node-1").map(|item| item.revision), Some(7));
    assert_eq!(
        Arc::as_ptr(&service_a.task_assignment_service),
        Arc::as_ptr(&service_b.task_assignment_service)
    );
    assert_eq!(
        Arc::as_ptr(&service_a.backend_registry),
        Arc::as_ptr(&service_b.backend_registry)
    );
    assert_eq!(
        Arc::as_ptr(&service_a.placement_state),
        Arc::as_ptr(&service_b.placement_state)
    );
}

/// Constructor preserves the injected map instead of rebuilding or reserving it.
/// 构造器保留注入的 map，不重建或重新预留容量。
#[tokio::test]
async fn constructor_preserves_shared_registry_capacity() {
    for (variant, capacity) in [("control", 1), ("stress", 128)] {
        let disk = tempdir().unwrap();
        let mut config = SmsConfig::default();
        config.database.db_type = "memory".into();
        config.database.path = disk.path().join("metadata").display().to_string();
        config.object_storage.local_fs.root_dir = disk.path().join("objects").display().to_string();
        config.project_fs.storage = crate::sms::project_fs::config::ContentStorage::Local {
            root: disk.path().join("project-fs").display().to_string(),
        };
        let shared = SmsProcessSharedState::new();
        let mut snapshots = HashMap::with_capacity(capacity);
        snapshots.insert(
            "node".into(),
            NodeBackendSnapshot {
                node_uuid: "node".into(),
                revision: 7,
                ..Default::default()
            },
        );
        let demand = snapshots.len();
        let sizing = snapshots.capacity();
        *shared.backend_registry.snapshots.write().await = snapshots;
        let service = SmsServiceImpl::new_with_process_shared_state(
            Arc::new(RwLock::new(NodeService::new())),
            Arc::new(ResourceService::new()),
            Arc::new(config),
            shared.clone(),
        )
        .await
        .unwrap();
        let actual = service.backend_registry.snapshots.read().await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-683", "variant":variant,
                "test":"constructor_preserves_shared_registry_capacity",
                "demand":demand, "sizing":sizing, "metric":"capacity",
                "observed":actual.capacity(), "status":"completed"
            })
        );
        assert!(Arc::ptr_eq(
            &shared.backend_registry,
            &service.backend_registry
        ));
        assert_eq!(actual.capacity(), sizing);
        assert_eq!(actual.len(), demand);
        assert_eq!(actual["node"].revision, 7);
    }
}
