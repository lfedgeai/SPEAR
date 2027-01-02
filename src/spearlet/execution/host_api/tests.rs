use super::*;
use crate::spearlet::execution::ai::backends::{
    API_PROFILE_INTERNAL_STUB, API_PROFILE_OPENAI_CHAT_HTTP, API_PROFILE_OPENAI_REALTIME_ASR_WS,
};
use crate::spearlet::execution::ai::ir::{
    AiRequest, ChatCompletionsPayload, ChatMessage, Operation, Payload, RoutingHints,
    SpeechToTextPayload,
};
use crate::spearlet::execution::ai::streaming::StreamingPlan;
use crate::spearlet::execution::archive::{
    ArchiveAppendResult, ArchiveArtifact, ArchiveError, ArchiveLogLine, ExecutionArchiveWriter,
};
use crate::spearlet::execution::hostcall::fd_table::EP_CTL_ADD;
use crate::spearlet::execution::hostcall::types::{FdInner, PollEvents};
use crate::spearlet::execution::runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType};
use axum::{response::IntoResponse, routing::post, Json, Router};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::net::TcpListener;

#[derive(Debug, Default)]
struct RecordingArchiveWriter {
    artifacts: parking_lot::Mutex<Vec<(String, ArchiveArtifact)>>,
}

#[async_trait::async_trait]
impl ExecutionArchiveWriter for RecordingArchiveWriter {
    async fn append_logs(
        &self,
        _execution_id: &str,
        next_seq: u64,
        lines: Vec<ArchiveLogLine>,
    ) -> Result<ArchiveAppendResult, ArchiveError> {
        Ok(ArchiveAppendResult {
            acked_seq: next_seq
                .saturating_add(lines.len() as u64)
                .saturating_sub(1),
            next_seq: next_seq.saturating_add(lines.len() as u64),
            truncated: false,
            accepted: lines.len() as u64,
        })
    }

    async fn put_artifact(
        &self,
        execution_id: &str,
        artifact: ArchiveArtifact,
    ) -> Result<(), ArchiveError> {
        self.artifacts
            .lock()
            .push((execution_id.to_string(), artifact));
        Ok(())
    }

    async fn finalize(&self, _execution_id: &str) -> Result<(), ArchiveError> {
        Ok(())
    }
}

fn chat_req() -> AiRequest {
    AiRequest {
        version: 1,
        request_id: "r1".to_string(),
        operation: Operation::ChatCompletions,
        meta: HashMap::new(),
        routing: RoutingHints::default(),
        requirements: Default::default(),
        timeout_ms: None,
        payload: Payload::ChatCompletions(ChatCompletionsPayload {
            model: "gpt-test".to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: serde_json::Value::String("hi".to_string()),
                tool_call_id: None,
                tool_calls: None,
                name: None,
            }],
            tools: vec![],
            params: HashMap::new(),
        }),
        extra: HashMap::new(),
    }
}

fn stt_req() -> AiRequest {
    AiRequest {
        version: 1,
        request_id: "r1".to_string(),
        operation: Operation::SpeechToText,
        meta: HashMap::new(),
        routing: RoutingHints::default(),
        requirements: Default::default(),
        timeout_ms: None,
        payload: Payload::SpeechToText(SpeechToTextPayload {
            model: Some("gpt-test".to_string()),
            audio: None,
            sample_rate: None,
        }),
        extra: HashMap::new(),
    }
}

fn artifacts_with_path<'a>(
    artifacts: &'a [(String, ArchiveArtifact)],
    path: &str,
) -> Vec<&'a ArchiveArtifact> {
    artifacts
        .iter()
        .filter_map(|(_, artifact)| (artifact.path == path).then_some(artifact))
        .collect()
}

fn last_artifact_with_path<'a>(
    artifacts: &'a [(String, ArchiveArtifact)],
    path: &str,
) -> Option<&'a ArchiveArtifact> {
    artifacts
        .iter()
        .rev()
        .find_map(|(_, artifact)| (artifact.path == path).then_some(artifact))
}

#[test]
fn test_cchat_send_pipeline_stub_backend() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai.enable_stub_backend = true;
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "stub".to_string(),
            api_profile: API_PROFILE_INTERNAL_STUB.to_string(),
            base_url: String::new(),
            hosting: Some("local".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("internal".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![
                "supports_tools".to_string(),
                "supports_json_schema".to_string(),
                "supports_stream".to_string(),
            ],
            transports: vec!["memory".to_string()],
        });

    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.cchat_create();
    assert!(fd > 0);
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "sum 7 35".to_string()),
        0
    );
    assert_eq!(
        api.cchat_ctl_set_param(
            fd,
            "model".to_string(),
            serde_json::Value::String("gpt-test".to_string()),
        ),
        0
    );
    let resp_fd = api.cchat_send(fd, 0).unwrap();
    let bytes = api.cchat_recv(resp_fd).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let content = v["choices"][0]["message"]["content"].as_str().unwrap_or("");
    assert!(content.contains("sum 7 35"));
    assert_eq!(v["_spear"]["backend"], "stub");
    assert_eq!(v["_spear"]["model"], "gpt-test");
    assert_eq!(v["_backend"]["backend_name"], "stub");
    assert_eq!(v["_backend"]["provider_name"], "internal");
    assert_eq!(v["_backend"]["api_profile"], "stub");
    assert!(v["_backend"].get("provider").is_none());
    assert!(v["_backend"].get("adapter_kind").is_none());
}

async fn start_mock_openai_chat_completion() -> String {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async move {
            (
                axum::http::StatusCode::OK,
                Json(json!({
                    "id": "chatcmpl_mock",
                    "object": "chat.completion",
                    "model": "gpt-response",
                    "choices": [{
                        "index": 0,
                        "message": {
                            "role": "assistant",
                            "content": "mock response"
                        },
                        "finish_reason": "stop"
                    }]
                })),
            )
                .into_response()
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().expect("mock addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock");
    });
    format!("http://{}", addr)
}

