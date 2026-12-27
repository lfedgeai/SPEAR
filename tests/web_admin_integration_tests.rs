use axum_test::TestServer;
use spear_next::proto::sms::{
    admin_credential_service_server::AdminCredentialServiceServer,
    ai_backend_control_plane_service_server::AiBackendControlPlaneServiceServer,
    mcp_registry_service_server::McpRegistryServiceServer, node_service_server::NodeServiceServer,
    placement_service_server::PlacementServiceServer, task_service_server::TaskServiceServer, Node,
    NodeResource, RegisterNodeRequest, UpdateNodeResourceRequest,
};
use spear_next::sms::config::SmsConfig;
use spear_next::sms::gateway::GatewayState;
use spear_next::sms::service::SmsServiceImpl;
use spear_next::sms::web_admin::create_admin_router;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tonic::transport::Server;
use uuid::Uuid;

async fn start_test_grpc() -> (
    tokio::task::JoinHandle<()>,
    String,
    Arc<spear_next::sms::object_consumers::ObjectConsumerRepository>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut config = spear_next::sms::config::SmsConfig::default();
    // Web admin integration tests run with the in-process memory KV backend only, so they must
    // override the production default persistent backend explicitly.
    // Web Admin 集成测试只在进程内 memory KV backend 上运行，因此这里必须显式覆盖生产默认的
    // 持久化 backend。
    config.database.db_type = "memory".to_string();
    let service = SmsServiceImpl::new(
        std::sync::Arc::new(tokio::sync::RwLock::new(
            spear_next::sms::services::NodeService::new(),
        )),
        std::sync::Arc::new(spear_next::sms::services::ResourceService::new()),
        std::sync::Arc::new(config),
    )
    .await
    .unwrap();
    // Gateways share the service's authoritative consumer repository.
    // 网关共享服务的权威消费者仓储。
    let consumers = service.object_consumer_repository();
    let handle = tokio::spawn(async move {
        Server::builder()
            .add_service(NodeServiceServer::new(service.clone()))
            .add_service(TaskServiceServer::new(service.clone()))
            .add_service(McpRegistryServiceServer::new(service.clone()))
            .add_service(AiBackendControlPlaneServiceServer::new(service.clone()))
            .add_service(AdminCredentialServiceServer::new(service.clone()))
            .add_service(PlacementServiceServer::new(service))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    (handle, format!("http://{}", addr), consumers)
}

#[tokio::test]
async fn test_admin_list_nodes_empty() {
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();

    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let resp = server.get("/admin/api/nodes").await;
    resp.assert_status_ok();
    let body: serde_json::Value = resp.json();
    assert_eq!(body["total_count"].as_i64().unwrap(), 0);
}

#[tokio::test]
async fn test_admin_list_nodes_filter_and_sort() {
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let mut node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    // Register two nodes with different heartbeats
    let now = chrono::Utc::now().timestamp();
    let n1 = Node {
        uuid: "n1".into(),
        ip_address: "10.0.0.1".into(),
        port: 8001,
        http_port: 0,
        status: "online".into(),
        last_heartbeat: now - 10,
        registered_at: now - 100,
        metadata: Default::default(),
    };
    let n2 = Node {
        uuid: "n2".into(),
        ip_address: "10.0.0.2".into(),
        port: 8002,
        http_port: 0,
        status: "online".into(),
        last_heartbeat: now - 1,
        registered_at: now - 90,
        metadata: Default::default(),
    };
    node_client
        .register_node(RegisterNodeRequest { node: Some(n1) })
        .await
        .unwrap();
    node_client
        .register_node(RegisterNodeRequest { node: Some(n2) })
        .await
        .unwrap();

    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    // Sort by last_heartbeat desc (use sort_by & order to avoid colon issues)
    let resp = server
        .get("/admin/api/nodes")
        .add_query_params(serde_json::json!({"sort_by":"last_heartbeat","order":"desc"}))
        .await;
    resp.assert_status_ok();
    let list: serde_json::Value = resp.json();
    assert_eq!(list["nodes"][0]["uuid"], "n2");

    // Filter by q
    let resp2 = server
        .get("/admin/api/nodes")
        .add_query_params(serde_json::json!({"q":"10.0.0.1"}))
        .await;
    resp2.assert_status_ok();
    let list2: serde_json::Value = resp2.json();
    assert_eq!(list2["total_count"].as_u64().unwrap(), 1);
    assert_eq!(list2["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(list2["nodes"][0]["uuid"], "n1");

    // Filtered pagination should keep the filtered total_count while slicing the page.
    // 过滤后的分页需要保留过滤后的 total_count，同时只返回当前页数据。
    let resp3 = server
        .get("/admin/api/nodes")
        .add_query_params(serde_json::json!({
            "q":"10.0.0.",
            "sort_by":"registered_at",
            "order":"desc",
            "limit":1,
            "offset":1
        }))
        .await;
    resp3.assert_status_ok();
    let list3: serde_json::Value = resp3.json();
    assert_eq!(list3["total_count"].as_u64().unwrap(), 2);
    assert_eq!(list3["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(list3["nodes"][0]["uuid"], "n1");
}

#[tokio::test]
async fn test_admin_stats() {
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let mut node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let now = chrono::Utc::now().timestamp();
    let n1 = Node {
        uuid: "s1".into(),
        ip_address: "10.0.0.1".into(),
        port: 8001,
        http_port: 0,
        status: "online".into(),
        last_heartbeat: now,
        registered_at: now - 100,
        metadata: Default::default(),
    };
    let n2 = Node {
        uuid: "s2".into(),
        ip_address: "10.0.0.2".into(),
        port: 8002,
        http_port: 0,
        status: "offline".into(),
        last_heartbeat: now - 600,
        registered_at: now - 1000,
        metadata: Default::default(),
    };
    node_client
        .register_node(RegisterNodeRequest { node: Some(n1) })
        .await
        .unwrap();
    node_client
        .register_node(RegisterNodeRequest { node: Some(n2) })
        .await
        .unwrap();

    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let resp = server.get("/admin/api/stats").await;
    resp.assert_status_ok();
    let stats: serde_json::Value = resp.json();
    assert_eq!(stats["total_count"].as_i64().unwrap(), 2);
    assert_eq!(stats["online_count"].as_i64().unwrap(), 1);
    assert_eq!(stats["offline_count"].as_i64().unwrap(), 1);
    assert!(stats["recent_60s_count"].as_i64().unwrap() >= 1);
}

#[tokio::test]
async fn test_admin_nodes_stream() {
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let resp = server.get("/admin/api/nodes/stream?once=true").await;
    resp.assert_status_ok();
}

#[tokio::test]
async fn test_admin_node_detail_includes_resource() {
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let mut node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let uuid = uuid::Uuid::new_v4().to_string();
    let now = chrono::Utc::now().timestamp();
    let n = Node {
        uuid: uuid.clone(),
        ip_address: "10.0.0.9".into(),
        port: 8009,
        http_port: 0,
        status: "online".into(),
        last_heartbeat: now,
        registered_at: now - 10,
        metadata: Default::default(),
    };
    node_client
        .register_node(RegisterNodeRequest { node: Some(n) })
        .await
        .unwrap();

    node_client
        .update_node_resource(UpdateNodeResourceRequest {
            resource: Some(NodeResource {
                node_uuid: uuid.clone(),
                cpu_usage_percent: 12.0,
                memory_usage_percent: 34.0,
                total_memory_bytes: 100,
                used_memory_bytes: 50,
                available_memory_bytes: 50,
                disk_usage_percent: 56.0,
                total_disk_bytes: 1000,
                used_disk_bytes: 123,
                network_rx_bytes_per_sec: 0,
                network_tx_bytes_per_sec: 0,
                load_average_1m: 1.0,
                load_average_5m: 2.0,
                load_average_15m: 3.0,
                updated_at: now,
                resource_metadata: Default::default(),
            }),
        })
        .await
        .unwrap();

    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let resp = server.get(&format!("/admin/api/nodes/{}", uuid)).await;
    resp.assert_status_ok();
    let body: serde_json::Value = resp.json();
    assert!(body["found"].as_bool().unwrap_or(false));
    assert_eq!(body["node"]["uuid"], uuid);
    assert_eq!(body["resource"]["cpu_usage_percent"], 12.0);
    assert_eq!(body["resource"]["memory_usage_percent"], 34.0);
    assert_eq!(body["resource"]["disk_usage_percent"], 56.0);
}

#[tokio::test]
async fn test_admin_node_credential_sync_proxy() {
    let monitoring_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let monitoring_addr = monitoring_listener.local_addr().unwrap();
    let monitoring_handle = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/monitoring/ai/credentials",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({
                    "credential_sync": {
                        "status": "ready",
                        "started": true,
                        "watch_connected": true,
                        "applied_revision": 7,
                        "local_store_epoch": 3,
                        "credential_count": 2,
                        "last_success_at_ms": 123456789,
                        "last_error": null
                    }
                }))
            }),
        );
        axum::serve(monitoring_listener, app).await.unwrap();
    });

    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let mut node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let now = chrono::Utc::now().timestamp();
    node_client
        .register_node(RegisterNodeRequest {
            node: Some(Node {
                uuid: "node-cred-sync".into(),
                ip_address: "127.0.0.1".into(),
                port: 5001,
                http_port: monitoring_addr.port() as i32,
                status: "online".into(),
                last_heartbeat: now,
                registered_at: now,
                metadata: Default::default(),
            }),
        })
        .await
        .unwrap();

    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let resp = server
        .get("/admin/api/nodes/node-cred-sync/ai/credentials")
        .await;
    resp.assert_status_ok();
    let body: serde_json::Value = resp.json();
    assert_eq!(body["success"], true);
    assert_eq!(body["node_uuid"], "node-cred-sync");
    assert_eq!(body["monitoring"]["credential_sync"]["status"], "ready");
    assert_eq!(body["monitoring"]["credential_sync"]["credential_count"], 2);

    monitoring_handle.abort();
}

