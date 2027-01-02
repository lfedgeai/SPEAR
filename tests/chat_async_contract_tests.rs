//! Ordinary chat returns a pending FD and owns immutable inputs and cancellable I/O.
//! 普通 chat 返回 pending FD，并持有不可变输入及可取消的 I/O。

use axum::{routing::post, Json, Router};
use serde_json::{json, Value};
use spear_next::spearlet::{
    config::{AiBackendConfig, SpearletConfig},
    execution::{
        host_api::DefaultHostApi,
        hostcall::{
            fd_table::{EP_CTL_ADD, FD_CTL_GET_METRICS, FD_CTL_SET_FLAGS},
            types::PollEvents,
        },
        runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType},
    },
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::AsyncReadExt,
    sync::{mpsc, Semaphore},
};

fn host(url: String) -> DefaultHostApi {
    let mut config = SpearletConfig::default();
    config.ai.backends = vec![AiBackendConfig {
        name: "chat-test".into(),
        api_profile: "chat_http".into(),
        provider_name: Some("test-gateway".into()),
        hosting: Some("remote".into()),
        model: Some("test-model".into()),
        base_url: url,
        ops: vec!["chat_completions".into()],
        transports: vec!["http".into()],
        ..Default::default()
    }];
    DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: Some(config),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
}

fn session(host: &DefaultHostApi) -> i32 {
    let fd = host.cchat_create();
    assert_eq!(host.cchat_write_msg(fd, "user".into(), "first".into()), 0);
    assert_eq!(
        host.cchat_ctl_set_param(fd, "timeout_ms".into(), json!(5000)),
        0
    );
    fd
}

async fn recv(host: &DefaultHostApi, response: i32) -> Vec<u8> {
    let host = host.clone();
    tokio::time::timeout(
        Duration::from_secs(6),
        tokio::task::spawn_blocking(move || host.cchat_recv(response).unwrap()),
    )
    .await
    .unwrap()
    .unwrap()
}

#[tokio::test]
async fn send_is_nonblocking_and_concurrent_sends_keep_their_snapshots() {
    let gate = Arc::new(Semaphore::new(0));
    let (seen_tx, mut seen_rx) = mpsc::unbounded_channel();
    let app = Router::new().route("/v1/chat/completions", post({
        let gate = gate.clone();
        move |Json(body): Json<Value>| {
            let gate = gate.clone();
            let seen = seen_tx.clone();
            async move {
                seen.send(body.clone()).unwrap();
                gate.acquire().await.unwrap().forget();
                Json(json!({"choices": [{"message": {
                    "role": "assistant", "content": body["messages"].as_array().unwrap().len().to_string(),
                }}]}))
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = host(format!("http://{}", listener.local_addr().unwrap()));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let chat = session(&host);
    // No await on this current-thread runtime: send must not wait for MCP/model I/O.
    // 当前单线程 runtime 尚未 await，send 必须不等待 MCP/模型 I/O。
    let first = host.cchat_send(chat, 1).unwrap();
    assert_eq!(
        host.cchat_write_msg(chat, "user".into(), "second".into()),
        0
    );
    let second = host.cchat_send(chat, 0).unwrap();
    host.spear_fd_ctl(first, FD_CTL_SET_FLAGS, Some(br#"{"set":["O_NONBLOCK"]}"#))
        .unwrap();
    assert_eq!(host.cchat_recv(first), Err(-libc::EAGAIN));
    assert_eq!(
        host.spear_fd_ctl(first, FD_CTL_GET_METRICS, None),
        Err(-libc::EAGAIN)
    );
    let ep = host.spear_ep_create();
    assert_eq!(
        host.spear_ep_ctl(ep, EP_CTL_ADD, first, PollEvents::IN.bits() as i32),
        0
    );
    assert!(host.spear_ep_wait_ready(ep, 0).unwrap().is_empty());
    let mut lengths = vec![];
    for _ in 0..2 {
        let body = tokio::time::timeout(Duration::from_secs(3), seen_rx.recv())
            .await
            .unwrap()
            .unwrap();
        lengths.push(body["messages"].as_array().unwrap().len());
    }
    lengths.sort();
    assert_eq!(lengths, [1, 2]);
    assert_eq!(host.cchat_close(chat), 0);
    gate.add_permits(2);
    let waiting = host.clone();
    let ready = tokio::task::spawn_blocking(move || waiting.spear_ep_wait_ready(ep, 5000))
        .await
        .unwrap()
        .unwrap();
    assert!(ready
        .iter()
        .any(|&(fd, mask)| fd == first && mask & PollEvents::IN.bits() as i32 != 0));
    let first_bytes = host.cchat_recv(first).unwrap();
    assert_eq!(first_bytes, host.cchat_recv(first).unwrap());
    let first_value: Value = serde_json::from_slice(&first_bytes).unwrap();
    assert_eq!(first_value["choices"][0]["message"]["content"], "1");
    assert_eq!(first_value["_backend"]["provider_name"], "test-gateway");
    let second_value: Value = serde_json::from_slice(&recv(&host, second).await).unwrap();
    assert_eq!(second_value["choices"][0]["message"]["content"], "2");
    let metrics: Value = serde_json::from_slice(
        &host
            .spear_fd_ctl(first, FD_CTL_GET_METRICS, None)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(metrics["prompt_tokens"], 1);
    assert!(seen_rx.try_recv().is_err());
    host.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn deadline_publishes_a_cached_error_and_epollerr() {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async { std::future::pending::<Json<Value>>().await }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = host(format!("http://{}", listener.local_addr().unwrap()));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let chat = session(&host);
    assert_eq!(
        host.cchat_ctl_set_param(chat, "timeout_ms".into(), json!(30)),
        0
    );
    let response = host.cchat_send(chat, 0).unwrap();
    let ep = host.spear_ep_create();
    assert_eq!(
        host.spear_ep_ctl(
            ep,
            EP_CTL_ADD,
            response,
            PollEvents::IN.or(PollEvents::ERR).bits() as i32
        ),
        0
    );
    let bytes = recv(&host, response).await;
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["error"]["code"], "timeout");
    assert_eq!(bytes, host.cchat_recv(response).unwrap());
    assert!(host
        .spear_ep_wait_ready(ep, 0)
        .unwrap()
        .iter()
        .any(|&(fd, mask)| fd == response && mask & PollEvents::ERR.bits() as i32 != 0,));
    host.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn close_or_execution_finish_drops_inflight_network_io() {
    for finish in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = host(format!("http://{}", listener.local_addr().unwrap()));
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = [0; 4096];
            assert!(socket.read(&mut bytes).await.unwrap() > 0);
            started_tx.send(()).unwrap();
            // No response is sent: EOF proves client-side I/O was dropped.
            // 不发送响应：EOF 证明客户端 I/O 已被丢弃。
            loop {
                match socket.read(&mut bytes).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
        });
        let chat = session(&host);
        let response = host.cchat_send(chat, 0).unwrap();
        tokio::time::timeout(Duration::from_secs(3), started_rx)
            .await
            .unwrap()
            .unwrap();
        let reader = host.clone();
        let blocked = tokio::task::spawn_blocking(move || reader.cchat_recv(response));
        if finish {
            let tasks = host.execution_scope_handle().write().finish();
            tasks.shutdown().await;
            assert_eq!(host.cchat_send(chat, 0), Err(-libc::ECANCELED));
        } else {
            assert_eq!(host.cchat_close(response), 0);
        }
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), blocked)
                .await
                .unwrap()
                .unwrap(),
            Err(-libc::EBADF)
        );
        tokio::time::timeout(Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();
        host.shutdown().await;
    }
}
