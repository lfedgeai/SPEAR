use axum_test::TestServer;
use spear_next::sms::config::SmsConfig;
use spear_next::sms::gateway::GatewayState;
use spear_next::sms::web_admin::create_admin_router;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tonic::transport::Server;

async fn create_task_admin_test_server() -> (TestServer, tokio::task::JoinHandle<()>) {
    use spear_next::proto::sms::{
        node_service_server::NodeServiceServer, placement_service_server::PlacementServiceServer,
        task_service_server::TaskServiceServer,
    };
    use spear_next::sms::service::SmsServiceImpl;
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    // Share one isolated object directory across RPC and HTTP / RPC 与 HTTP 共用隔离的对象目录。
    let objects_dir = tempfile::tempdir().unwrap();
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".to_string();
    config.object_storage.local_fs.root_dir = objects_dir.path().to_string_lossy().into_owned();
    let blob_store = spear_next::sms::blob_store::local_fs_blob_store(
        config.object_storage.local_fs.root_dir.clone(),
        std::sync::Arc::new(
            spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(
                spear_next::storage::MemoryKvStore::new(),
            )),
        ),
    )
    .await
    .expect("initialize test Objects store");
    let sms_service = SmsServiceImpl::new(
        Arc::new(tokio::sync::RwLock::new(
            spear_next::sms::services::NodeService::new(),
        )),
        Arc::new(spear_next::sms::services::ResourceService::new()),
        Arc::new(config),
    )
    .await
    .unwrap();
    let consumers = sms_service.object_consumer_repository();
    let handle = tokio::spawn(async move {
        let _objects_dir = objects_dir;
        let sms_service_node = sms_service.clone();
        let sms_service_task = sms_service.clone();
        Server::builder()
            .add_service(
                spear_next::proto::sms::project_service_server::ProjectServiceServer::new(
                    sms_service.clone(),
                ),
            )
            .add_service(NodeServiceServer::new(sms_service_node))
            .add_service(TaskServiceServer::new(sms_service_task))
            .add_service(PlacementServiceServer::new(sms_service))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });

    let channel = tonic::transport::Channel::from_shared(format!("http://{}", addr))
        .unwrap()
        .connect()
        .await
        .unwrap();
    let state = GatewayState {
        object_consumer_repository: consumers,
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
        config: Arc::new(SmsConfig::default()),
        node_client: spear_next::proto::sms::node_service_client::NodeServiceClient::new(
            channel.clone(),
        ),
        task_client: spear_next::proto::sms::task_service_client::TaskServiceClient::new(
            channel.clone(),
        ),
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(channel.clone()),
        placement_client:
            spear_next::proto::sms::placement_service_client::PlacementServiceClient::new(
                channel.clone(),
            ),
        instance_registry_client:
            spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::new(
                channel.clone(),
            ),
        execution_registry_client:
            spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::new(
                channel.clone(),
            ),
        execution_index_client:
            spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::new(
                channel.clone(),
            ),
        execution_artifact_client:
            spear_next::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(
                channel.clone(),
            ),
        global_settings_client:
            spear_next::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(
                channel.clone(),
            ),
        mcp_registry_client:
            spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::new(
                channel.clone(),
            ),
        backend_registry_client:
            spear_next::proto::sms::backend_registry_service_client::BackendRegistryServiceClient::new(
                channel.clone(),
            ),
        ai_backend_control_plane_client:
            spear_next::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::new(
                channel.clone(),
            ),
        admin_credential_client:
            spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::new(
                channel.clone(),
            ),
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store,
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };
    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    (server, handle)
}

#[tokio::test]
async fn test_admin_task_mcp_defaults_and_explicit_opt_out() {
    // HTTP registration must persist the same defaults used by gRPC creation.
    // HTTP 注册必须持久化与 gRPC 创建相同的默认值。
    let (server, handle) = create_task_admin_test_server().await;
    let project_id = create_project(&server).await;
    for (index, config) in [serde_json::json!({}), serde_json::json!({
        "mcp.enabled":"false", "mcp.default_enabled_server_ids":"[]", "mcp.allowed_server_ids":"[]"
    })].into_iter().enumerate() {
        let created: serde_json::Value = server.post("/admin/api/tasks").json(&serde_json::json!({
            "project_id":project_id, "name":format!("mcp-{index}"), "endpoint":format!("mcp-{index}"),
            "version":"v1", "config":config
        })).await.json();
        assert_eq!(created["success"], true, "{created}");
        let id = created["task_id"].as_str().unwrap();
        let detail: serde_json::Value = server.get(&format!("/admin/api/tasks/{id}")).await.json();
        assert_eq!(detail["task"]["config"], if index == 0 { serde_json::json!({
            "mcp.enabled":"true", "mcp.default_enabled_server_ids":"[\"core\"]",
            "mcp.allowed_server_ids":"[\"core\"]"
        }) } else { config });
    }
    // This fixture deliberately has no MCP registry RPC service.
    // 此夹具有意不注册 MCP registry RPC 服务。
    let catalog: serde_json::Value = server.get("/admin/api/mcp/servers").await.json();
    assert_eq!(catalog["success"], true);
    assert_eq!(catalog["total_count"], 1);
    assert_eq!(catalog["servers"][0]["server_id"], "core");
    assert!(catalog["message"].is_string());
    handle.abort();
}