#[tokio::test]
async fn test_admin_credentials_shared_routes() {
    std::env::set_var("SMS_CREDENTIAL_MASTER_KEY", "test-master-key");
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();

    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let list0: serde_json::Value = server.get("/admin/api/credentials").await.json();
    assert!(list0["success"].as_bool().unwrap());
    assert_eq!(list0["credentials"].as_array().unwrap().len(), 0);

    let create_body = serde_json::json!({
        "name": "shared-mcp-auth",
        "secret": "secret-token",
        "description": "Shared credential for MCP and AI backends",
        "disabled": false
    });
    let upsert: serde_json::Value = server
        .post("/admin/api/credentials")
        .json(&create_body)
        .await
        .json();
    assert!(upsert["success"].as_bool().unwrap());

    let list1: serde_json::Value = server.get("/admin/api/credentials").await.json();
    assert!(list1["success"].as_bool().unwrap());
    let credentials = list1["credentials"].as_array().unwrap();
    assert!(credentials
        .iter()
        .any(|item| item["name"] == "shared-mcp-auth"));

    let legacy_list: serde_json::Value = server.get("/admin/api/ai/credentials").await.json();
    assert!(legacy_list["success"].as_bool().unwrap());
    let legacy_credentials = legacy_list["credentials"].as_array().unwrap();
    assert!(legacy_credentials
        .iter()
        .any(|item| item["name"] == "shared-mcp-auth"));

    let delete: serde_json::Value = server
        .delete("/admin/api/credentials/shared-mcp-auth")
        .await
        .json();
    assert!(delete["success"].as_bool().unwrap());

    let list2: serde_json::Value = server.get("/admin/api/credentials").await.json();
    assert!(list2["success"].as_bool().unwrap());
    assert!(!list2["credentials"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["name"] == "shared-mcp-auth"));
    std::env::remove_var("SMS_CREDENTIAL_MASTER_KEY");
}