async fn start_mock_openai_chat_error() -> String {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async move {
            (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({
                    "error": {
                        "type": "upstream",
                        "code": "bad_gateway",
                        "message": "backend exploded"
                    }
                })),
            )
                .into_response()
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock error");
    let addr = listener.local_addr().expect("mock error addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock error");
    });
    format!("http://{}", addr)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cchat_send_attaches_backend_metadata_from_real_backend_response() {
    let base_url = start_mock_openai_chat_completion().await;
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "openai-prod".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            base_url: base_url.clone(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("openai".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
        });

    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.cchat_create();
    assert!(fd > 0);
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "hello".to_string()),
        0
    );
    assert_eq!(
        api.cchat_ctl_set_param(
            fd,
            "model".to_string(),
            serde_json::Value::String("gpt-request".to_string()),
        ),
        0
    );

    let resp_fd = api.cchat_send(fd, 0).expect("send response fd");
    let bytes = api.cchat_recv(resp_fd).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("parse cchat response");

    assert_eq!(value["_spear"]["backend"], "openai-prod");
    assert_eq!(value["_spear"]["model"], "gpt-response");
    assert_eq!(value["_backend"]["backend_name"], "openai-prod");
    assert_eq!(value["_backend"]["provider_name"], "openai");
    assert_eq!(
        value["_backend"]["api_profile"],
        API_PROFILE_OPENAI_CHAT_HTTP
    );
    assert_eq!(value["_backend"]["model"], "gpt-response");
    assert_eq!(value["_backend"]["endpoint"], base_url);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cchat_send_persists_transport_capture_artifacts_for_chat_http_backend() {
    let base_url = start_mock_openai_chat_completion().await;
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "openai-prod".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            base_url,
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("openai".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
        });
    let writer = Arc::new(RecordingArchiveWriter::default());
    let mut api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
    .with_archive_writer(writer.clone())
    .with_instance_id("inst-transport".to_string());
    api.set_execution_id(Some("exec-cchat-transport".to_string()));

    let fd = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "hello transport".to_string()),
        0
    );
    assert_eq!(
        api.cchat_ctl_set_param(
            fd,
            "model".to_string(),
            serde_json::Value::String("gpt-request".to_string()),
        ),
        0
    );
    let response = api.cchat_send(fd, 0).expect("cchat_send");
    // Response readiness includes completion of capture persistence.
    // 响应就绪也表示调用归档持久化已完成。
    api.cchat_recv(response).expect("completed response");

    let artifacts = writer.artifacts.lock().clone();
    assert!(artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/semantic.json")));
    assert!(artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/transport.json")));
    assert!(artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/request.json")));
    assert!(artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/response.json")));
    // Stored transport metadata uses the same contract as guest-visible responses.
    // 持久化的 transport 元数据与 guest 可见响应使用相同契约。
    let transport = last_artifact_with_path(&artifacts, "backend_calls/capture-1/transport.json")
        .expect("transport capture");
    let transport: serde_json::Value = serde_json::from_slice(&transport.body).unwrap();
    assert_eq!(transport["backend"]["provider_name"], "openai");
    assert_eq!(transport["backend"]["api_profile"], "chat_http");
    assert!(transport["backend"].get("provider").is_none());
    assert!(transport["backend"].get("adapter_kind").is_none());
    assert!(last_artifact_with_path(&artifacts, "backend_calls/manifest.json").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cchat_send_persists_error_capture_artifacts_for_failed_chat_http_backend() {
    let base_url = start_mock_openai_chat_error().await;
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "openai-prod".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            base_url,
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("openai".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
        });
    let writer = Arc::new(RecordingArchiveWriter::default());
    let mut api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
    .with_archive_writer(writer.clone())
    .with_instance_id("inst-error".to_string());
    api.set_execution_id(Some("exec-cchat-error".to_string()));

    let fd = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "hello error".to_string()),
        0
    );
    assert_eq!(
        api.cchat_ctl_set_param(
            fd,
            "model".to_string(),
            serde_json::Value::String("gpt-request".to_string()),
        ),
        0
    );
    let resp_fd = api.cchat_send(fd, 0).expect("cchat_send");
    let bytes = api.cchat_recv(resp_fd).expect("cchat_recv");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("error response");
    assert!(value["error"]["message"]
        .as_str()
        .expect("error message")
        .contains("backend exploded"));

    let artifacts = writer.artifacts.lock().clone();
    assert!(artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/transport.json")));
    assert!(artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/response.json")));
    assert!(artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/error.json")));
    assert!(!artifacts
        .iter()
        .any(|(_, artifact)| artifact.path.ends_with("/semantic.json")));
    for path in ["transport.json", "error.json"] {
        let artifact =
            last_artifact_with_path(&artifacts, &format!("backend_calls/capture-1/{path}"))
                .expect("failure capture");
        let value: serde_json::Value = serde_json::from_slice(&artifact.body).unwrap();
        assert_eq!(value["backend"]["provider_name"], "openai");
        assert_eq!(value["backend"]["api_profile"], "chat_http");
        assert!(value["backend"].get("provider").is_none());
        assert!(value["backend"].get("adapter_kind").is_none());
    }
    let errors = artifacts_with_path(&artifacts, "backend_calls/capture-1/error.json");
    assert_eq!(errors.len(), 1, "adapter errors must not be overwritten");
    let error: serde_json::Value = serde_json::from_slice(&errors[0].body).unwrap();
    assert_eq!(error["error"]["code"], "upstream_error");
    assert_eq!(error["error"]["retryable"], true);
}

#[test]
fn test_cchat_send_persists_semantic_artifact() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai.enable_stub_backend = true;
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "stub".to_string(),
            api_profile: API_PROFILE_INTERNAL_STUB.to_string(),
            base_url: String::new(),
            hosting: Some("local".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("internal".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec!["supports_tools".to_string()],
            transports: vec!["memory".to_string()],
        });
    let writer = Arc::new(RecordingArchiveWriter::default());
    let mut api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
    .with_archive_writer(writer.clone())
    .with_instance_id("inst-1".to_string());
    api.set_execution_id(Some("exec-cchat-1".to_string()));

    let fd = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "hello".to_string()),
        0
    );
    let response = api.cchat_send(fd, 0).expect("cchat_send");
    api.cchat_recv(response).expect("completed response");

    let artifacts = writer.artifacts.lock().clone();
    let semantic = artifacts_with_path(&artifacts, "backend_calls/capture-1/semantic.json");
    assert_eq!(semantic.len(), 1);
    assert_eq!(artifacts[0].0, "exec-cchat-1");
    assert_eq!(
        semantic[0].metadata.get("layer").map(String::as_str),
        Some("semantic")
    );
    assert_eq!(
        semantic[0].metadata.get("mode").map(String::as_str),
        Some("single")
    );
    assert_eq!(
        semantic[0]
            .metadata
            .get("capture_index")
            .map(String::as_str),
        Some("1")
    );
    assert!(semantic[0].metadata.contains_key("captured_at_ms"));
    let value: serde_json::Value =
        serde_json::from_slice(&semantic[0].body).expect("artifact json");
    assert_eq!(value["capture"]["mode"], "single");
    assert_eq!(value["capture"]["capture_index"], "1");
    assert!(value["capture"]["captured_at_ms"].as_str().is_some());
    assert_eq!(value["response"]["backend"], "stub");
    assert_eq!(
        value["response"]["backend_meta"]["provider_name"],
        "internal"
    );
    assert_eq!(value["response"]["backend_meta"]["api_profile"], "stub");
    assert!(last_artifact_with_path(&artifacts, "backend_calls/manifest.json").is_none());
}

#[test]
fn test_cchat_send_auto_tool_call_loop_stub_backend() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai.enable_stub_backend = true;
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "stub".to_string(),
            api_profile: API_PROFILE_INTERNAL_STUB.to_string(),
            base_url: String::new(),
            hosting: Some("local".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("internal".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![
                "supports_tools".to_string(),
                "supports_json_schema".to_string(),
                "supports_stream".to_string(),
            ],
            transports: vec!["memory".to_string()],
        });

    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.cchat_create();
    assert!(fd > 0);
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "sum 7 35".to_string()),
        0
    );

    let tool_schema = serde_json::json!({
        "type": "function",
        "function": {"name": "sum", "parameters": {"type": "object"}}
    })
    .to_string();

    assert_eq!(api.cchat_write_fn(fd, 123, tool_schema), 0);
    let mut called: u32 = 0;
    let resp_fd = api
        .cchat_send_with_tools(fd, 2, |off, args| {
            called += 1;
            assert_eq!(off, 123);
            assert_eq!(args, r#"{"a":7,"b":35}"#);
            Ok("tool_ok".to_string())
        })
        .unwrap();
    assert_eq!(called, 1);

    let bytes = api.cchat_recv(resp_fd).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let content = v["choices"][0]["message"]["content"].as_str().unwrap_or("");
    assert!(content.contains("after tool"));
}

