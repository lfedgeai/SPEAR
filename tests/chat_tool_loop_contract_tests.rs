//! Borrowed guest callbacks preserve thread ownership, budgets and complete history rounds.
//! 借用的 guest 回调保留线程归属、预算和完整轮次历史。

use axum::{routing::post, Json, Router};
use serde_json::{json, Value};
use spear_next::spearlet::{
    config::{AiBackendConfig, SpearletConfig},
    execution::{
        host_api::DefaultHostApi,
        runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType},
    },
};
use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};
use tokio::sync::Mutex;

fn host(url: String) -> DefaultHostApi {
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![AiBackendConfig {
        name: "tool-backend".into(),
        api_profile: "chat_http".into(),
        provider_name: Some("test-provider".into()),
        hosting: Some("remote".into()),
        model: Some("tool-model".into()),
        base_url: url,
        ops: vec!["chat_completions".into()],
        features: vec!["supports_tools".into()],
        transports: vec!["http".into()],
        ..Default::default()
    }];
    cfg.ai.backends[0].typed_view().expect("valid test backend");
    DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
}

fn session(host: &DefaultHostApi) -> i32 {
    let fd = host.cchat_create();
    assert_eq!(
        host.cchat_write_msg(fd, "user".into(), "use tools".into()),
        0
    );
    assert_eq!(
        host.cchat_write_fn(
            fd,
            9,
            json!({
                "type":"function", "function":{"name":"echo","parameters":{"type":"object"}}
            })
            .to_string()
        ),
        0
    );
    assert_eq!(
        host.cchat_ctl_set_param(fd, "timeout_ms".into(), json!(3000)),
        0
    );
    fd
}

async fn server() -> (
    DefaultHostApi,
    Arc<Mutex<Vec<Value>>>,
    tokio::task::JoinHandle<()>,
) {
    let requests = Arc::new(Mutex::new(vec![]));
    let app = Router::new().route("/v1/chat/completions", post({
        let requests = requests.clone();
        move |Json(body): Json<Value>| {
            let requests = requests.clone();
            async move {
                let finished = body["messages"].as_array().unwrap().iter().any(|m| m["role"] == "tool");
                requests.lock().await.push(body);
                let message = if finished {
                    json!({"role":"assistant","content":"done"})
                } else {
                    json!({"role":"assistant","content":null,"tool_calls":[
                        {"id":"a","type":"function","function":{"name":"echo","arguments":"{}"}},
                        {"id":"b","type":"function","function":{"name":"echo","arguments":"{}"}}
                    ]})
                };
                Json(json!({"choices":[{"message":message}]}))
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = host(format!("http://{}", listener.local_addr().unwrap()));
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (host, requests, task)
}

#[tokio::test]
async fn borrowed_callbacks_stay_on_the_caller_thread_and_commit_one_complete_round() {
    let (host, requests, server) = server().await;
    let worker_host = host.clone();
    tokio::task::spawn_blocking(move || {
        let fd = session(&worker_host);
        let thread = std::thread::current().id();
        let count = Rc::new(Cell::new(0));
        let response = worker_host
            .cchat_send_with_tools(fd, 3, |offset, args| {
                assert_eq!(std::thread::current().id(), thread);
                assert_eq!(offset, 9);
                assert_eq!(args, "{}");
                // Readers cannot observe an assistant tool_calls message without its tool results.
                // 读取者不会观察到尚未配齐 tool 结果的 assistant tool_calls 消息。
                assert_eq!(worker_host.cchat_snapshot(fd).unwrap().messages.len(), 1);
                count.set(count.get() + 1);
                Ok("ok".into())
            })
            .unwrap();
        assert_eq!(count.get(), 2);
        let body: Value =
            serde_json::from_slice(&worker_host.cchat_recv(response).unwrap()).unwrap();
        assert_eq!(body["choices"][0]["message"]["content"], "done");
        assert_eq!(body["_spear"]["backend"], "tool-backend");
        let history = worker_host.cchat_snapshot(fd).unwrap().messages;
        assert_eq!(history.len(), 5);
        assert_eq!(history[1].tool_calls.as_ref().unwrap().len(), 2);
        assert_eq!(history[2].tool_call_id.as_deref(), Some("a"));
        assert_eq!(history[3].tool_call_id.as_deref(), Some("b"));
    })
    .await
    .unwrap();
    assert_eq!(requests.lock().await.len(), 2);
    assert_eq!(
        requests.lock().await[1]["messages"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    host.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn limits_reject_whole_rounds_or_stop_before_an_extra_model_request() {
    for (parameter, expected_calls, expected_history) in
        [("max_total_tool_calls", 0, 1), ("max_iterations", 2, 4)]
    {
        let (host, requests, server) = server().await;
        let worker_host = host.clone();
        tokio::task::spawn_blocking(move || {
            let fd = session(&worker_host);
            assert_eq!(
                worker_host.cchat_ctl_set_param(fd, parameter.into(), json!(1)),
                0
            );
            let mut count = 0;
            let response = worker_host
                .cchat_send_with_tools(fd, 2, |_, _| {
                    count += 1;
                    Ok("ok".into())
                })
                .unwrap();
            let body: Value =
                serde_json::from_slice(&worker_host.cchat_recv(response).unwrap()).unwrap();
            assert_eq!(body["error"]["code"], "tool_call_limit");
            assert_eq!(count, expected_calls);
            assert_eq!(
                worker_host.cchat_snapshot(fd).unwrap().messages.len(),
                expected_history
            );
        })
        .await
        .unwrap();
        assert_eq!(requests.lock().await.len(), 1);
        host.shutdown().await;
        server.abort();
    }
}

#[tokio::test]
async fn scope_closure_between_callbacks_stops_the_round_without_partial_history() {
    let (host, requests, server) = server().await;
    let worker_host = host.clone();
    tokio::task::spawn_blocking(move || {
        let fd = session(&worker_host);
        let mut count = 0;
        let response = worker_host
            .cchat_send_with_tools(fd, 2, |_, _| {
                count += 1;
                worker_host.execution_scope_handle().write().finish();
                Ok("side effect already happened".into())
            })
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(worker_host.cchat_recv(response), Err(-libc::EBADF));
        assert_eq!(worker_host.cchat_snapshot(fd).unwrap().messages.len(), 1);
    })
    .await
    .unwrap();
    assert_eq!(requests.lock().await.len(), 1);
    host.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn the_invocation_deadline_interrupts_model_waits_before_any_callback() {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async { std::future::pending::<Json<Value>>().await }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = host(format!("http://{}", listener.local_addr().unwrap()));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let worker_host = host.clone();
    tokio::time::timeout(
        Duration::from_secs(2),
        tokio::task::spawn_blocking(move || {
            let fd = session(&worker_host);
            worker_host.cchat_ctl_set_param(fd, "timeout_ms".into(), json!(30));
            let response = worker_host
                .cchat_send_with_tools(fd, 2, |_, _| {
                    panic!("callback ran after a pending model request");
                })
                .unwrap();
            let body: Value =
                serde_json::from_slice(&worker_host.cchat_recv(response).unwrap()).unwrap();
            assert_eq!(body["error"]["code"], "timeout");
            assert_eq!(worker_host.cchat_snapshot(fd).unwrap().messages.len(), 1);
        }),
    )
    .await
    .unwrap()
    .unwrap();
    host.shutdown().await;
    server.abort();
}