#[tokio::test]
async fn test_admin_mcp_servers_crud() {
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();

    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();

    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let list0: serde_json::Value = server.get("/admin/api/mcp/servers").await.json();
    assert!(list0["success"].as_bool().unwrap());
    // Builtins are read-only catalog entries, not persisted transport records.
    // 内建能力是只读目录项，不是持久化传输记录。
    assert_eq!(
        list0["servers"],
        serde_json::json!([{
            "server_id":"core", "display_name":"Core Builtin", "kind":"builtin",
            "is_enabled_by_default":true, "transport":0, "stdio":null, "http":null,
            "budgets":null, "updated_at_ms":0,
        }])
    );
    let core_detail: serde_json::Value = server.get("/admin/api/mcp/servers/core").await.json();
    assert_eq!(core_detail["server"], list0["servers"][0]);
    let core_delete: serde_json::Value = server.delete("/admin/api/mcp/servers/core").await.json();
    assert_eq!(core_delete["success"], false);
    let core_replace: serde_json::Value = server
        .post("/admin/api/mcp/servers")
        .json(
            &serde_json::json!({"server_id":"core","transport":"stdio","stdio":{"command":"echo"}}),
        )
        .await
        .json();
    assert_eq!(core_replace["success"], false);

    let create_body = serde_json::json!({
        "server_id": "fs",
        "display_name": "FS",
        "transport": "stdio",
        "stdio": {
            "command": "echo",
            "args": ["hello"],
            "env": {"K":"V"},
            "cwd": ""
        },
        "budgets": {"tool_timeout_ms": 1000}
    });
    let upsert: serde_json::Value = server
        .post("/admin/api/mcp/servers")
        .json(&create_body)
        .await
        .json();
    assert!(upsert["success"].as_bool().unwrap());

    let list1: serde_json::Value = server.get("/admin/api/mcp/servers").await.json();
    assert!(list1["success"].as_bool().unwrap());
    let servers = list1["servers"].as_array().unwrap();
    assert!(servers.iter().any(|s| s["server_id"] == "fs"));

    let http_body = serde_json::json!({
        "server_id": "remote-docs",
        "display_name": "Remote Docs",
        "transport": "streamable_http",
        "http": {
            "url": "https://example.com/mcp",
            "headers": {"x-team":"ai-platform"},
            "auth_ref": "mcp-prod"
        }
    });
    let http_upsert: serde_json::Value = server
        .post("/admin/api/mcp/servers")
        .json(&http_body)
        .await
        .json();
    assert!(http_upsert["success"].as_bool().unwrap());

    let http_detail: serde_json::Value = server
        .get("/admin/api/mcp/servers/remote-docs")
        .await
        .json();
    assert!(http_detail["success"].as_bool().unwrap());
    assert_eq!(http_detail["server"]["transport"], 2);
    assert_eq!(
        http_detail["server"]["http"]["url"],
        serde_json::Value::String("https://example.com/mcp".to_string())
    );

    let del: serde_json::Value = server.delete("/admin/api/mcp/servers/fs").await.json();
    assert!(del["success"].as_bool().unwrap());

    let list2: serde_json::Value = server.get("/admin/api/mcp/servers").await.json();
    assert!(list2["success"].as_bool().unwrap());
    let servers2 = list2["servers"].as_array().unwrap();
    assert!(!servers2.iter().any(|s| s["server_id"] == "fs"));
}

