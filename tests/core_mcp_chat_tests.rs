//! Core discovery and provider-visible tools share the trusted runtime context.
//! core 能力发现和模型可见工具使用相同的可信运行时上下文。

use axum::{routing::post, Json, Router};
use serde_json::{json, Value};
use spear_next::spearlet::{
    config::{AiBackendConfig, SpearletConfig},
    execution::{
        host_api::DefaultHostApi,
        runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType},
    },
    mcp::{policy::present_openai_mcp_tools, task_subset::McpTaskPolicy},
};
use std::sync::{Arc, Mutex};

// Mirror a newly created task through the shared creation boundary.
// 通过共享创建入口构造新 Task 的策略。
fn default_policy() -> McpTaskPolicy {
    let mut config = Default::default();
    spear_next::mcp_catalog::apply_creation_defaults(&mut config);
    spear_next::spearlet::mcp::task_subset::parse_task_config(&config)
}

const CORE_TOOLS: [&str; 15] = [
    "mailbox.get_state",
    "mailbox.list_messages",
    "mailbox.get_message",
    "mailbox.mark_read",
    "mailbox.send",
    "files.list",
    "files.stat",
    "files.mkdir",
    "files.move",
    "files.remove",
    "files.open",
    "files.read",
    "files.write",
    "files.close",
    "files.abort",
];

fn host(config: Option<SpearletConfig>) -> DefaultHostApi {
    DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: config,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
}

#[tokio::test]
async fn core_discovery_requires_task_permission_and_trusted_identity() {
    for (instance, task, execution, available) in [
        (None, None, None, false),
        (Some(" "), Some(" "), Some(" "), false),
        (Some("agent-1"), None, None, true),
        (None, Some("task-1"), None, false),
        (None, None, Some("exec-1"), false),
        (None, Some("task-1"), Some("exec-1"), true),
        (Some("agent-1"), Some("task-1"), Some("exec-1"), true),
    ] {
        let mut api = host(None);
        if let Some(id) = instance {
            api = api.with_instance_id(id.into());
        }
        if let Some(id) = task {
            api = api.with_task_policy(id.into(), Arc::new(default_policy()));
        }
        api.set_execution_id(execution.map(str::to_string));
        let fd = api.cchat_create();
        let discovery: Value =
            serde_json::from_slice(&api.cchat_ctl_get_available_mcp_servers(fd).unwrap()).unwrap();
        let servers = if task.is_some() {
            json!([{
                "server_id": "core", "display_name": "Core Builtin",
                "kind": "builtin", "transport": "builtin",
                "is_available": available, "is_selected": true, "is_enabled_by_default": true,
                "unavailable_reason": if available { None } else { Some("trusted runtime identity unavailable") },
            }])
        } else {
            json!([])
        };
        assert_eq!(
            discovery,
            json!({
                "registry_available": false,
                "task_policy_applied": task.is_some(),
                "session_mcp_enabled": task.is_some(),
                "servers": servers,
            })
        );
        assert_eq!(api.cchat_close(fd), 0);
        assert_eq!(
            api.cchat_ctl_get_available_mcp_servers(fd),
            Err(-libc::EBADF)
        );
        api.shutdown().await;
    }
}

#[tokio::test]
async fn core_auto_tool_call_reaches_provider_without_guest_or_external_tools() {
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured = requests.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            captured.lock().unwrap().push(body);
            async {
                Json(json!({"choices":[{"message":{"role":"assistant","content":"ready\n"}}]}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = SpearletConfig::default();
    config.ai.backends = vec![AiBackendConfig {
        name: "core-test".into(),
        api_profile: "chat_http".into(),
        provider_name: Some("test".into()),
        hosting: Some("remote".into()),
        model: Some("core-model".into()),
        base_url: format!("http://{}", listener.local_addr().unwrap()),
        ops: vec!["chat_completions".into()],
        features: vec!["supports_tools".into()],
        transports: vec!["http".into()],
        ..Default::default()
    }];
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut api = host(Some(config))
        .with_instance_id("agent-1".into())
        .with_task_policy("task-1".into(), Arc::new(default_policy()));
    api.set_execution_id(Some("core-chat-test".into()));
    let worker = api.clone();
    tokio::task::spawn_blocking(move || {
        // Raw, selected auto, disabled auto and unselected auto reach the real HTTP adapter.
        // raw、选中的 auto、关闭的 auto 与未选中的 auto 均走真实 HTTP 适配器。
        for (flags, enabled, selected) in [
            (0, true, true),
            (2, true, true),
            (2, false, true),
            (2, true, false),
        ] {
            let fd = worker.cchat_create();
            assert_eq!(
                worker.cchat_ctl_set_param(fd, "mcp.enabled".into(), json!(enabled)),
                0
            );
            if !selected {
                assert_eq!(
                    worker.cchat_ctl_set_param(fd, "mcp.server_ids".into(), json!([])),
                    0
                );
            }
            assert_eq!(
                worker.cchat_write_msg(fd, "user".into(), "list capabilities".into()),
                0
            );
            assert_eq!(
                worker.cchat_ctl_set_param(fd, "timeout_ms".into(), json!(3000)),
                0
            );
            let response = worker
                .cchat_send_with_tools(fd, flags, |_, _| {
                    panic!("core tools must not use a guest callback")
                })
                .unwrap();
            let body: Value =
                serde_json::from_slice(&worker.cchat_recv(response).unwrap()).unwrap();
            assert_eq!(
                body["choices"][0]["message"],
                json!({
                    "role": "assistant", "content": "ready\n",
                })
            );
            assert_eq!(worker.cchat_close(response), 0);
            assert_eq!(worker.cchat_close(fd), 0);
        }
    })
    .await
    .unwrap();
    let recorded = requests.lock().unwrap().clone();
    assert_eq!(recorded.len(), 4);
    assert!(recorded[0].get("tools").is_none());
    assert!(recorded[2].get("tools").is_none());
    assert!(recorded[3].get("tools").is_none());
    let tools = recorded[1]["tools"].as_array().unwrap();
    let actual: Vec<_> = tools
        .iter()
        .map(|tool| tool["function"]["name"].clone())
        .collect();
    let expected: Vec<_> = present_openai_mcp_tools(
        "core",
        &CORE_TOOLS
            .iter()
            .map(|name| json!({"name":name}))
            .collect::<Vec<_>>(),
    )
    .into_iter()
    .map(|tool| json!(tool.public_name))
    .collect();
    assert_eq!(actual, expected);
    assert!(tools.iter().all(|tool| tool["type"] == "function"
        && tool["function"]["description"].is_string()
        && tool["function"]["parameters"]["type"] == "object"));
    api.shutdown().await;
    server.abort();
}
