use axum::{routing::post, Json, Router};
use axum_test::TestServer;
use serde_json::json;
use spear_next::proto::sms::{
    admin_credential_service_server::AdminCredentialServiceServer,
    ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient,
    ai_backend_control_plane_service_server::AiBackendControlPlaneServiceServer,
    backend_registry_service_client::BackendRegistryServiceClient,
    backend_registry_service_server::BackendRegistryServiceServer,
    node_service_client::NodeServiceClient, node_service_server::NodeServiceServer, Node,
    RegisterNodeRequest,
};
use spear_next::sms::config::SmsConfig;
use spear_next::sms::gateway::GatewayState;
use spear_next::sms::service::SmsServiceImpl;
use spear_next::sms::web_admin::create_admin_router;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tonic::transport::Server;
use uuid::Uuid;

async fn start_sms_grpc() -> (tokio::task::JoinHandle<()>, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let sms_service =
        SmsServiceImpl::with_storage_config(&spear_next::config::base::StorageConfig {
            backend: "memory".to_string(),
            ..Default::default()
        })
        .await
        .unwrap();

    let handle = tokio::spawn(async move {
        Server::builder()
            .add_service(NodeServiceServer::new(sms_service.clone()))
            .add_service(BackendRegistryServiceServer::new(sms_service.clone()))
            .add_service(AiBackendControlPlaneServiceServer::new(sms_service.clone()))
            .add_service(AdminCredentialServiceServer::new(sms_service))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });

    (handle, format!("http://{}", addr))
}

async fn create_admin_test_server(
    grpc_url: &str,
) -> (
    TestServer,
    NodeServiceClient<tonic::transport::Channel>,
    BackendRegistryServiceClient<tonic::transport::Channel>,
) {
    let channel = tonic::transport::Channel::from_shared(grpc_url.to_string())
        .unwrap()
        .connect()
        .await
        .unwrap();

    let objects_dir = std::env::temp_dir()
        .join(format!("spear-sms-objects-{}", Uuid::new_v4()))
        .to_string_lossy()
        .to_string();
    let state = GatewayState {
        // This fixture exercises AI APIs only, without object or task writes.
        // 此夹具仅测试 AI API，不写入对象或任务。
        object_consumer_repository: Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(
            Arc::new(spear_next::storage::MemoryKvStore::new()),
        )),
        project_client: spear_next::proto::sms::project_service_client::ProjectServiceClient::new(channel.clone()),
        project_fs_client: spear_next::proto::sms::project_file_system_service_client::ProjectFileSystemServiceClient::new(channel.clone()),
        config: Arc::new(SmsConfig::default()),
        node_client: NodeServiceClient::new(channel.clone()),
        task_client: spear_next::proto::sms::task_service_client::TaskServiceClient::new(
            channel.clone(),
        ),
        task_assignment_client: spear_next::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(channel.clone()),
        placement_client: spear_next::proto::sms::placement_service_client::PlacementServiceClient::new(
            channel.clone(),
        ),
        instance_registry_client: spear_next::proto::sms::instance_registry_service_client::InstanceRegistryServiceClient::new(
            channel.clone(),
        ),
        execution_registry_client: spear_next::proto::sms::execution_registry_service_client::ExecutionRegistryServiceClient::new(
            channel.clone(),
        ),
        execution_index_client: spear_next::proto::sms::execution_index_service_client::ExecutionIndexServiceClient::new(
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
        mcp_registry_client: spear_next::proto::sms::mcp_registry_service_client::McpRegistryServiceClient::new(
            channel.clone(),
        ),
        backend_registry_client: BackendRegistryServiceClient::new(channel.clone()),
        ai_backend_control_plane_client: AiBackendControlPlaneServiceClient::new(channel.clone()),
        admin_credential_client:
            spear_next::proto::sms::admin_credential_service_client::AdminCredentialServiceClient::new(
                channel.clone(),
            ),
        execution_stream_registry: spear_next::sms::gateway::ExecutionStreamRegistry::new(),
        cancel_token: CancellationToken::new(),
        max_upload_bytes: 64 * 1024 * 1024,
        blob_store: spear_next::sms::blob_store::local_fs_blob_store(objects_dir.clone(), std::sync::Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(std::sync::Arc::new(spear_next::storage::MemoryKvStore::new())))).await.expect("initialize test Objects store"),
        session_trigger_store: spear_next::sms::session_trigger_store::SessionTriggerStore::default(),
    };

    let app = create_admin_router(state);
    let server = TestServer::new(app.into_make_service()).unwrap();

    (
        server,
        NodeServiceClient::new(channel.clone()),
        BackendRegistryServiceClient::new(channel.clone()),
    )
}

