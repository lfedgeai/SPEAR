use axum_test::TestServer;
use spear_next::proto::sms::{
    ai_backend_control_plane_service_client::AiBackendControlPlaneServiceClient,
    ai_backend_control_plane_service_server::AiBackendControlPlaneServiceServer,
    backend_registry_service_client::BackendRegistryServiceClient,
    backend_registry_service_server::BackendRegistryServiceServer,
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
            .add_service(BackendRegistryServiceServer::new(sms_service.clone()))
            .add_service(AiBackendControlPlaneServiceServer::new(sms_service.clone()))
            .add_service(spear_next::proto::sms::admin_credential_service_server::AdminCredentialServiceServer::new(sms_service))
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
        // This fixture exercises only AI APIs, with no object or task writes.
        // 此夹具仅测试 AI API，不写入对象或任务。
        object_consumer_repository: Arc::new(spear_next::sms::object_consumers::ObjectConsumerRepository::new(
            Arc::new(spear_next::storage::MemoryKvStore::new()),
        )),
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

    (server, BackendRegistryServiceClient::new(channel.clone()))
}

#[tokio::test]
async fn test_admin_ai_model_views_lists_local_and_remote_models() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let local_backend: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Local llama.cpp",
            "provider_name": "llamacpp",
            "model": "llama3",
            "hosting": "local",
            "api_profile": "llamacpp",
            "local": {
                "runtime": "llamacpp",
                "config": {
                    "model_path": "/models/llama3.gguf"
                }
            },
            "spec": {
                "base_url": "http://127.0.0.1:8080/v1",
                "operations": ["chat_completions"],
                "features": [],
                "transports": ["http"],
                "weight": 100,
                "priority": 0
            }
        }))
        .await
        .json();
    assert!(local_backend["success"].as_bool().unwrap());
    assert_eq!(local_backend["backend"]["local"]["runtime"], "llamacpp");
    assert_eq!(
        local_backend["backend"]["local"]["config"]["model_path"],
        "/models/llama3.gguf"
    );
    let local_backend_id = local_backend["backend"]["backend_id"].as_str().unwrap();

    let remote_backend: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Remote OpenAI",
            "provider_name": "openai",
            "model": "gpt-4o",
            "hosting": "remote",
            "api_profile": "chat_http",
            "remote": {
                "config": {
                    "base_url": "https://api.openai.com/v1",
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
            }
        }))
        .await
        .json();
    assert!(remote_backend["success"].as_bool().unwrap());
    assert_eq!(remote_backend["backend"]["api_profile"], "chat_http");
    assert_eq!(
        remote_backend["backend"]["remote"]["config"]["base_url"],
        "https://api.openai.com/v1"
    );
    let remote_backend_id = remote_backend["backend"]["backend_id"].as_str().unwrap();

    let local_placement: serde_json::Value = server
        .post("/admin/api/ai-backend-placements")
        .json(&serde_json::json!({
            "backend_id": local_backend_id,
            "node_uuid": "node-1"
        }))
        .await
        .json();
    assert!(local_placement["success"].as_bool().unwrap());

    let remote_placement: serde_json::Value = server
        .post("/admin/api/ai-backend-placements")
        .json(&serde_json::json!({
            "backend_id": remote_backend_id,
            "node_uuid": "node-2"
        }))
        .await
        .json();
    assert!(remote_placement["success"].as_bool().unwrap());

    let body: serde_json::Value = server.get("/admin/api/ai-model-views").await.json();
    assert!(body["success"].as_bool().unwrap());
    let views = body["views"].as_array().unwrap();
    assert!(views.iter().any(|m| m["provider_name"] == "llamacpp"
        && m["model"] == "llama3"
        && m["hosting"] == "local"));
    assert!(views.iter().any(|m| m["provider_name"] == "openai"
        && m["model"] == "gpt-4o"
        && m["hosting"] == "remote"));

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_create_normalizes_local_metadata_shape() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Local llama.cpp",
            "provider_name": "llamacpp",
            "model": "llama3",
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
                    "model_url": " https://models.example.com/llama3.gguf ",
                    "skip_download": false,
                    "download_timeout_s": 60,
                    "threads": 8
                }
            },
            "metadata": {
                "extra_key": "preserve-me"
            }
        }))
        .await
        .json();

    assert!(body["success"].as_bool().unwrap());
    assert_eq!(
        body["backend"]["metadata"]["model_url"],
        "https://models.example.com/llama3.gguf"
    );
    assert_eq!(body["backend"]["metadata"]["skip_download"], "false");
    assert_eq!(body["backend"]["metadata"]["download_timeout_s"], "60");
    assert_eq!(body["backend"]["metadata"]["threads"], "8");
    assert_eq!(body["backend"]["metadata"]["extra_key"], "preserve-me");
    assert_eq!(body["backend"]["local"]["runtime"], "llamacpp");
    assert_eq!(
        body["backend"]["local"]["config"]["model_url"],
        "https://models.example.com/llama3.gguf"
    );
    assert_eq!(body["backend"]["local"]["config"]["skip_download"], false);
    assert_eq!(body["backend"]["local"]["config"]["download_timeout_s"], 60);
    assert_eq!(body["backend"]["local"]["config"]["threads"], 8);

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_model_views_include_backend_ids_and_instances() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let backend: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Remote OpenAI",
            "provider_name": "openai",
            "model": "gpt-4o",
            "hosting": "remote",
            "api_profile": "chat_http",
            "remote": {
                "config": {
                    "base_url": "https://api.openai.com/v1",
                    "operations": ["chat_completions"],
                    "features": ["streaming"],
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
            }
        }))
        .await
        .json();
    assert!(backend["success"].as_bool().unwrap());
    let backend_id = backend["backend"]["backend_id"].as_str().unwrap();

    let placement: serde_json::Value = server
        .post("/admin/api/ai-backend-placements")
        .json(&serde_json::json!({
            "backend_id": backend_id,
            "node_uuid": "node-9",
            "weight_override": 80,
            "priority_override": 3
        }))
        .await
        .json();
    assert!(placement["success"].as_bool().unwrap());

    let body: serde_json::Value = server.get("/admin/api/ai-model-views").await.json();
    assert!(body["success"].as_bool().unwrap());
    let view = body["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["provider_name"] == "openai" && item["model"] == "gpt-4o")
        .cloned()
        .expect("view");
    assert_eq!(view["hosting"], "remote");
    assert!(view["backend_ids"]
        .as_array()
        .unwrap()
        .iter()
        .any(|id| id == backend_id));
    assert!(view["instances"]
        .as_array()
        .unwrap()
        .iter()
        .any(|instance| instance["node_uuid"] == "node-9"));

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_create_requires_structured_local_input_for_llamacpp() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Local llama.cpp",
            "provider_name": "llamacpp",
            "model": "llama3",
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
                "model_path": "/models/llama3.gguf"
            }
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(
        body["message"],
        "local.runtime and local.config are required for api_profile llamacpp"
    );

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_create_rejects_duplicate_remote_openai_sources() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Remote OpenAI",
            "provider_name": "openai",
            "model": "gpt-4o",
            "hosting": "remote",
            "api_profile": "chat_http",
            "credential_ref": "legacy-openai",
            "remote": {
                "config": {
                    "base_url": "https://api.openai.com/v1",
                    "credential_ref": "openai-prod",
                    "operations": ["chat_completions"],
                    "features": ["stream"],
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
            }
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(
        body["message"],
        "remote openai structured input cannot be combined with legacy fields: spec.base_url, credential_ref, spec.operations, spec.features, spec.transports"
    );

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_create_rejects_unsupported_profile() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let body: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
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
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(body["message"], "unsupported api_profile 'custom_http'");

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_update_requires_structured_remote_input_for_openai() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let created: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Remote OpenAI",
            "provider_name": "openai",
            "model": "gpt-4o",
            "hosting": "remote",
            "api_profile": "chat_http",
            "remote": {
                "config": {
                    "base_url": "https://api.openai.com/v1",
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
            }
        }))
        .await
        .json();
    assert!(created["success"].as_bool().unwrap());
    let backend_id = created["backend"]["backend_id"]
        .as_str()
        .expect("backend id should exist");

    let body: serde_json::Value = server
        .put(&format!("/admin/api/ai-backends/{backend_id}"))
        .json(&serde_json::json!({
            "display_name": "Remote OpenAI Updated",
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
        }))
        .await
        .json();

    assert!(!body["success"].as_bool().unwrap());
    assert_eq!(body["message"], "remote.config is required");

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_detail_returns_typed_remote_read_view() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let created: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Custom Gateway",
            "provider_name": "my-company-gateway",
            "model": "gpt-4o-mini",
            "hosting": "remote",
            "api_profile": "chat_http",
            "remote": {
                "config": {
                    "base_url": "https://api.openai.com/v1",
                    "credential_ref": "openai-prod",
                    "operations": ["chat_completions"],
                    "features": ["stream"],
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
            }
        }))
        .await
        .json();
    assert!(created["success"].as_bool().unwrap());
    let backend_id = created["backend"]["backend_id"]
        .as_str()
        .expect("backend id should exist");

    let body: serde_json::Value = server
        .get(&format!("/admin/api/ai-backends/{backend_id}"))
        .await
        .json();

    assert!(body["success"].as_bool().unwrap());
    assert!(body["found"].as_bool().unwrap());
    // Identity remains open while the profile selects the shared remote read shape.
    // 身份保持开放，profile 决定共享的远端读取形态。
    assert_eq!(body["backend"]["api_profile"], "chat_http");
    assert_eq!(body["backend"]["provider_name"], "my-company-gateway");
    assert!(body["backend"]["remote"].get("provider_name").is_none());
    assert_eq!(
        body["backend"]["remote"]["config"]["base_url"],
        "https://api.openai.com/v1"
    );
    assert_eq!(
        body["backend"]["remote"]["config"]["credential_ref"],
        "openai-prod"
    );
    assert_eq!(
        body["backend"]["remote"]["config"]["operations"],
        serde_json::json!(["chat_completions"])
    );
    assert_eq!(
        body["backend"]["remote"]["config"]["features"],
        serde_json::json!(["stream"])
    );
    assert_eq!(
        body["backend"]["remote"]["config"]["transports"],
        serde_json::json!(["http"])
    );

    handle.abort();
}