#[test]
fn test_cchat_send_with_tools_persists_semantic_artifact_per_iteration() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai.enable_stub_backend = true;
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "stub".to_string(),
            api_profile: API_PROFILE_INTERNAL_STUB.to_string(),
            base_url: String::new(),
            hosting: Some("local".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("internal".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![
                "supports_tools".to_string(),
                "supports_json_schema".to_string(),
                "supports_stream".to_string(),
            ],
            transports: vec!["memory".to_string()],
        });
    let writer = Arc::new(RecordingArchiveWriter::default());
    let mut api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
    .with_archive_writer(writer.clone())
    .with_instance_id("inst-1".to_string());
    api.set_execution_id(Some("exec-cchat-2".to_string()));

    let fd = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "sum 7 35".to_string()),
        0
    );
    assert_eq!(
        api.cchat_write_fn(
            fd,
            123,
            serde_json::json!({
                "type": "function",
                "function": {"name": "sum", "parameters": {"type": "object"}}
            })
            .to_string(),
        ),
        0
    );

    let _ = api
        .cchat_send_with_tools(fd, 2, |_off, _args| Ok("tool_ok".to_string()))
        .expect("cchat_send_with_tools");

    let artifacts = writer.artifacts.lock().clone();
    let semantic = artifacts
        .iter()
        .filter(|(_, artifact)| artifact.path.ends_with("/semantic.json"))
        .collect::<Vec<_>>();
    assert!(semantic.len() >= 2);
    assert_eq!(artifacts[0].0, "exec-cchat-2");
    assert_eq!(semantic[0].1.path, "backend_calls/capture-1/semantic.json");
    assert_eq!(semantic[1].1.path, "backend_calls/capture-2/semantic.json");
    assert_eq!(
        semantic[0]
            .1
            .metadata
            .get("capture_index")
            .map(String::as_str),
        Some("1")
    );
    assert_eq!(
        semantic[1]
            .1
            .metadata
            .get("capture_index")
            .map(String::as_str),
        Some("2")
    );
    assert!(semantic[0].1.metadata.contains_key("captured_at_ms"));
    assert!(semantic[1].1.metadata.contains_key("captured_at_ms"));
}

#[test]
fn test_cchat_send_allocates_monotonic_capture_paths_across_repeated_calls() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai.enable_stub_backend = true;
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "stub".to_string(),
            api_profile: API_PROFILE_INTERNAL_STUB.to_string(),
            base_url: String::new(),
            hosting: Some("local".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("internal".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec!["supports_tools".to_string()],
            transports: vec!["memory".to_string()],
        });
    let writer = Arc::new(RecordingArchiveWriter::default());
    let mut api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
    .with_archive_writer(writer.clone())
    .with_instance_id("inst-1".to_string());
    api.set_execution_id(Some("exec-cchat-3".to_string()));

    let fd1 = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(fd1, "user".to_string(), "hello one".to_string()),
        0
    );
    let first = api.cchat_send(fd1, 0).expect("first cchat_send");
    api.cchat_recv(first).expect("first completed response");

    let fd2 = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(fd2, "user".to_string(), "hello two".to_string()),
        0
    );
    let second = api.cchat_send(fd2, 0).expect("second cchat_send");
    api.cchat_recv(second).expect("second completed response");

    let artifacts = writer.artifacts.lock().clone();
    let semantic = artifacts
        .iter()
        .filter(|(_, artifact)| artifact.path.ends_with("/semantic.json"))
        .collect::<Vec<_>>();
    assert_eq!(semantic.len(), 2);
    assert_eq!(semantic[0].1.path, "backend_calls/capture-1/semantic.json");
    assert_eq!(semantic[1].1.path, "backend_calls/capture-2/semantic.json");
    assert_eq!(
        semantic[1]
            .1
            .metadata
            .get("capture_index")
            .map(String::as_str),
        Some("2")
    );
}

