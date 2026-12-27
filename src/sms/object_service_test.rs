use crate::proto::sms::{
    admin_credential_service_client::AdminCredentialServiceClient,
    backend_registry_service_client::BackendRegistryServiceClient,
    execution_index_service_client::ExecutionIndexServiceClient,
    execution_registry_service_client::ExecutionRegistryServiceClient,
    instance_registry_service_client::InstanceRegistryServiceClient,
    mcp_registry_service_client::McpRegistryServiceClient, node_service_client::NodeServiceClient,
    placement_service_client::PlacementServiceClient, task_service_client::TaskServiceClient,
};
use crate::sms::gateway::{create_gateway_router, GatewayState};
use axum::body;
use axum::http::{Request, StatusCode};
use axum::{body::Body, Router};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use uuid::Uuid;

async fn make_router_with_limit(limit: usize) -> Router {
    let channel = tonic::transport::Channel::from_static("http://localhost:50051").connect_lazy();
    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let consumers = crate::sms::object_consumers::test_object_consumer_repository();
    let state = GatewayState {
        project_client: crate::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
        project_fs_client: crate::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
        config: Arc::new(crate::sms::config::SmsConfig::default()),
        node_client: NodeServiceClient::new(channel.clone()),
        task_client: TaskServiceClient::new(channel.clone()),
        task_assignment_client: crate::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(channel.clone()),
        placement_client: PlacementServiceClient::new(channel.clone()),
        instance_registry_client: InstanceRegistryServiceClient::new(channel.clone()),
        execution_registry_client: ExecutionRegistryServiceClient::new(channel.clone()),
        execution_index_client: ExecutionIndexServiceClient::new(channel.clone()),
        execution_artifact_client:
            crate::proto::sms::execution_artifact_service_client::ExecutionArtifactServiceClient::new(channel.clone()),
        global_settings_client:
            crate::proto::sms::global_settings_service_client::GlobalSettingsServiceClient::new(
                channel.clone(),
            ),
        mcp_registry_client: McpRegistryServiceClient::new(channel.clone()),
        backend_registry_client: BackendRegistryServiceClient::new(channel.clone()),
        ai_backend_control_plane_client:
            crate::proto::sms::ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient::new(channel.clone()),
        admin_credential_client: AdminCredentialServiceClient::new(channel.clone()),
        session_trigger_store: crate::sms::session_trigger_store::SessionTriggerStore::default(),
        execution_stream_registry: crate::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: limit,
        blob_store: crate::sms::blob_store::local_fs_blob_store(objects_dir.clone(), consumers.clone()).await.expect("initialize test Objects store"),
        object_consumer_repository: consumers,
    };
    create_gateway_router(state)
}

#[tokio::test]
async fn upload_small_object_succeeds() {
    let app = make_router_with_limit(1024 * 1024).await;
    let data = vec![1u8; 1024];
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/objects")
        .body(Body::from(data.clone()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert!(resp.status().is_success());
    let body_bytes = body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    let id = json.get("id").and_then(|v| v.as_str()).unwrap().to_string();

    let get_req = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/objects/{}/content", id))
        .body(Body::empty())
        .unwrap();
    let get_resp = app.clone().oneshot(get_req).await.unwrap();
    assert!(get_resp.status().is_success());
    let downloaded = body::to_bytes(get_resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(downloaded.len(), data.len());
}

#[tokio::test]
async fn upload_exceeds_limit_fails() {
    let app = make_router_with_limit(1024).await;
    let data = vec![0u8; 2048];
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/objects")
        .body(Body::from(data))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn object_meta_endpoint_reports_size() {
    let app = make_router_with_limit(1024 * 1024).await;
    let data = vec![3u8; 4096];
    let up_req = Request::builder()
        .method("POST")
        .uri("/api/v1/objects")
        .body(Body::from(data.clone()))
        .unwrap();
    let up_resp = app.clone().oneshot(up_req).await.unwrap();
    assert!(up_resp.status().is_success());
    let up_body = body::to_bytes(up_resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&up_body).unwrap();
    let id = json.get("id").and_then(|v| v.as_str()).unwrap().to_string();

    let meta_req = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/objects/{}", id))
        .body(Body::empty())
        .unwrap();
    let meta_resp = app.clone().oneshot(meta_req).await.unwrap();
    assert!(meta_resp.status().is_success());
    let m_bytes = body::to_bytes(meta_resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    let m: serde_json::Value = serde_json::from_slice(&m_bytes).unwrap();
    assert_eq!(m.get("found").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        m.get("size").and_then(|v| v.as_u64()),
        Some(data.len() as u64)
    );
}
