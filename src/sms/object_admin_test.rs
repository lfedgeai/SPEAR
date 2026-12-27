use crate::proto::sms::{
    admin_credential_service_client::AdminCredentialServiceClient,
    ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient,
    backend_registry_service_client::BackendRegistryServiceClient,
    execution_artifact_service_client::ExecutionArtifactServiceClient,
    execution_index_service_client::ExecutionIndexServiceClient,
    execution_registry_service_client::ExecutionRegistryServiceClient,
    global_settings_service_client::GlobalSettingsServiceClient,
    instance_registry_service_client::InstanceRegistryServiceClient,
    mcp_registry_service_client::McpRegistryServiceClient, node_service_client::NodeServiceClient,
    placement_service_client::PlacementServiceClient, task_service_client::TaskServiceClient,
    task_service_server::TaskServiceServer, DeleteTaskRequest, TaskPriority,
};
use crate::sms::config::SmsConfig;
use crate::sms::gateway::ExecutionStreamRegistry;
use crate::sms::services::{NodeService, ResourceService};
use crate::sms::task_api::{
    build_register_task_request, RegisterTaskSpec, TaskExecutableReferenceSpec, TaskExecutableSpec,
};
use crate::sms::web_admin::create_admin_router;
use crate::sms::SmsServiceImpl;
use crate::storage::kv::KvStoreConfig;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use std::collections::HashMap;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tokio_stream::wrappers::TcpListenerStream;
use tokio_util::sync::CancellationToken;
use tonic::transport::{Channel, Server};
use tower::ServiceExt;

struct ObjectAdminHarness {
    project_id: String,
    router: axum::Router,
    task_client: TaskServiceClient<Channel>,
    _grpc_cancel: CancellationToken,
    _blob_dir: TempDir,
    _logs_dir: TempDir,
}

/// Build one admin-router harness backed by the real TaskService implementation.
/// 构造一个由真实 TaskService 实现支撑的管理端路由测试夹具。
async fn make_harness() -> ObjectAdminHarness {
    let blob_dir = tempfile::tempdir().expect("temp blob dir");
    let logs_dir = tempfile::tempdir().expect("temp logs dir");
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".to_string();
    config.index_kv = Some(KvStoreConfig::memory());
    config.object_storage.local_fs.root_dir = blob_dir.path().to_string_lossy().to_string();
    config.execution_logs_dir = logs_dir.path().to_string_lossy().to_string();

    let service = SmsServiceImpl::new(
        Arc::new(RwLock::new(NodeService::new())),
        Arc::new(ResourceService::new()),
        Arc::new(config.clone()),
    )
    .await
    .unwrap();

    let project_id = service
        .projects
        .create("object tests", "", "")
        .await
        .unwrap()
        .project_id;
    let grpc_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind grpc listener");
    let grpc_addr = grpc_listener.local_addr().expect("grpc addr");
    let grpc_cancel = CancellationToken::new();
    let grpc_cancel_clone = grpc_cancel.clone();
    let service_clone = service.clone();
    tokio::spawn(async move {
        let _ = Server::builder()
            .add_service(TaskServiceServer::new(service_clone))
            .serve_with_incoming_shutdown(
                TcpListenerStream::new(grpc_listener),
                grpc_cancel_clone.cancelled(),
            )
            .await;
    });

    let channel = Channel::from_shared(format!("http://{}", grpc_addr))
        .expect("grpc url")
        .connect()
        .await
        .expect("connect grpc");

    let router = create_admin_router(crate::sms::gateway::GatewayState {
        project_client: crate::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
        project_fs_client: crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
        config: Arc::new(config),
        node_client: NodeServiceClient::new(channel.clone()),
        task_client: TaskServiceClient::new(channel.clone()),
        task_assignment_client:
            crate::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(
                channel.clone(),
            ),
        placement_client: PlacementServiceClient::new(channel.clone()),
        instance_registry_client: InstanceRegistryServiceClient::new(channel.clone()),
        execution_registry_client: ExecutionRegistryServiceClient::new(channel.clone()),
        execution_index_client: ExecutionIndexServiceClient::new(channel.clone()),
        execution_artifact_client: ExecutionArtifactServiceClient::new(channel.clone()),
        global_settings_client: GlobalSettingsServiceClient::new(channel.clone()),
        mcp_registry_client: McpRegistryServiceClient::new(channel.clone()),
        backend_registry_client: BackendRegistryServiceClient::new(channel.clone()),
        ai_backend_control_plane_client: AiBackendControlPlaneServiceClient::new(channel.clone()),
        admin_credential_client: AdminCredentialServiceClient::new(channel.clone()),
        session_trigger_store: crate::sms::session_trigger_store::SessionTriggerStore::default(),
        execution_stream_registry: ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 8 * 1024 * 1024,
        // HTTP and RPC share the authoritative Objects repository.
        // HTTP 与 RPC 共享同一份权威 Objects 仓库。
        blob_store: service.blob_store(),
        object_consumer_repository: service.object_consumer_repository(),
    });

    ObjectAdminHarness {
        project_id,
        router,
        task_client: TaskServiceClient::new(channel),
        _grpc_cancel: grpc_cancel,
        _blob_dir: blob_dir,
        _logs_dir: logs_dir,
    }
}

async fn upload_object(router: &axum::Router) -> String {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/admin/api/objects")
                .header("content-type", "application/wasm")
                .header("x-file-name", "demo.wasm")
                .body(Body::from(vec![0, 97, 115, 109]))
                .expect("upload request"),
        )
        .await
        .expect("upload response");
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("upload body");
    serde_json::from_slice::<serde_json::Value>(&body)
        .expect("upload json")
        .get("key")
        .and_then(|value| value.as_str())
        .expect("object key")
        .to_string()
}

