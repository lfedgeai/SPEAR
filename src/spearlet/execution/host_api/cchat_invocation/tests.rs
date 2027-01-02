//! Exercise the real chat runner against stateful MCP HTTP sessions.
//! 使用有状态 MCP HTTP 会话验证真实 chat runner。

use super::*;
use crate::{
    proto::sms::{McpHttpConfig, McpServerRecord, McpTransport},
    spearlet::{
        execution::{
            host_api::DefaultHostApi,
            runtime::{task_scope::HostTaskScope, ResourcePoolConfig, RuntimeConfig, RuntimeType},
        },
        mcp::policy::McpSessionParams,
    },
};
use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use std::time::Duration;
use tokio::sync::{mpsc, Notify};

fn invocation(url: String) -> ChatInvocation {
    let host = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });
    ChatInvocation {
        engine: host.ai_engine_holder.get(),
        capture: ChatCapture::new(&host),
        snapshot: ChatSessionSnapshot {
            fd: 1000,
            messages: vec![],
            tools: vec![],
            params: Default::default(),
            mcp: McpSessionParams {
                enabled: true,
                server_ids: vec!["remote".into()],
            },
        },
        registry: Some(Arc::new(McpRegistrySnapshot {
            revision: 1,
            servers: vec![McpServerRecord {
                server_id: "remote".into(),
                transport: McpTransport::StreamableHttp as i32,
                http: Some(McpHttpConfig {
                    url,
                    headers: Default::default(),
                    auth_ref: String::new(),
                }),
                ..Default::default()
            }],
        })),
        metrics_enabled: false,
    }
}

async fn server(
    blocked_method: &'static str,
    block_delete: bool,
) -> (
    String,
    Arc<Notify>,
    mpsc::UnboundedReceiver<String>,
    tokio::task::JoinHandle<()>,
) {
    let entered = Arc::new(Notify::new());
    let (deleted_tx, deleted_rx) = mpsc::unbounded_channel();
    let route = post({
        let entered = entered.clone();
        move |Json(body): Json<Value>| {
            let entered = entered.clone();
            async move {
                let method = body["method"].as_str().unwrap();
                if method == blocked_method {
                    entered.notify_one();
                    return std::future::pending::<Response>().await;
                }
                if method == "notifications/initialized" {
                    return StatusCode::ACCEPTED.into_response();
                }
                let result = if method == "initialize" {
                    json!({"protocolVersion":"2024-11-05", "capabilities":{}, "serverInfo":{"name":"test", "version":"1"}})
                } else {
                    json!({"tools":[]})
                };
                ([( "mcp-session-id", "owned-session" )], Json(json!({
                    "jsonrpc":"2.0", "id":body["id"], "result":result,
                }))).into_response()
            }
        }
    }).delete(move |headers: HeaderMap| {
        let deleted = deleted_tx.clone();
        async move {
            deleted.send(headers["mcp-session-id"].to_str().unwrap().to_string()).unwrap();
            if block_delete {
                std::future::pending::<()>().await;
            }
            StatusCode::NO_CONTENT
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/mcp", route))
            .await
            .unwrap();
    });
    (url, entered, deleted_rx, task)
}

#[tokio::test]
async fn cancellation_during_mcp_initialization_or_discovery_deletes_session() {
    for method in ["notifications/initialized", "tools/list"] {
        let (url, entered, mut deleted, server) = server(method, false).await;
        let invocation = invocation(url);
        let scope = HostTaskScope::default();
        let (tx, rx) = tokio::sync::oneshot::channel();
        scope.spawn_with_context(
            &tokio::runtime::Handle::current(),
            std::future::pending(),
            None,
            move |context| async move {
                tx.send(invocation.run(context).await).unwrap();
            },
        );
        tokio::time::timeout(Duration::from_secs(2), entered.notified())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), scope.shutdown())
            .await
            .unwrap();
        assert_eq!(deleted.recv().await.as_deref(), Some("owned-session"));
        let (response, failed) = rx.await.unwrap();
        assert!(failed);
        let body: Value = serde_json::from_slice(&response.bytes).unwrap();
        assert_eq!(body["error"]["code"], "cancelled");
        server.abort();
    }
}

#[tokio::test]
async fn chat_deadline_also_covers_mcp_discovery_and_awaits_cleanup() {
    let (url, entered, mut deleted, server) = server("tools/list", false).await;
    let invocation = invocation(url);
    let scope = HostTaskScope::default();
    let (tx, rx) = tokio::sync::oneshot::channel();
    scope.spawn_with_context(
        &tokio::runtime::Handle::current(),
        std::future::pending(),
        Some(Duration::from_secs(1)),
        move |context| async move {
            tx.send(invocation.run(context).await).unwrap();
        },
    );
    tokio::time::timeout(Duration::from_secs(1), entered.notified())
        .await
        .unwrap();
    let (response, failed) = tokio::time::timeout(Duration::from_secs(2), rx)
        .await
        .unwrap()
        .unwrap();
    assert!(failed);
    assert_eq!(
        serde_json::from_slice::<Value>(&response.bytes).unwrap()["error"]["code"],
        "timeout"
    );
    assert_eq!(deleted.try_recv().unwrap(), "owned-session");
    scope.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn slow_mcp_delete_cannot_hold_scope_shutdown_forever() {
    let (url, entered, mut deleted, server) = server("tools/list", true).await;
    let invocation = invocation(url);
    let scope = HostTaskScope::default();
    scope.spawn_with_context(
        &tokio::runtime::Handle::current(),
        std::future::pending(),
        None,
        move |context| async move {
            invocation.run(context).await;
        },
    );
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), scope.shutdown())
        .await
        .unwrap();
    assert_eq!(deleted.try_recv().unwrap(), "owned-session");
    server.abort();
}