// Legacy creation is retired; persisted-grant protection is tested with seeded KV in project_files_test.
// 旧授权创建已退出；持久化授权的删除保护由 project_files_test 注入 KV 验证。
#[tokio::test]
async fn test_admin_project_file_grants_protect_objects_until_revoked() {
    let (server, handle) = create_task_admin_test_server().await;
    let project = create_project(&server).await;
    let uploaded: serde_json::Value = server
        .post("/admin/api/objects")
        .bytes(axum::body::Bytes::from_static(b"input\n"))
        .await
        .json();
    assert_eq!(uploaded["success"], true, "{uploaded}");
    let key = uploaded["key"].as_str().unwrap();
    let path = format!("/admin/api/projects/{project}/files");
    let object_path = format!("/admin/api/objects/{key}");
    let grant = serde_json::json!({"path":"/files/input.txt","object_key":key});
    let response = server.post(&path).json(&grant).await;
    response.assert_status(axum::http::StatusCode::METHOD_NOT_ALLOWED);
    let catalog: serde_json::Value = server.get(&path).await.json();
    assert_eq!(catalog, serde_json::json!({"files":[]}));
    server
        .post(&path)
        .json(&serde_json::json!({"path":"/files/../secret","object_key":key}))
        .await
        .assert_status(axum::http::StatusCode::METHOD_NOT_ALLOWED);
    let revoke = format!("{path}/{}", uuid::Uuid::new_v4());
    server.delete(&revoke).await.assert_status_ok();
    server.delete(&revoke).await.assert_status_ok();
    let empty: serde_json::Value = server.get(&path).await.json();
    assert_eq!(empty, serde_json::json!({"files":[]}));
    let deleted: serde_json::Value = server.delete(&object_path).await.json();
    assert_eq!(deleted, serde_json::json!({"success":true}));
    server
        .delete(&format!("/admin/api/projects/{project}"))
        .await
        .assert_status_ok();
    handle.abort();
}

#[tokio::test]
async fn test_admin_tasks_schema_contains_expected_fields() {
    let (server, handle) = create_task_admin_test_server().await;
    let project_id = create_project(&server).await;

    let create_body = serde_json::json!({
        "project_id": project_id,
        "name": "task-a",
        "description": "d",
        "priority": "normal",
        "desired_replicas": 2,
        "scheduling_strategy": "spread",
        "endpoint": "task-a",
        "version": "v1",
        "capabilities": ["c"]
    });
    let resp = server.post("/admin/api/tasks").json(&create_body).await;
    resp.assert_status_ok();

    let resp = server.get("/admin/api/tasks").await;
    resp.assert_status_ok();
    let body: serde_json::Value = resp.json();
    let t = body["tasks"].as_array().unwrap()[0].clone();
    let obj = t.as_object().unwrap();
    for k in [
        "project_id",
        "task_id",
        "name",
        "status",
        "priority",
        "desired_replicas",
        "scheduling_strategy",
        "endpoint",
        "version",
        "registered_at",
        "last_heartbeat",
    ] {
        assert!(obj.contains_key(k));
    }

    handle.abort();
}