fn remote_chat_model_access_verified_payload(provider_name: &str) -> serde_json::Value {
    json!({
        "success": true,
        "result": {
            "provider_name": provider_name,
                "api_profile": "chat_http",
                "phase": "model_access",
                "resolved_endpoint": "https://api.openai.com/v1/models",
                "http_status": 200,
                "checks": [
                    {"name": "connectivity", "ok": true},
                    {"name": "auth", "ok": true},
                    {"name": "model_access", "ok": true}
                ],
                "auth_valid": true,
                "model_accessible": true
        },
        "message": "authentication and model access verified",
        "latency_ms": 42,
    })
}

fn remote_openai_auth_failed_payload() -> serde_json::Value {
    json!({
        "success": false,
        "result": {
            "provider_name": "openai",
                "api_profile": "chat_http",
                "phase": "auth",
                "error_code": "auth_invalid",
                "resolved_endpoint": "https://api.openai.com/v1/models",
                "http_status": 401,
                "provider_code": "invalid_api_key",
                "checks": [
                    {"name": "connectivity", "ok": true},
                    {"name": "auth", "ok": false},
                    {"name": "model_access", "ok": false}
                ],
                "auth_valid": false
        },
        "message": "invalid api key",
        "latency_ms": 17,
    })
}

fn remote_qwen_model_access_verified_payload() -> serde_json::Value {
    json!({
        "success": true,
        "result": {
            "provider_name": "qwen",
                "api_profile": "chat_http",
                "phase": "model_access",
                "resolved_endpoint": "https://dashscope.aliyuncs.com/compatible-mode/v1/models",
                "http_status": 200,
                "checks": [
                    {"name": "connectivity", "ok": true},
                    {"name": "auth", "ok": true},
                    {"name": "model_access", "ok": true}
                ],
                "auth_valid": true,
                "model_accessible": true
        },
        "message": "authentication and model access verified",
        "latency_ms": 23,
    })
}

async fn start_spearlet_preflight_server(
    remote_payload: serde_json::Value,
    captured_requests: Option<Arc<Mutex<Vec<(String, serde_json::Value)>>>>,
) -> (tokio::task::JoinHandle<()>, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let local_captured_requests = captured_requests.clone();
    let remote_captured_requests = captured_requests.clone();
    let app = Router::new()
        .route(
            "/internal/ai/local-models/preflight",
            post(move |Json(payload): Json<serde_json::Value>| {
                let captured_requests = local_captured_requests.clone();
                async move {
                    if let Some(captured_requests) = captured_requests {
                        captured_requests
                            .lock()
                            .unwrap()
                            .push(("local".to_string(), payload));
                    }
                    Json(json!({
                        "success": true,
                        "details": {
                            "source_kind": "model_url",
                            "effective_model_path": "/var/lib/spear/local_models/llamacpp/models/qwen.gguf",
                            "final_url": "https://models.example.com/qwen.gguf",
                            "http_status": 200,
                            "content_length": 1024
                        },
                        "message": "model_url is reachable from the node"
                    }))
                }
            }),
        )
        .route(
            "/internal/ai/backends/preflight",
            post(move |Json(payload): Json<serde_json::Value>| {
                let remote_payload = remote_payload.clone();
                let captured_requests = remote_captured_requests.clone();
                async move {
                    if let Some(captured_requests) = captured_requests {
                        captured_requests
                            .lock()
                            .unwrap()
                            .push(("remote".to_string(), payload));
                    }
                    Json(remote_payload)
                }
            }),
        );
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (handle, port)
}