async fn register_object_task(
    task_client: &mut TaskServiceClient<Channel>,
    object_key: &str,
    project_id: &str,
) -> String {
    let response = task_client
        .register_task(tonic::Request::new(build_register_task_request(
            RegisterTaskSpec {
                project_id: project_id.to_string(),
                name: "demo-task".to_string(),
                description: "task using one object".to_string(),
                priority: TaskPriority::Normal as i32,
                desired_replicas: 1,
                scheduling_strategy: None,
                endpoint: "demo-endpoint".to_string(),
                version: "v1".to_string(),
                capabilities: vec!["echo".to_string()],
                metadata: HashMap::new(),
                config: HashMap::new(),
                executable: Some(TaskExecutableSpec {
                    executable_type: "wasm".to_string(),
                    reference: TaskExecutableReferenceSpec::Object {
                        object_key: object_key.to_string(),
                    },
                    name: Some("demo.wasm".to_string()),
                    checksum_sha256: None,
                    args: None,
                    env: None,
                }),
            },
        )))
        .await
        .expect("register task");
    let payload = response.into_inner();
    assert!(payload.success, "{}", payload.message);
    payload.task_id
}

#[tokio::test]
async fn admin_object_routes_surface_consumers_and_block_delete() {
    let harness = make_harness().await;
    let object_key = upload_object(&harness.router).await;

    let mut task_client = harness.task_client.clone();
    let task_id = register_object_task(&mut task_client, &object_key, &harness.project_id).await;

    let detail = harness
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/admin/api/objects/{}", object_key))
                .body(Body::empty())
                .expect("detail request"),
        )
        .await
        .expect("detail response");
    assert_eq!(detail.status(), StatusCode::OK);
    let detail_body = to_bytes(detail.into_body(), usize::MAX)
        .await
        .expect("detail body");
    let detail_json: serde_json::Value = serde_json::from_slice(&detail_body).expect("detail json");
    assert_eq!(
        detail_json
            .get("active_consumer_count")
            .and_then(|value| value.as_u64()),
        Some(1)
    );
    assert_eq!(
        detail_json
            .get("blocking_delete")
            .and_then(|value| value.as_bool()),
        Some(true)
    );

    let consumers = harness
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/admin/api/objects/{}/consumers", object_key))
                .body(Body::empty())
                .expect("consumers request"),
        )
        .await
        .expect("consumers response");
    assert_eq!(consumers.status(), StatusCode::OK);
    let consumers_body = to_bytes(consumers.into_body(), usize::MAX)
        .await
        .expect("consumers body");
    let consumers_json: serde_json::Value =
        serde_json::from_slice(&consumers_body).expect("consumers json");
    assert_eq!(
        consumers_json
            .get("consumers")
            .and_then(|value| value.as_array())
            .map(|items| items.len()),
        Some(1)
    );
    assert_eq!(
        consumers_json["consumers"][0]["task_id"].as_str(),
        Some(task_id.as_str())
    );
    assert_eq!(
        consumers_json["consumers"][0]["task_status"].as_str(),
        Some("registered")
    );

    let delete = harness
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/admin/api/objects/{}", object_key))
                .body(Body::empty())
                .expect("delete request"),
        )
        .await
        .expect("delete response");
    assert_eq!(delete.status(), StatusCode::OK);
    let delete_body = to_bytes(delete.into_body(), usize::MAX)
        .await
        .expect("delete body");
    let delete_json: serde_json::Value = serde_json::from_slice(&delete_body).expect("delete json");
    assert_eq!(delete_json["success"].as_bool(), Some(false));
    assert_eq!(delete_json["error"].as_str(), Some("OBJECT_IN_USE"));
    assert_eq!(delete_json["active_consumer_count"].as_u64(), Some(1));
}

#[tokio::test]
async fn admin_object_routes_release_consumers_after_task_deletion() {
    let harness = make_harness().await;
    let object_key = upload_object(&harness.router).await;

    let mut task_client = harness.task_client.clone();
    let task_id = register_object_task(&mut task_client, &object_key, &harness.project_id).await;
    let delete_task = task_client
        .delete_task(tonic::Request::new(DeleteTaskRequest {
            task_id: task_id.clone(),
            reason: "cleanup".to_string(),
            force: false,
        }))
        .await
        .expect("delete task")
        .into_inner();
    assert!(delete_task.success, "{}", delete_task.message);

    let consumers = harness
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/admin/api/objects/{}/consumers", object_key))
                .body(Body::empty())
                .expect("consumers request"),
        )
        .await
        .expect("consumers response");
    assert_eq!(consumers.status(), StatusCode::OK);
    let consumers_body = to_bytes(consumers.into_body(), usize::MAX)
        .await
        .expect("consumers body");
    let consumers_json: serde_json::Value =
        serde_json::from_slice(&consumers_body).expect("consumers json");
    assert_eq!(consumers_json["active_consumer_count"].as_u64(), Some(0));
    assert_eq!(
        consumers_json["consumers"]
            .as_array()
            .map(|items| items.len()),
        Some(0)
    );

    let delete_object = harness
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/admin/api/objects/{}", object_key))
                .body(Body::empty())
                .expect("delete object request"),
        )
        .await
        .expect("delete object response");
    assert_eq!(delete_object.status(), StatusCode::OK);
    let delete_body = to_bytes(delete_object.into_body(), usize::MAX)
        .await
        .expect("delete object body");
    let delete_json: serde_json::Value =
        serde_json::from_slice(&delete_body).expect("delete object json");
    assert_eq!(delete_json["success"].as_bool(), Some(true));
}