#[test]
fn test_configured_openai_backend_missing_key_is_filtered() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_default".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "openai-us".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_default".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
        });

    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(fd, "user".to_string(), "hello".to_string()),
        0
    );
    let resp_fd = api.cchat_send(fd, 0).unwrap();
    let bytes = api.cchat_recv(resp_fd).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(v.get("choices").is_none());
    assert!(v.get("error").is_some());
}

#[test]
fn test_registry_credential_ref_missing_env_keeps_backend_registered() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_chat".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_CHAT_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "openai-chat".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_chat".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
        });

    let runtime_config = RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    };

    let (reg, _policy) =
        crate::spearlet::execution::ai::router::builder::build_registry_from_runtime_config(
            &runtime_config,
        );
    let candidates = reg.candidates(&chat_req());
    assert_eq!(candidates.len(), 1);
}

#[test]
fn test_registry_credential_ref_with_env_registers_backend() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_chat".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_CHAT_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "openai-chat".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_chat".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
        });

    let mut env = HashMap::new();
    env.insert("OPENAI_CHAT_API_KEY".to_string(), "dummy".to_string());
    let runtime_config = RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: env,
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    };

    let (reg, _policy) =
        crate::spearlet::execution::ai::router::builder::build_registry_from_runtime_config(
            &runtime_config,
        );
    let candidates = reg.candidates(&chat_req());
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].spec.name, "openai-chat");
}

#[test]
fn test_registry_chat_http_profile_registers_custom_backend() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_chat".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_CHAT_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "openai-chat".to_string(),
            api_profile: API_PROFILE_OPENAI_CHAT_HTTP.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_chat".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![],
            transports: vec!["http".to_string()],
        });

    let mut env = HashMap::new();
    env.insert("OPENAI_CHAT_API_KEY".to_string(), "dummy".to_string());
    let runtime_config = RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: env,
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    };

    let (reg, _policy) =
        crate::spearlet::execution::ai::router::builder::build_registry_from_runtime_config(
            &runtime_config,
        );
    let candidates = reg.candidates(&chat_req());
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].spec.name, "openai-chat");
}

#[test]
fn test_realtime_ws_plan_uses_resolved_env_template() {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_realtime".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_REALTIME_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "rt-ws".to_string(),
            api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_realtime".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["speech_to_text".to_string()],
            features: vec![],
            transports: vec!["websocket".to_string()],
        });

    let mut env = HashMap::new();
    env.insert("OPENAI_REALTIME_API_KEY".to_string(), "dummy".to_string());
    let runtime_config = RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: env,
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    };

    let (reg, _policy) =
        crate::spearlet::execution::ai::router::builder::build_registry_from_runtime_config(
            &runtime_config,
        );
    let candidates = reg.candidates(&stt_req());
    assert_eq!(candidates.len(), 1);
    let plan = candidates[0].adapter.streaming_plan(&stt_req()).unwrap();
    let StreamingPlan::Websocket(ws) = plan;
    let auth = ws
        .websocket
        .headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    assert_eq!(auth, "Bearer dummy");
}

#[test]
fn test_cchat_response_fd_is_epollin() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let sess_fd = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(sess_fd, "user".to_string(), "hello".to_string()),
        0
    );
    let resp_fd = api.cchat_send(sess_fd, 0).unwrap();

    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, resp_fd, PollEvents::IN.bits() as i32),
        0
    );
    let ready = api.spear_ep_wait_ready(epfd, 5000).unwrap();
    assert!(ready
        .iter()
        .any(|(fd, ev)| *fd == resp_fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));
}

#[test]
fn test_close_makes_epollhup() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let sess_fd = api.cchat_create();
    assert_eq!(
        api.cchat_write_msg(sess_fd, "user".to_string(), "hello".to_string()),
        0
    );
    let resp_fd = api.cchat_send(sess_fd, 0).unwrap();
    assert_eq!(
        api.spear_ep_ctl(
            epfd,
            EP_CTL_ADD,
            resp_fd,
            PollEvents::IN.or(PollEvents::HUP).bits() as i32
        ),
        0
    );

    assert_eq!(api.cchat_close(resp_fd), 0);
    let ready = api.spear_ep_wait_ready(epfd, 0).unwrap();
    assert!(ready
        .iter()
        .any(|(fd, ev)| *fd == resp_fd && ((*ev as u32) & PollEvents::HUP.bits()) != 0));
}

#[test]
fn test_rtasr_write_backpressure_and_epollout() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let fd = api.rtasr_create();

    let cfg =
        serde_json::to_vec(&serde_json::json!({"key":"max_send_queue_bytes","value":16})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&cfg)).unwrap();

    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, fd, PollEvents::OUT.bits() as i32),
        0
    );
    let ready = api.spear_ep_wait_ready(epfd, 0).unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::OUT.bits()) != 0));

    let bytes = vec![1u8; 16];
    assert_eq!(api.rtasr_write(fd, &bytes), 16);
    let ready2 = api.spear_ep_wait_ready(epfd, 0).unwrap();
    assert!(ready2.is_empty());

    let one = vec![2u8; 1];
    assert_eq!(api.rtasr_write(fd, &one), -super::errno::EAGAIN);
}

#[tokio::test]
async fn test_rtasr_read_epollin_and_eagain() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let fd = api.rtasr_create();
    assert_eq!(
        api.spear_ep_ctl(
            epfd,
            EP_CTL_ADD,
            fd,
            PollEvents::IN
                .or(PollEvents::ERR)
                .or(PollEvents::HUP)
                .bits() as i32
        ),
        0
    );

    let cfg = serde_json::to_vec(&serde_json::json!({"key":"stub_event_interval_ms","value":20}))
        .unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&cfg)).unwrap();
    let _ = api.rtasr_ctl(fd, 2, None).unwrap();

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 500))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    let mut got_one = false;
    for _ in 0..20 {
        match api.rtasr_read(fd) {
            Ok(bytes) => {
                got_one = true;
                let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert!(v.get("type").is_some());
            }
            Err(e) => {
                assert_eq!(e, -super::errno::EAGAIN);
                break;
            }
        }
    }
    assert!(got_one);
}

#[test]
fn test_rtasr_connect_rejects_unknown_transport_instead_of_falling_back_to_stub() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.rtasr_create();
    let transport =
        serde_json::to_vec(&serde_json::json!({"key":"transport","value":"mystery"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&transport)).unwrap();

    assert_eq!(api.rtasr_ctl(fd, 2, None), Err(-super::errno::EINVAL));
}