// Exercise the policy through the real router, node lookup and HTTP probes.
// 通过实际路由、节点查询和 HTTP 探测验证多节点策略。
#[tokio::test]
async fn preflight_policy_preserves_order_and_partial_results() {
    let (grpc, url) = start_sms_grpc().await;
    let (server, mut nodes, _) = create_admin_test_server(&url).await;
    let (first, port_a) =
        start_spearlet_preflight_server(remote_openai_auth_failed_payload(), None).await;
    let (second, port_b) =
        start_spearlet_preflight_server(remote_chat_model_access_verified_payload("openai"), None)
            .await;
    for (uuid, port) in [("a", port_a), ("b", port_b)] {
        assert!(
            nodes
                .register_node(RegisterNodeRequest {
                    node: Some(Node {
                        uuid: uuid.into(),
                        ip_address: "127.0.0.1".into(),
                        port: 50052,
                        http_port: i32::from(port),
                        status: "online".into(),
                        ..Default::default()
                    })
                })
                .await
                .unwrap()
                .into_inner()
                .success
        );
    }
    for (policy, success, expected, message) in [
        (
            "strict_all_nodes",
            false,
            vec![("a", false)],
            "a: invalid api key",
        ),
        (
            "best_effort",
            true,
            vec![("a", false), ("b", true)],
            "preflight completed with warnings because verification_policy=best_effort",
        ),
    ] {
        let body:serde_json::Value=server.post("/admin/api/ai-backends/preflight").json(&json!({
            "backend":{"display_name":"chat","provider_name":"openai","model":"chat","hosting":"remote","api_profile":"chat_http","spec":{"operations":[]},"remote":{"config":{"base_url":"https://example.com","credential_ref":"openai-prod","operations":["chat_completions"],"transports":["http"]}}},
            "verification_policy":policy,"node_uuids":["b","a","b"]
        })).await.json();
        assert_eq!(body["success"], success);
        assert_eq!(body["message"], message);
        let actual = body["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["node_uuid"].as_str().unwrap(),
                    r["success"].as_bool().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }
    first.abort();
    second.abort();
    grpc.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_proxies_to_target_node() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, mut node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;
    let captured_requests = Arc::new(Mutex::new(Vec::new()));
    let (spearlet_handle, http_port) = start_spearlet_preflight_server(
        remote_chat_model_access_verified_payload("openai"),
        Some(captured_requests.clone()),
    )
    .await;

    let response = node_client
        .register_node(RegisterNodeRequest {
            node: Some(Node {
                uuid: "node-preflight-1".to_string(),
                ip_address: "127.0.0.1".to_string(),
                port: 50052,
                http_port: http_port as i32,
                status: "online".to_string(),
                last_heartbeat: 0,
                registered_at: 0,
                metadata: HashMap::new(),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(response.success);

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Local llama.cpp",
                "provider_name": "llamacpp",
                "model": "qwen",
                "hosting": "local",
                "api_profile": "llamacpp",
                "spec": {
                    "base_url": "",
                    "operations": ["chat_completions"],
                    "features": [],
                    "transports": ["http"],
                    "weight": 100,
                    "priority": 0
                },
                "local": {
                    "runtime": "llamacpp",
                    "config": {
                        "model_url": "https://models.example.com/qwen.gguf",
                        "skip_download": false,
                        "download_timeout_s": 30
                    }
                }
            },
            "node_uuids": ["node-preflight-1"]
        }))
        .await
        .json();

    assert!(body["success"].as_bool().unwrap());
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["node_uuid"], "node-preflight-1");
    assert_eq!(results[0]["success"], true);
    assert_eq!(results[0]["details"]["kind"], "local_model");
    assert_eq!(results[0]["details"]["source"]["source_kind"], "model_url");
    assert_eq!(body["message"], serde_json::Value::Null);
    let captured_requests = captured_requests.lock().unwrap();
    assert_eq!(captured_requests.len(), 1);
    assert_eq!(captured_requests[0].0, "local");
    assert_eq!(captured_requests[0].1["runtime"], "llamacpp");
    assert!(captured_requests[0].1.get("provider_name").is_none());
    assert_eq!(captured_requests[0].1["model"], "qwen");
    assert_eq!(
        captured_requests[0].1["model_url"],
        "https://models.example.com/qwen.gguf"
    );
    assert!(captured_requests[0].1.get("provider").is_none());

    spearlet_handle.abort();
    grpc_handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_preserves_custom_provider_identity() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, mut node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;
    let captured_requests = Arc::new(Mutex::new(Vec::new()));
    let (spearlet_handle, http_port) = start_spearlet_preflight_server(
        remote_chat_model_access_verified_payload("my-company-gateway"),
        Some(captured_requests.clone()),
    )
    .await;

    let response = node_client
        .register_node(RegisterNodeRequest {
            node: Some(Node {
                uuid: "node-preflight-remote-1".to_string(),
                ip_address: "127.0.0.1".to_string(),
                port: 50052,
                http_port: http_port as i32,
                status: "online".to_string(),
                last_heartbeat: 0,
                registered_at: 0,
                metadata: HashMap::new(),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(response.success);

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Remote OpenAI",
                "provider_name": "my-company-gateway",
                "model": "gpt-4o-mini",
                "hosting": "remote",
                "api_profile": "chat_http",
                "remote": {
                    "config": {
                        "base_url": "https://api.openai.com/v1",
                        "credential_ref": "openai-prod",
                        "operations": ["chat_completions"],
                        "features": [],
                        "transports": ["http"]
                    }
                },
                "spec": {
                    "base_url": "",
                    "operations": [],
                    "features": [],
                    "transports": [],
                    "weight": 100,
                    "priority": 0
                },
                "metadata": {}
            },
            "node_uuids": ["node-preflight-remote-1"],
            "verification_policy": "single_node_strict",
            "requested_checks": ["connectivity", "auth", "model_access"]
        }))
        .await
        .json();

    assert!(body["success"].as_bool().unwrap());
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["node_uuid"], "node-preflight-remote-1");
    assert_eq!(results[0]["success"], true);
    assert_eq!(results[0]["details"]["kind"], "remote_provider");
    assert_eq!(
        results[0]["details"]["result"]["provider_name"],
        "my-company-gateway"
    );
    assert_eq!(results[0]["details"]["result"]["phase"], "model_access");
    assert_eq!(results[0]["details"]["result"]["auth_valid"], true);
    assert_eq!(results[0]["details"]["result"]["model_accessible"], true);
    let captured_requests = captured_requests.lock().unwrap();
    assert_eq!(captured_requests.len(), 1);
    assert_eq!(captured_requests[0].0, "remote");
    assert_eq!(
        captured_requests[0].1["backend"]["provider_name"],
        "my-company-gateway"
    );
    assert_eq!(
        captured_requests[0].1["backend"]["api_profile"],
        "chat_http"
    );
    assert_eq!(
        captured_requests[0].1["backend"]["base_url"],
        "https://api.openai.com/v1"
    );
    assert!(captured_requests[0].1["backend"].get("provider").is_none());
    assert!(captured_requests[0].1["backend"]
        .get("backend_kind")
        .is_none());

    spearlet_handle.abort();
    grpc_handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_surfaces_openai_auth_failure_shape() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, mut node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;
    let (spearlet_handle, http_port) =
        start_spearlet_preflight_server(remote_openai_auth_failed_payload(), None).await;

    let response = node_client
        .register_node(RegisterNodeRequest {
            node: Some(Node {
                uuid: "node-preflight-remote-failure-1".to_string(),
                ip_address: "127.0.0.1".to_string(),
                port: 50052,
                http_port: http_port as i32,
                status: "online".to_string(),
                last_heartbeat: 0,
                registered_at: 0,
                metadata: HashMap::new(),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(response.success);

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Remote OpenAI",
                "provider_name": "openai",
                "model": "gpt-4o-mini",
                "hosting": "remote",
                "api_profile": "chat_http",
                "remote": {
                    "config": {
                        "base_url": "https://api.openai.com/v1",
                        "credential_ref": "openai-prod",
                        "operations": ["chat_completions"],
                        "features": [],
                        "transports": ["http"]
                    }
                },
                "spec": {
                    "base_url": "",
                    "operations": [],
                    "features": [],
                    "transports": [],
                    "weight": 100,
                    "priority": 0
                },
                "metadata": {}
            },
            "node_uuids": ["node-preflight-remote-failure-1"],
            "verification_policy": "single_node_strict",
            "requested_checks": ["connectivity", "auth", "model_access"]
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["node_uuid"], "node-preflight-remote-failure-1");
    assert_eq!(results[0]["success"], false);
    assert_eq!(results[0]["details"]["kind"], "remote_provider");
    assert_eq!(results[0]["details"]["result"]["provider_name"], "openai");
    assert_eq!(results[0]["details"]["result"]["phase"], "auth");
    assert_eq!(
        results[0]["details"]["result"]["error_code"],
        "auth_invalid"
    );
    assert_eq!(results[0]["details"]["result"]["auth_valid"], false);

    spearlet_handle.abort();
    grpc_handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_supports_qwen_remote_provider_name() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, mut node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;
    let (spearlet_handle, http_port) =
        start_spearlet_preflight_server(remote_qwen_model_access_verified_payload(), None).await;

    let response = node_client
        .register_node(RegisterNodeRequest {
            node: Some(Node {
                uuid: "node-preflight-qwen-1".to_string(),
                ip_address: "127.0.0.1".to_string(),
                port: 50052,
                http_port: http_port as i32,
                status: "online".to_string(),
                last_heartbeat: 0,
                registered_at: 0,
                metadata: HashMap::new(),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(response.success);

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Remote Qwen",
                "provider_name": "qwen",
                "model": "qwen-max",
                "hosting": "remote",
                "api_profile": "chat_http",
                "remote": {
                    "config": {
                        "base_url": "https://dashscope.aliyuncs.com/compatible-mode/v1",
                        "credential_ref": "dashscope-prod",
                        "operations": ["chat_completions"],
                        "features": [],
                        "transports": ["http"]
                    }
                },
                "spec": {
                    "base_url": "",
                    "operations": [],
                    "features": [],
                    "transports": [],
                    "weight": 100,
                    "priority": 0
                },
                "metadata": {}
            },
            "node_uuids": ["node-preflight-qwen-1"],
            "verification_policy": "single_node_strict",
            "requested_checks": ["connectivity", "auth", "model_access"]
        }))
        .await
        .json();

    assert!(body["success"].as_bool().unwrap());
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["node_uuid"], "node-preflight-qwen-1");
    assert_eq!(results[0]["success"], true);
    assert_eq!(results[0]["details"]["kind"], "remote_provider");
    assert_eq!(results[0]["details"]["result"]["provider_name"], "qwen");
    assert_eq!(results[0]["details"]["result"]["phase"], "model_access");
    assert_eq!(results[0]["details"]["result"]["auth_valid"], true);
    assert_eq!(results[0]["details"]["result"]["model_accessible"], true);

    spearlet_handle.abort();
    grpc_handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_requires_structured_local_input_for_llamacpp() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, _node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Local llama.cpp",
                "provider_name": "llamacpp",
                "model": "qwen",
                "hosting": "local",
                "api_profile": "llamacpp",
                "spec": {
                    "base_url": "http://127.0.0.1:8080/v1",
                    "operations": ["chat_completions"],
                    "features": [],
                    "transports": ["http"],
                    "weight": 100,
                    "priority": 0
                },
                "metadata": {
                    "model_path": "/models/qwen.gguf"
                }
            },
            "node_uuids": ["node-preflight-local-required-1"]
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(body["results"].as_array().unwrap().len(), 0);
    assert_eq!(
        body["message"],
        "local.runtime and local.config are required for api_profile llamacpp"
    );

    grpc_handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_requires_structured_remote_input_for_openai() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, _node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Remote OpenAI",
                "provider_name": "openai",
                "model": "gpt-4o-mini",
                "hosting": "remote",
                "api_profile": "chat_http",
                "credential_ref": "openai-prod",
                "spec": {
                    "base_url": "https://api.openai.com/v1",
                    "operations": ["chat_completions"],
                    "features": [],
                    "transports": ["http"],
                    "weight": 100,
                    "priority": 0
                },
                "metadata": {}
            },
            "node_uuids": ["node-preflight-remote-required-1"]
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(body["results"].as_array().unwrap().len(), 0);
    assert_eq!(body["message"], "remote.config is required");

    grpc_handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_rejects_duplicate_remote_openai_sources() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, _node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Remote OpenAI",
                "provider_name": "openai",
                "model": "gpt-4o-mini",
                "hosting": "remote",
                "api_profile": "chat_http",
                "credential_ref": "legacy-openai",
                "remote": {
                    "config": {
                        "base_url": "https://api.openai.com/v1",
                        "credential_ref": "openai-prod",
                        "operations": ["chat_completions"],
                        "features": [],
                        "transports": ["http"]
                    }
                },
                "spec": {
                    "base_url": "https://legacy.example.com/v1",
                    "operations": ["chat_completions"],
                    "features": ["stream"],
                    "transports": ["http"],
                    "weight": 100,
                    "priority": 0
                },
                "metadata": {}
            },
            "node_uuids": ["node-preflight-remote-dup-1"]
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(body["results"].as_array().unwrap().len(), 0);
    assert_eq!(
        body["message"],
        "remote openai structured input cannot be combined with legacy fields: spec.base_url, credential_ref, spec.operations, spec.features, spec.transports"
    );

    grpc_handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_preflight_rejects_unsupported_profile() {
    let (grpc_handle, grpc_url) = start_sms_grpc().await;
    let (server, _node_client, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends/preflight")
        .json(&json!({
            "backend": {
                "display_name": "Custom Remote",
                "provider_name": "anthropic-compatible",
                "model": "claude-compatible",
                "hosting": "remote",
                "api_profile": "custom_http",
                "credential_ref": "custom-secret",
                "spec": {
                    "base_url": "https://custom.example.com/v1",
                    "operations": ["chat_completions"],
                    "features": ["supports_tools"],
                    "transports": ["http"],
                    "weight": 100,
                    "priority": 0
                },
                "metadata": {
                    "tenant": "lab"
                }
            },
            "node_uuids": ["node-preflight-custom-1"]
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(body["results"].as_array().unwrap().len(), 0);
    assert_eq!(body["message"], "unsupported api_profile 'custom_http'");

    grpc_handle.abort();
}