#[tokio::test]
async fn test_admin_ai_backend_list_returns_typed_local_read_view() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _backend_registry) = create_admin_test_server(&grpc_url).await;

    let created: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&serde_json::json!({
            "display_name": "Local llama.cpp",
            "provider_name": "llamacpp",
            "model": "llama3.1",
            "hosting": "local",
            "api_profile": "llamacpp",
            "local": {
                "runtime": "llamacpp",
                "config": {
                    "model_url": "https://models.example.com/llama3.1.gguf",
                    "model_path": "/models/llama3.1.gguf",
                    "skip_download": false,
                    "download_timeout_s": 90,
                    "threads": 8,
                    "ctx_size": 4096
                }
            },
            "spec": {
                "base_url": "http://127.0.0.1:8080/v1",
                "operations": ["chat_completions"],
                "features": [],
                "transports": ["http"],
                "weight": 100,
                "priority": 0
            }
        }))
        .await
        .json();
    assert!(created["success"].as_bool().unwrap());

    let body: serde_json::Value = server.get("/admin/api/ai-backends").await.json();

    assert!(body["success"].as_bool().unwrap());
    let backend = body["backends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["provider_name"] == "llamacpp" && item["model"] == "llama3.1")
        .cloned()
        .expect("local backend should appear in list");
    assert_eq!(backend["local"]["runtime"], "llamacpp");
    assert_eq!(
        backend["local"]["config"]["model_url"],
        "https://models.example.com/llama3.1.gguf"
    );
    assert_eq!(
        backend["local"]["config"]["model_path"],
        "/models/llama3.1.gguf"
    );
    assert_eq!(backend["local"]["config"]["skip_download"], false);
    assert_eq!(backend["local"]["config"]["download_timeout_s"], 90);
    assert_eq!(backend["local"]["config"]["threads"], 8);
    assert_eq!(backend["local"]["config"]["ctx_size"], 4096);

    handle.abort();
}