#[tokio::test]
async fn test_rtasr_websocket_transport_receives_events() {
    use futures::{SinkExt, StreamExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut w, mut r) = ws.split();
        let _ = r.next().await;
        let msg = serde_json::json!({
            "type": "conversation.item.input_audio_transcription.delta",
            "delta": "hello",
        });
        w.send(tokio_tungstenite::tungstenite::Message::Text(
            serde_json::to_string(&msg).unwrap(),
        ))
        .await
        .unwrap();
    });

    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_realtime".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_REALTIME_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "rt-ws".to_string(),
            api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_realtime".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["speech_to_text".to_string()],
            features: vec![],
            transports: vec!["websocket".to_string()],
        });

    let mut env = HashMap::new();
    env.insert("OPENAI_REALTIME_API_KEY".to_string(), "dummy".to_string());
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: env,
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let fd = api.rtasr_create();
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, fd, PollEvents::IN.bits() as i32),
        0
    );

    let ws_url = format!("ws://{}/v1/realtime?intent=transcription", addr);

    let p1 =
        serde_json::to_vec(&serde_json::json!({"key":"transport","value":"websocket"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p1)).unwrap();
    let p2 = serde_json::to_vec(&serde_json::json!({"key":"backend","value":"rt-ws"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p2)).unwrap();
    let p3 = serde_json::to_vec(&serde_json::json!({"key":"ws_url","value":ws_url})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p3)).unwrap();
    let p4 =
        serde_json::to_vec(&serde_json::json!({"key":"client_secret","value":"dummy"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p4)).unwrap();

    let _ = api.rtasr_ctl(fd, 2, None).unwrap();
    assert_eq!(api.rtasr_write(fd, b"abc"), 3);

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 500))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    let bytes = api.rtasr_read(fd).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        v.get("type").and_then(|x| x.as_str()).unwrap_or(""),
        "conversation.item.input_audio_transcription.delta"
    );

    server.await.unwrap();
}

#[tokio::test]
async fn test_rtasr_websocket_transport_transitions_to_connected_after_session_ack() {
    use futures::{SinkExt, StreamExt};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let (configured_tx, configured_rx) = oneshot::channel::<()>();
    let (ack_tx, ack_rx) = oneshot::channel::<()>();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut w, mut r) = ws.split();
        let _ = r.next().await;
        configured_tx.send(()).unwrap();
        ack_rx.await.unwrap();
        let msg = serde_json::json!({
            "type": "transcription_session.updated",
        });
        w.send(tokio_tungstenite::tungstenite::Message::Text(
            serde_json::to_string(&msg).unwrap(),
        ))
        .await
        .unwrap();
        let _ = shutdown_rx.await;
    });

    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_realtime".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_REALTIME_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "rt-ws".to_string(),
            api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_realtime".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["speech_to_text".to_string()],
            features: vec![],
            transports: vec!["websocket".to_string()],
        });

    let mut env = HashMap::new();
    env.insert("OPENAI_REALTIME_API_KEY".to_string(), "dummy".to_string());
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: env,
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.rtasr_create();
    let p1 =
        serde_json::to_vec(&serde_json::json!({"key":"transport","value":"websocket"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p1)).unwrap();
    let p2 = serde_json::to_vec(&serde_json::json!({"key":"backend","value":"rt-ws"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p2)).unwrap();
    let p3 = serde_json::to_vec(
        &serde_json::json!({"key":"ws_url","value":format!("ws://{}/v1/realtime?intent=transcription", addr)}),
    )
    .unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p3)).unwrap();
    let p4 =
        serde_json::to_vec(&serde_json::json!({"key":"client_secret","value":"dummy"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p4)).unwrap();

    let _ = api.rtasr_ctl(fd, 2, None).unwrap();

    // A completed handshake must not advertise an accepted model session yet.
    // 已完成握手不能提前宣称模型会话已被接受。
    configured_rx.await.unwrap();
    let connecting = api.rtasr_ctl(fd, 3, None).unwrap().unwrap();
    let connecting_status: serde_json::Value = serde_json::from_slice(&connecting).unwrap();
    assert_eq!(
        connecting_status.get("state").and_then(|x| x.as_str()),
        Some("Connecting"),
        "unexpected connecting status: {}",
        connecting_status
    );

    api.rtasr_ctl(fd, 2, None).unwrap();
    ack_tx.send(()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        loop {
            let bytes = api.rtasr_ctl(fd, 3, None).unwrap().unwrap();
            let status: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            if status["state"] == "Connected" {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let connected = api.rtasr_ctl(fd, 3, None).unwrap().unwrap();
    let connected_status: serde_json::Value = serde_json::from_slice(&connected).unwrap();
    assert_eq!(
        connected_status.get("state").and_then(|x| x.as_str()),
        Some("Connected"),
        "unexpected connected status: {}",
        connected_status
    );

    let _ = shutdown_tx.send(());
    server.await.unwrap();
    api.shutdown().await;
}

#[test]
fn test_rtasr_autoflush_set_and_get() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.rtasr_create();
    let cfg = serde_json::json!({
        "strategy": "client_commit",
        "flush_on_close": false,
        "client_commit": {
            "max_buffer_bytes": 123,
            "min_flush_gap_ms": 7,
        }
    });
    let bytes = serde_json::to_vec(&cfg).unwrap();
    api.rtasr_ctl(fd, 7, Some(&bytes)).unwrap();
    let got = api.rtasr_ctl(fd, 8, None).unwrap().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&got).unwrap();
    assert_eq!(
        v.get("strategy").and_then(|x| x.as_str()),
        Some("client_commit")
    );
    assert_eq!(
        v.get("client_commit")
            .and_then(|x| x.get("max_buffer_bytes"))
            .and_then(|x| x.as_u64()),
        Some(123)
    );
    assert_eq!(
        v.get("client_commit")
            .and_then(|x| x.get("min_flush_gap_ms"))
            .and_then(|x| x.as_u64()),
        Some(7)
    );
}

#[test]
fn test_rtasr_autoflush_legacy_payload_is_accepted() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.rtasr_create();
    let cfg = serde_json::json!({
        "enabled": true,
        "mode": "bytes",
        "max_buffer_bytes": 123,
        "min_flush_gap_ms": 7,
        "flush_on_close": false,
    });
    let bytes = serde_json::to_vec(&cfg).unwrap();
    api.rtasr_ctl(fd, 7, Some(&bytes)).unwrap();
    let got = api.rtasr_ctl(fd, 8, None).unwrap().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&got).unwrap();
    assert_eq!(
        v.get("strategy").and_then(|x| x.as_str()),
        Some("client_commit")
    );
    assert_eq!(
        v.get("client_commit")
            .and_then(|x| x.get("max_buffer_bytes"))
            .and_then(|x| x.as_u64()),
        Some(123)
    );
}

