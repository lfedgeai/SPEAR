//! Configured identity survives adapter reuse, response serialization and captures.
//! 配置身份在 adapter 复用、响应序列化和 capture 中保持不变。

use axum::{routing::post, Json, Router};
use serde_json::{json, Value};
use spear_next::spearlet::ai::backend_assembly::build_instance_from_config;
use spear_next::spearlet::config::AiBackendConfig;
use spear_next::spearlet::execution::ai::debug_capture::drain_backend_invocation_debug_captures;
use spear_next::spearlet::execution::ai::ir::{
    AiRequest, ChatCompletionsPayload, ChatMessage, Operation, Payload, ResultPayload,
};

fn request(id: &str) -> AiRequest {
    AiRequest {
        version: 1,
        request_id: id.into(),
        operation: Operation::ChatCompletions,
        meta: Default::default(),
        routing: Default::default(),
        requirements: Default::default(),
        timeout_ms: Some(5_000),
        payload: Payload::ChatCompletions(ChatCompletionsPayload {
            model: "test-model".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: json!("sum 1 2"),
                tool_call_id: None,
                tool_calls: None,
                name: None,
            }],
            tools: vec![],
            params: Default::default(),
        }),
        extra: Default::default(),
    }
}

fn config(profile: &str, base_url: &str) -> AiBackendConfig {
    AiBackendConfig {
        name: format!("identity-{profile}"),
        provider_name: Some("my-company-gateway".into()),
        api_profile: profile.into(),
        base_url: base_url.into(),
        hosting: Some(
            if profile == "chat_http" {
                "remote"
            } else {
                "local"
            }
            .into(),
        ),
        model: Some("test-model".into()),
        ops: vec!["chat_completions".into()],
        transports: vec!["http".into()],
        ..Default::default()
    }
}

fn assert_identity(value: &Value, profile: &str) {
    assert_eq!(value["provider_name"], "my-company-gateway");
    assert_eq!(value["api_profile"], profile);
    assert!(value.get("provider").is_none());
    assert!(value.get("adapter_kind").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_and_remote_profiles_preserve_identity_in_responses_and_captures() {
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            post(|| async {
                Json(json!({
                    "model": "test-model",
                    "choices": [{"message": {"role": "assistant", "content": "hello"}}]
                }))
            }),
        )
        .route(
            "/api/chat",
            post(|| async { Json(json!({"message": {"content": "hello"}})) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    for profile in [
        "chat_http",
        "llamacpp",
        "vllm",
        "vllm_openai_compatible",
        "ollama_chat",
    ] {
        let instance = build_instance_from_config(&config(profile, &base_url), None, false)
            .expect("valid configured backend");
        let req = request(profile);
        let response = instance
            .adapter
            .invoke(&req)
            .await
            .expect("mock invocation");
        assert_identity(
            &serde_json::to_value(response.backend_meta.unwrap()).unwrap(),
            profile,
        );
        let captures = drain_backend_invocation_debug_captures(&req);
        // Ollama does not currently emit HTTP captures; shared HTTP chat does.
        // Ollama 当前不生成 HTTP capture，共享 HTTP chat adapter 会生成。
        if profile != "ollama_chat" {
            assert_eq!(captures.len(), 1);
            assert_identity(&serde_json::to_value(&captures[0]).unwrap(), profile);
        }
    }
    server.abort();
}

#[tokio::test]
async fn stub_preserves_configured_identity_for_text_and_tool_responses() {
    let instance = build_instance_from_config(&config("stub", ""), None, true).unwrap();
    for with_tools in [false, true] {
        let mut req = request("stub-identity");
        if let Payload::ChatCompletions(payload) = &mut req.payload {
            if with_tools {
                payload.tools = vec![json!({
                    "type": "function",
                    "function": {"name": "sum", "parameters": {"type": "object"}}
                })];
            }
        }
        let response = instance.adapter.invoke(&req).await.unwrap();
        let ResultPayload::Payload(ref result) = response.result else {
            panic!("expected stub chat payload");
        };
        assert_eq!(
            result["choices"][0]["message"]["tool_calls"].is_array(),
            with_tools,
        );
        assert_identity(
            &serde_json::to_value(response.backend_meta.unwrap()).unwrap(),
            "stub",
        );
    }
}