// Local endpoints retain open identity while unsupported lifecycle requests fail.
// 本地 endpoint 保留开放身份，不支持的生命周期请求必须失败。
#[tokio::test]
async fn test_admin_vllm_requires_an_existing_endpoint_and_preserves_identity() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _) = create_admin_test_server(&grpc_url).await;
    let mut input = serde_json::json!({
        "display_name": "My vLLM",
        "provider_name": "my-company-gateway",
        "model": "test-model",
        "hosting": "local",
        "api_profile": "vllm",
        "local": { "runtime": "vllm", "config": { "mode": "external_endpoint" } },
        "spec": {
            "base_url": "",
            "operations": ["chat_completions"],
            "transports": ["http"]
        }
    });
    let rejected: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&input)
        .await
        .json();
    assert_eq!(rejected["success"], false);
    assert!(rejected["message"]
        .as_str()
        .unwrap()
        .contains("existing endpoint"));

    input["spec"]["base_url"] = serde_json::json!("http://127.0.0.1:8000/v1");
    input["local"]["config"]["mode"] = serde_json::json!("managed");
    let rejected: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&input)
        .await
        .json();
    assert_eq!(rejected["success"], false);
    assert!(rejected["message"]
        .as_str()
        .unwrap()
        .contains("external_endpoint"));

    input["local"]["config"]["mode"] = serde_json::json!("external_endpoint");
    let created: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&input)
        .await
        .json();
    assert_eq!(created["success"], true, "{created}");
    let id = created["backend"]["backend_id"].as_str().unwrap();
    let detail: serde_json::Value = server
        .get(&format!("/admin/api/ai-backends/{id}"))
        .await
        .json();
    assert_eq!(detail["backend"]["provider_name"], "my-company-gateway");
    assert_eq!(detail["backend"]["api_profile"], "vllm");
    assert_eq!(detail["backend"]["local"]["runtime"], "vllm");
    assert_eq!(
        detail["backend"]["local"]["config"]["mode"],
        "external_endpoint"
    );
    handle.abort();
}