#[test]
fn test_rtasr_default_segmentation_is_server_vad() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let fd = api.rtasr_create();
    let got = api.rtasr_ctl(fd, 8, None).unwrap().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&got).unwrap();
    assert_eq!(
        v.get("strategy").and_then(|x| x.as_str()),
        Some("server_vad")
    );
    assert_eq!(
        v.get("vad")
            .and_then(|x| x.get("silence_ms"))
            .and_then(|x| x.as_u64()),
        Some(500)
    );
}

#[tokio::test]
async fn test_rtasr_websocket_flush_sends_commit() {
    use futures::{SinkExt, StreamExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel::<bool>();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut w, mut r) = ws.split();

        let mut commit_seen = false;
        while let Some(msg) = r.next().await {
            let msg = msg.unwrap();
            let s = match msg {
                tokio_tungstenite::tungstenite::Message::Text(s) => s,
                tokio_tungstenite::tungstenite::Message::Binary(b) => {
                    String::from_utf8_lossy(&b).to_string()
                }
                _ => continue,
            };
            let v: serde_json::Value = serde_json::from_str(&s).unwrap_or_default();
            let t = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
            if t == "session.update" || t == "transcription_session.update" {
                // Mirror the provider's configuration acknowledgement before audio writes.
                // 在音频写入之前模拟厂商的配置确认。
                w.send(tokio_tungstenite::tungstenite::Message::Text(
                    r#"{"type":"transcription_session.updated"}"#.into(),
                ))
                .await
                .unwrap();
            }
            if t == "input_audio_buffer.commit" {
                commit_seen = true;
                break;
            }
        }

        if commit_seen {
            let msg = serde_json::json!({
                "type": "conversation.item.input_audio_transcription.delta",
                "delta": "hello",
            });
            let _ = w
                .send(tokio_tungstenite::tungstenite::Message::Text(
                    serde_json::to_string(&msg).unwrap(),
                ))
                .await;
        }

        let _ = tx.send(commit_seen);
    });

    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_realtime".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_REALTIME_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "rt-ws".to_string(),
            api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_realtime".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["speech_to_text".to_string()],
            features: vec![],
            transports: vec!["websocket".to_string()],
        });

    let mut env = HashMap::new();
    env.insert("OPENAI_REALTIME_API_KEY".to_string(), "dummy".to_string());
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: env,
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let fd = api.rtasr_create();
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, fd, PollEvents::IN.bits() as i32),
        0
    );

    let ws_url = format!("ws://{}/v1/realtime?model=gpt-realtime", addr);
    let p1 =
        serde_json::to_vec(&serde_json::json!({"key":"transport","value":"websocket"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p1)).unwrap();
    let p2 = serde_json::to_vec(&serde_json::json!({"key":"backend","value":"rt-ws"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p2)).unwrap();
    let p3 = serde_json::to_vec(&serde_json::json!({"key":"ws_url","value":ws_url})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p3)).unwrap();
    let p4 =
        serde_json::to_vec(&serde_json::json!({"key":"client_secret","value":"dummy"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p4)).unwrap();

    let _ = api.rtasr_ctl(fd, 2, None).unwrap();
    assert_eq!(api.rtasr_write(fd, b"abc"), 3);
    let _ = api.rtasr_ctl(fd, 5, None).unwrap();

    for expected in [
        "transcription_session.updated",
        "conversation.item.input_audio_transcription.delta",
    ] {
        let api2 = api.clone();
        let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 1000))
            .await
            .unwrap()
            .unwrap();
        assert!(ready
            .iter()
            .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

        let bytes = api.rtasr_read(fd).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            v.get("type").and_then(|x| x.as_str()).unwrap_or(""),
            expected
        );
    }

    assert!(rx.await.unwrap());
    server.await.unwrap();
}

#[tokio::test]
async fn test_rtasr_websocket_autoflush_bytes_sends_commit() {
    use futures::{SinkExt, StreamExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel::<serde_json::Value>();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut w, mut r) = ws.split();

        let first = r.next().await.unwrap().unwrap();
        let s = match first {
            tokio_tungstenite::tungstenite::Message::Text(s) => s,
            tokio_tungstenite::tungstenite::Message::Binary(b) => {
                String::from_utf8_lossy(&b).to_string()
            }
            _ => "{}".to_string(),
        };
        let v: serde_json::Value = serde_json::from_str(&s).unwrap_or_default();

        let msg = serde_json::json!({
            "type": "conversation.item.input_audio_transcription.delta",
            "delta": "hello",
        });
        let _ = w
            .send(tokio_tungstenite::tungstenite::Message::Text(
                serde_json::to_string(&msg).unwrap(),
            ))
            .await;

        let _ = tx.send(v);
    });

    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai
        .credentials
        .push(crate::spearlet::config::AiCredentialConfig {
            name: "openai_realtime".to_string(),
            kind: "env".to_string(),
            api_key_env: "OPENAI_REALTIME_API_KEY".to_string(),
        });
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "rt-ws".to_string(),
            api_profile: API_PROFILE_OPENAI_REALTIME_ASR_WS.to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            hosting: Some("remote".to_string()),
            model: None,
            credential_ref: Some("openai_realtime".to_string()),
            provider_name: Some("test-gateway".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["speech_to_text".to_string()],
            features: vec![],
            transports: vec!["websocket".to_string()],
        });

    let mut env = HashMap::new();
    env.insert("OPENAI_REALTIME_API_KEY".to_string(), "dummy".to_string());
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: env,
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let fd = api.rtasr_create();
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, fd, PollEvents::IN.bits() as i32),
        0
    );

    let autoflush = serde_json::json!({
        "strategy": "server_vad",
        "vad": {
            "silence_ms": 321
        }
    });
    let autoflush_bytes = serde_json::to_vec(&autoflush).unwrap();
    api.rtasr_ctl(fd, 7, Some(&autoflush_bytes)).unwrap();

    let ws_url = format!("ws://{}/v1/realtime?model=gpt-realtime", addr);
    let p1 =
        serde_json::to_vec(&serde_json::json!({"key":"transport","value":"websocket"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p1)).unwrap();
    let p2 = serde_json::to_vec(&serde_json::json!({"key":"backend","value":"rt-ws"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p2)).unwrap();
    let p3 = serde_json::to_vec(&serde_json::json!({"key":"ws_url","value":ws_url})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p3)).unwrap();
    let p4 =
        serde_json::to_vec(&serde_json::json!({"key":"client_secret","value":"dummy"})).unwrap();
    let _ = api.rtasr_ctl(fd, 1, Some(&p4)).unwrap();

    let _ = api.rtasr_ctl(fd, 2, None).unwrap();
    assert_eq!(api.rtasr_write(fd, b"abc"), 3);

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 1000))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    let bytes = api.rtasr_read(fd).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        v.get("type").and_then(|x| x.as_str()).unwrap_or(""),
        "conversation.item.input_audio_transcription.delta"
    );

    let first = rx.await.unwrap();
    assert_eq!(
        first.get("type").and_then(|x| x.as_str()),
        Some("session.update")
    );
    let turn = first
        .get("session")
        .and_then(|x| {
            x.get("audio")
                .and_then(|a| a.get("input"))
                .and_then(|i| i.get("turn_detection"))
                .or_else(|| x.get("turn_detection"))
        })
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    assert_eq!(
        turn.get("type").and_then(|x| x.as_str()),
        Some("server_vad")
    );
    assert_eq!(
        turn.get("silence_duration_ms").and_then(|x| x.as_u64()),
        Some(321)
    );
    server.await.unwrap();
}