#[tokio::test]
async fn test_admin_mcp_servers_validation() {
    let (_h, grpc_url, consumers) = start_test_grpc().await;
    let node_client =
        spear_next::proto::sms::node_service_client::NodeServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let task_client =
        spear_next::proto::sms::task_service_client::TaskServiceClient::connect(grpc_url.clone())
            .await
            .unwrap();
    let placement_client =
        spear_next::proto::sms::placement_service_client::PlacementServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let mcp_registry_client =
        spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();

    let backend_registry_client =
        spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let ai_backend_control_plane_client =
        spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let instance_registry_client =
        spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_registry_client =
        spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let execution_index_client =
        spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();
    let admin_credential_client =
        spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::connect(
            grpc_url.clone(),
        )
        .await
        .unwrap();

    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        config: Arc::new(SmsConfig::default()),
        node_client,
        task_client,
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        placement_client,
        instance_registry_client,
        execution_registry_client,
        execution_index_client,
        execution_artifact_client: spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        global_settings_client: spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(tonic::transport::Channel::from_shared(grpc_url.clone()).unwrap().connect_lazy()),
        mcp_registry_client,
        backend_registry_client,
        ai_backend_control_plane_client,
        admin_credential_client,
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    let bad_transport = serde_json::json!({
        "server_id": "x",
        "transport": "bad"
    });
    let resp: serde_json::Value = server
        .post("/admin/api/mcp/servers")
        .json(&bad_transport)
        .await
        .json();
    assert!(!resp["success"].as_bool().unwrap());

    let missing_http_url = serde_json::json!({
        "server_id": "remote",
        "transport": "streamable_http",
        "http": {
            "url": "",
            "headers": {"x-team":"ai-platform"}
        }
    });
    let http_resp: serde_json::Value = server
        .post("/admin/api/mcp/servers")
        .json(&missing_http_url)
        .await
        .json();
    assert!(!http_resp["success"].as_bool().unwrap());

    let preview_resp: serde_json::Value = server
        .post("/admin/api/mcp/servers/preview")
        .json(&serde_json::json!({
            "transport": "bad"
        }))
        .await
        .json();
    assert!(!preview_resp["success"].as_bool().unwrap());
}