// Boundary failures must be explicit, not aliases, defaults or metadata panics.
// 边界错误必须显式拒绝，不能使用别名、默认回退或触发 metadata panic。
#[tokio::test]
async fn test_admin_rejects_invalid_lifecycle_metadata_and_asr_on_chat_profile() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _) = create_admin_test_server(&grpc_url).await;
    let input = serde_json::json!({
        "display_name": "Gateway",
        "provider_name": "my-company-gateway",
        "model": "test-model",
        "hosting": "remote",
        "api_profile": "chat_http",
        "remote": { "config": {
            "base_url": "https://example.com/v1",
            "operations": ["chat_completions"],
            "transports": ["http"]
        }},
        "spec": { "operations": [] }
    });
    for (field, value, message) in [
        ("hosting", serde_json::json!("elsewhere"), "hosting must be"),
        (
            "desired_state",
            serde_json::json!("unknown"),
            "desired_state must be",
        ),
        (
            "management_mode",
            serde_json::json!("remote"),
            "management_mode must be",
        ),
        (
            "metadata",
            serde_json::json!([]),
            "metadata must be a JSON object",
        ),
    ] {
        let mut invalid = input.clone();
        invalid[field] = value;
        let response: serde_json::Value = server
            .post("/admin/api/ai-backends")
            .json(&invalid)
            .await
            .json();
        assert_eq!(response["success"], false, "{field}: {response}");
        assert!(
            response["message"].as_str().unwrap().contains(message),
            "{response}"
        );
    }
    let mut invalid = input;
    invalid["remote"]["config"]["operations"] = serde_json::json!(["speech_to_text"]);
    let response: serde_json::Value = server
        .post("/admin/api/ai-backends")
        .json(&invalid)
        .await
        .json();
    assert_eq!(response["success"], false);
    assert!(response["message"].as_str().unwrap().contains("chat_http"));
    handle.abort();
}

// File transcription is valid only with an implemented speech-over-HTTP profile.
// 文件转写仅在已实现的 speech-over-HTTP profile 下合法。
#[tokio::test]
async fn test_admin_persists_file_asr_profiles_without_vendor_whitelist() {
    let (handle, grpc_url) = start_sms_grpc().await;
    let (server, _) = create_admin_test_server(&grpc_url).await;
    for profile in ["asr_openai_http", "asr_qwen_http"] {
        let mut input = serde_json::json!({
            "display_name": profile, "provider_name": "my-audio-gateway",
            "model": "custom-asr-model", "hosting": "remote", "api_profile": profile,
            "remote": {"config": {
                "base_url": "https://example.com/v1",
                "operations": ["speech_to_text"], "transports": ["http"]
            }},
            "spec": {"operations": []}
        });
        let created: serde_json::Value = server
            .post("/admin/api/ai-backends")
            .json(&input)
            .await
            .json();
        assert_eq!(created["success"], true, "{created}");
        let id = created["backend"]["backend_id"].as_str().unwrap();
        let detail: serde_json::Value = server
            .get(&format!("/admin/api/ai-backends/{id}"))
            .await
            .json();
        assert_eq!(detail["backend"]["provider_name"], "my-audio-gateway");
        assert_eq!(detail["backend"]["api_profile"], profile);
        assert_eq!(
            detail["backend"]["remote"]["config"]["operations"],
            serde_json::json!(["speech_to_text"])
        );
        input["remote"]["config"]["transports"] = serde_json::json!(["websocket"]);
        let invalid: serde_json::Value = server
            .post("/admin/api/ai-backends")
            .json(&input)
            .await
            .json();
        assert_eq!(invalid["success"], false);
        // Do not accept the removed long name as a compatibility alias.
        // 不将已移除的长名称作为兼容别名接受。
        input["remote"]["config"]["transports"] = serde_json::json!(["http"]);
        input["api_profile"] = serde_json::json!("asr_qwen_filetrans_http");
        let removed: serde_json::Value = server
            .post("/admin/api/ai-backends")
            .json(&input)
            .await
            .json();
        assert_eq!(removed["success"], false);
    }
    handle.abort();
}