#[tokio::test]
async fn test_mic_read_epollin_and_close_hup() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let mic_fd = api.mic_create();
    assert_eq!(
        api.spear_ep_ctl(
            epfd,
            EP_CTL_ADD,
            mic_fd,
            PollEvents::IN
                .or(PollEvents::HUP)
                .or(PollEvents::ERR)
                .bits() as i32
        ),
        0
    );

    let mic_cfg = serde_json::to_vec(&serde_json::json!({
        "sample_rate_hz": 24000,
        "channels": 1,
        "format": "pcm16",
        "frame_ms": 20,
        "source": API_PROFILE_INTERNAL_STUB
    }))
    .unwrap();
    let _ = api.mic_ctl(mic_fd, 1, Some(&mic_cfg)).unwrap();

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 500))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == mic_fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    let bytes = api.mic_read(mic_fd).unwrap();
    assert!(!bytes.is_empty());

    assert_eq!(api.mic_close(mic_fd), 0);
    let api3 = api.clone();
    let ready2 = tokio::task::spawn_blocking(move || api3.spear_ep_wait_ready(epfd, 200))
        .await
        .unwrap()
        .unwrap();
    assert!(ready2
        .iter()
        .any(|(rfd, ev)| *rfd == mic_fd && ((*ev as u32) & PollEvents::HUP.bits()) != 0));
}

#[tokio::test]
async fn test_mic_stub_pcm16_base64_loops() {
    use base64::{engine::general_purpose, Engine as _};

    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let mic_fd = api.mic_create();
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, mic_fd, PollEvents::IN.bits() as i32),
        0
    );

    let pattern: Vec<u8> = vec![1, 0, 2, 0, 3, 0, 4, 0];
    let b64 = general_purpose::STANDARD.encode(&pattern);

    let cfg = serde_json::to_vec(&serde_json::json!({
        "sample_rate_hz": 1000,
        "channels": 1,
        "format": "pcm16",
        "frame_ms": 10,
        "source": API_PROFILE_INTERNAL_STUB,
        "stub_pcm16_base64": b64,
    }))
    .unwrap();
    let _ = api.mic_ctl(mic_fd, 1, Some(&cfg)).unwrap();

    let build_expected = |offset: usize| {
        let bytes_len = 20;
        let mut out: Vec<u8> = Vec::with_capacity(bytes_len);
        let mut idx = offset % pattern.len();
        while out.len() < bytes_len {
            let remain = bytes_len - out.len();
            let chunk = std::cmp::min(remain, pattern.len() - idx);
            out.extend_from_slice(&pattern[idx..idx + chunk]);
            idx = (idx + chunk) % pattern.len();
        }
        out
    };

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 500))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == mic_fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    let bytes1 = api.mic_read(mic_fd).unwrap();
    assert_eq!(bytes1, build_expected(0));

    let api3 = api.clone();
    let ready2 = tokio::task::spawn_blocking(move || api3.spear_ep_wait_ready(epfd, 500))
        .await
        .unwrap()
        .unwrap();
    assert!(ready2
        .iter()
        .any(|(rfd, ev)| *rfd == mic_fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    let bytes2 = api.mic_read(mic_fd).unwrap();
    assert_eq!(bytes2, build_expected(4));

    assert_eq!(api.mic_close(mic_fd), 0);
}

#[tokio::test]
async fn test_user_stream_inbound_read_epollin_and_eagain() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let exec_id = "exec-user-stream-in".to_string();
    api.set_scoped_execution_id(Some(exec_id.clone()));

    let epfd = api.spear_ep_create();
    let fd = api.user_stream_open(1, 1);
    assert!(fd > 0);
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, fd, PollEvents::IN.bits() as i32),
        0
    );

    let frame = super::ssf::build_ssf_v1_frame(1, 2, b"{}", b"hello");
    let rc = super::user_stream::ws_push_frame(&exec_id, frame.clone());
    assert_eq!(rc, 0);

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 500))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    let got = api.user_stream_read(fd).unwrap();
    assert_eq!(got, frame);
    assert_eq!(api.user_stream_read(fd).unwrap_err(), -super::errno::EAGAIN);

    api.set_scoped_execution_id(None);
}