#[tokio::test(start_paused = true)]
async fn test_unhealthy_node_is_marked_offline_not_removed() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let cfg = spear_next::sms::config::SmsConfig {
        heartbeat_timeout: 1,
        cleanup_interval: 1,
        ..Default::default()
    };
    let mut cfg = cfg;
    cfg.database.db_type = "memory".to_string();
    let service = SmsServiceImpl::new(
        std::sync::Arc::new(tokio::sync::RwLock::new(
            spear_next::sms::services::NodeService::new(),
        )),
        std::sync::Arc::new(spear_next::sms::services::ResourceService::new()),
        std::sync::Arc::new(cfg),
    )
    .await
    .unwrap();

    let process_service = service.clone();
    let handle = tokio::spawn(async move {
        Server::builder()
            .add_service(NodeServiceServer::new(service.clone()))
            .add_service(TaskServiceServer::new(service.clone()))
            .add_service(PlacementServiceServer::new(service))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });

    let mut node_client = spear_next::proto::sms::node_service_client::NodeServiceClient::connect(
        format!("http://{}", addr),
    )
    .await
    .unwrap();
    let now = chrono::Utc::now().timestamp();
    let uuid = uuid::Uuid::new_v4().to_string();
    node_client
        .register_node(RegisterNodeRequest {
            node: Some(Node {
                uuid: uuid.clone(),
                ip_address: "10.0.0.9".into(),
                port: 8009,
                http_port: 0,
                status: "online".into(),
                last_heartbeat: now - 10,
                registered_at: now,
                metadata: Default::default(),
            }),
        })
        .await
        .unwrap();

    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    let query = spear_next::proto::sms::GetNodeRequest { uuid: uuid.clone() };
    assert_eq!(
        node_client
            .get_node(query.clone())
            .await
            .unwrap()
            .into_inner()
            .node
            .unwrap()
            .status,
        "online"
    );
    let owner = spear_next::sms::maintenance::SmsMaintenance::start(&process_service);
    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }

    let resp = node_client
        .get_node(spear_next::proto::sms::GetNodeRequest { uuid: uuid.clone() })
        .await
        .unwrap()
        .into_inner();
    assert!(resp.found);
    assert_eq!(
        resp.node.as_ref().unwrap().status.to_ascii_lowercase(),
        "offline"
    );

    owner.shutdown().await.unwrap();
    // A new stale heartbeat proves no cleanup worker survives its owner.
    // 再写入过期心跳，验证所有者停止后不再有清理任务。
    process_service
        .node_service()
        .write()
        .await
        .update_heartbeat(&uuid, now - 10)
        .await
        .unwrap();
    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    assert_eq!(
        node_client
            .get_node(query)
            .await
            .unwrap()
            .into_inner()
            .node
            .unwrap()
            .status,
        "online"
    );
    handle.abort();
}