#[tokio::test]
async fn test_admin_tasks_query_uses_server_side_search_sort_and_pagination() {
    let (server, handle) = create_task_admin_test_server().await;
    let project_id = create_project(&server).await;

    for (name, endpoint) in [
        ("task-search-a", "task-search-a"),
        ("task-search-b", "task-search-b"),
        ("task-other", "task-other"),
    ] {
        let create_body = serde_json::json!({
            "project_id": project_id,
            "name": name,
            "description": "query coverage",
            "priority": "normal",
            "desired_replicas": 1,
            "scheduling_strategy": "spread",
            "endpoint": endpoint,
            "version": "v1",
            "capabilities": ["c"]
        });
        let resp = server.post("/admin/api/tasks").json(&create_body).await;
        resp.assert_status_ok();
    }

    let resp = server
        .get("/admin/api/tasks")
        .add_query_params(serde_json::json!({
            "q": "task-search",
            "sort_by": "name",
            "order": "desc",
            "limit": 1,
            "offset": 0
        }))
        .await;
    resp.assert_status_ok();
    let body: serde_json::Value = resp.json();
    assert_eq!(body["total_count"].as_u64().unwrap(), 2);
    assert_eq!(body["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(body["tasks"][0]["name"], "task-search-b");

    let resp = server
        .get("/admin/api/tasks")
        .add_query_params(serde_json::json!({
            "q": "task-search",
            "sort_by": "name",
            "order": "desc",
            "limit": 1,
            "offset": 1
        }))
        .await;
    resp.assert_status_ok();
    let body: serde_json::Value = resp.json();
    assert_eq!(body["total_count"].as_u64().unwrap(), 2);
    assert_eq!(body["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(body["tasks"][0]["name"], "task-search-a");

    handle.abort();
}

// Exercise the real Project API as the ownership prerequisite.
// 通过真实 Project API 创建任务归属前置数据。
async fn create_project(server: &TestServer) -> String {
    let response = server
        .post("/admin/api/projects")
        .json(&serde_json::json!({"name": "integration"}))
        .await;
    response.assert_status(axum::http::StatusCode::CREATED);
    response.json::<serde_json::Value>()["project_id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn test_admin_project_crud_and_task_delete_restriction() {
    let (server, handle) = create_task_admin_test_server().await;
    server
        .post("/admin/api/projects")
        .json(&serde_json::json!({"name": " "}))
        .await
        .assert_status_bad_request();
    let id = create_project(&server).await;
    let path = format!("/admin/api/projects/{id}");
    server
        .put(&path)
        .json(&serde_json::json!({"name": "renamed", "description": "line\nnext"}))
        .await
        .assert_status_ok();
    let detail: serde_json::Value = server.get(&path).await.json();
    assert_eq!(detail["name"], "renamed");
    assert_eq!(detail["description"], "line\nnext");
    let page: serde_json::Value = server.get("/admin/api/projects?limit=1").await.json();
    assert_eq!(page["total_count"], 1);
    assert_eq!(page["projects"][0]["project_id"], id);
    server
        .get("/admin/api/projects?limit=201")
        .await
        .assert_status_bad_request();
    let task: serde_json::Value = server.post("/admin/api/tasks")
        .json(&serde_json::json!({"project_id": id, "name": "owned", "endpoint": "owned", "version": "v1"}))
        .await.json();
    assert_eq!(task["success"], true, "{task}");
    server
        .delete(&path)
        .await
        .assert_status(axum::http::StatusCode::CONFLICT);
    let empty = create_project(&server).await;
    let empty_path = format!("/admin/api/projects/{empty}");
    server.delete(&empty_path).await.assert_status_ok();
    server.get(&empty_path).await.assert_status_not_found();
    handle.abort();
}

// Verify HTTP enforces hierarchy independently of UI controls.
// 验证 HTTP 层级校验独立于 UI 控件。
#[tokio::test]
async fn test_admin_project_hierarchy_contract() {
    let (server, handle) = create_task_admin_test_server().await;
    let root = create_project(&server).await;
    let mut parent = root.clone();
    let mut children = Vec::new();
    for name in ["child", "leaf"] {
        let response = server
            .post("/admin/api/projects")
            .json(&serde_json::json!({"name": name, "parent_project_id": parent}))
            .await;
        response.assert_status(axum::http::StatusCode::CREATED);
        let child: serde_json::Value = response.json();
        assert_eq!(child["parent_project_id"], parent);
        parent = child["project_id"].as_str().unwrap().to_string();
        children.push(parent.clone());
    }
    server
        .post("/admin/api/projects")
        .json(&serde_json::json!({"name":"fourth","parent_project_id":parent}))
        .await
        .assert_status(axum::http::StatusCode::CONFLICT);
    let root_path = format!("/admin/api/projects/{root}");
    server
        .delete(&root_path)
        .await
        .assert_status(axum::http::StatusCode::CONFLICT);
    server
        .put(&root_path)
        .json(&serde_json::json!({"name":"moved","parent_project_id":parent}))
        .await
        .assert_status(axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    let detail: serde_json::Value = server.get(&root_path).await.json();
    assert_eq!(detail["parent_project_id"], "");
    let page: serde_json::Value = server
        .get("/admin/api/projects?limit=1&offset=1")
        .await
        .json();
    assert_eq!(page["max_depth"], 3);
    assert_eq!(page["total_count"], 3);
    for child in children.iter().rev() {
        server
            .delete(&format!("/admin/api/projects/{child}"))
            .await
            .assert_status_ok();
    }
    server.delete(&root_path).await.assert_status_ok();
    handle.abort();
}