#[tokio::test]
async fn test_user_stream_outbound_write_eagain_and_epollout() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let exec_id = "exec-user-stream-out".to_string();
    api.set_scoped_execution_id(Some(exec_id.clone()));

    let epfd = api.spear_ep_create();
    let fd = api.user_stream_open(1, 2);
    assert!(fd > 0);
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, fd, PollEvents::OUT.bits() as i32),
        0
    );

    super::user_stream::ExecutionUserStreamHub::get_or_create(&exec_id).mark_connected(1);

    let frame_small = super::ssf::build_ssf_v1_frame(1, 2, b"{}", b"1234");

    if let Some(entry) = api.fd_table.get(fd) {
        let mut e = entry.lock().unwrap();
        let FdInner::UserStream(st) = &mut e.inner else {
            panic!("wrong fd kind");
        };
        let mut ch = st.channel.lock().unwrap();
        ch.max_outbound_bytes = frame_small.len();
        ch.max_frame_bytes = frame_small.len();
    }

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 200))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::OUT.bits()) != 0));

    assert_eq!(api.user_stream_write(fd, &frame_small), 0);
    assert_eq!(
        api.user_stream_write(fd, &frame_small),
        -super::errno::EAGAIN
    );

    let ready2 = api.spear_ep_wait_ready(epfd, 0).unwrap();
    assert!(!ready2
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::OUT.bits()) != 0));

    let drained = super::user_stream::ws_pop_any_outbound(&exec_id);
    assert!(drained.is_some());

    let api3 = api.clone();
    let ready3 = tokio::task::spawn_blocking(move || api3.spear_ep_wait_ready(epfd, 200))
        .await
        .unwrap()
        .unwrap();
    assert!(ready3
        .iter()
        .any(|(rfd, ev)| *rfd == fd && ((*ev as u32) & PollEvents::OUT.bits()) != 0));

    api.set_scoped_execution_id(None);
}

#[tokio::test]
async fn test_user_stream_ctl_discovers_stream_ids() {
    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let exec_id = "exec-user-stream-ctl".to_string();
    api.set_scoped_execution_id(Some(exec_id.clone()));

    let epfd = api.spear_ep_create();
    let ctl_fd = api.user_stream_ctl_open();
    assert!(ctl_fd > 0);
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, ctl_fd, PollEvents::IN.bits() as i32),
        0
    );

    let frame = super::ssf::build_ssf_v1_frame(9, 2, b"{}", b"hello");
    let rc = super::user_stream::ws_push_frame(&exec_id, frame.clone());
    assert_eq!(rc, 0);

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 500))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| { *rfd == ctl_fd && ((*ev as u32) & PollEvents::IN.bits()) != 0 }));

    let ev = api.user_stream_ctl_read(ctl_fd).unwrap();
    let stream_id = u32::from_le_bytes([ev[0], ev[1], ev[2], ev[3]]);
    let kind = u32::from_le_bytes([ev[4], ev[5], ev[6], ev[7]]);
    assert_eq!(stream_id, 9);
    assert_eq!(kind, 1);
    assert_eq!(
        api.user_stream_ctl_read(ctl_fd).unwrap_err(),
        -super::errno::EAGAIN
    );

    let in_fd = api.user_stream_open(9, 1);
    assert!(in_fd > 0);
    let got = api.user_stream_read(in_fd).unwrap();
    assert_eq!(got, frame);

    api.set_scoped_execution_id(None);
}

#[cfg(feature = "mic-device")]
#[tokio::test]
async fn test_mic_device_returns_pcm16_frames() {
    use cpal::traits::{DeviceTrait, HostTrait};

    if std::env::var("SPEAR_TEST_SKIP_MIC_DEVICE").ok().as_deref() == Some("1") {
        return;
    }

    let require = std::env::var("SPEAR_TEST_REQUIRE_MIC_DEVICE")
        .ok()
        .as_deref()
        == Some("1");

    let host = cpal::default_host();
    let default_dev = host.default_input_device();
    if default_dev.is_none() {
        if require {
            panic!("no default input device");
        }
        return;
    }

    if require {
        let default_name = default_dev
            .as_ref()
            .and_then(|d| d.name().ok())
            .unwrap_or_else(|| "<unknown>".to_string());
        let mut names: Vec<String> = Vec::new();
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                let name = d.name().unwrap_or_else(|_| "<unknown>".to_string());
                names.push(name);
            }
        }
        println!("mic-device test: default_input_device={}", default_name);
        println!("mic-device test: input_devices={:?}", names);
    }

    let api = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });

    let epfd = api.spear_ep_create();
    let mic_fd = api.mic_create();
    assert_eq!(
        api.spear_ep_ctl(epfd, EP_CTL_ADD, mic_fd, PollEvents::IN.bits() as i32),
        0
    );

    let mic_cfg = serde_json::to_vec(&serde_json::json!({
        "sample_rate_hz": 24000,
        "channels": 1,
        "format": "pcm16",
        "frame_ms": 20,
        "source": "device",
        "fallback": {"to_stub": false}
    }))
    .unwrap();

    if let Err(e) = api.mic_ctl(mic_fd, 1, Some(&mic_cfg)) {
        if require {
            let default_name = default_dev
                .as_ref()
                .and_then(|d| d.name().ok())
                .unwrap_or_else(|| "<unknown>".to_string());
            let mut names: Vec<String> = Vec::new();
            if let Ok(devs) = host.input_devices() {
                for d in devs {
                    let name = d.name().unwrap_or_else(|_| "<unknown>".to_string());
                    names.push(name);
                }
            }
            panic!(
                "mic_ctl failed: {} (default_input_device: {}; input_devices: {:?})",
                e, default_name, names
            );
        }
        return;
    }

    if require {
        println!("mic-device test: mic_ctl ok");
    }

    let api2 = api.clone();
    let ready = tokio::task::spawn_blocking(move || api2.spear_ep_wait_ready(epfd, 2000))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|(rfd, ev)| *rfd == mic_fd && ((*ev as u32) & PollEvents::IN.bits()) != 0));

    if require {
        println!("mic-device test: epoll ready events={:?}", ready);
    }

    let bytes = api.mic_read(mic_fd).unwrap();
    assert_eq!(bytes.len(), 24000usize * 20 / 1000 * 2);

    if require {
        let mut sum_sq = 0f64;
        let mut n = 0u64;
        for chunk in bytes.chunks_exact(2) {
            let v = i16::from_le_bytes([chunk[0], chunk[1]]) as f64;
            sum_sq += v * v;
            n += 1;
        }
        let rms = (sum_sq / (n.max(1) as f64)).sqrt();
        println!(
            "mic-device test: mic_read bytes={} rms={:.2}",
            bytes.len(),
            rms
        );
    }

    assert_eq!(api.mic_close(mic_fd), 0);
}
