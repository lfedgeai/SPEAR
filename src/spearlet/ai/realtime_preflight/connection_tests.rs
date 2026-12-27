//! Probe the shared connection path, including preparation and cancellation.
//! 验证共享连接流程，包括准备请求与取消。

use super::*;
use crate::spearlet::execution::ai::streaming::{
    HttpJsonPlan, StreamingPrepareStep, WebsocketPlan,
};
use futures::{SinkExt, StreamExt};
use serde_json::json;
use tokio_tungstenite::tungstenite::{
    handshake::server::{Request, Response},
    Message,
};
use tokio_util::task::AbortOnDropHandle;

fn plan(url: String) -> StreamingWebsocketPlan {
    StreamingWebsocketPlan {
        prepare: vec![],
        websocket: WebsocketPlan {
            url,
            headers: vec![],
            client_events: vec![json!({"type": "session.update"})],
            features: Default::default(),
        },
    }
}

#[tokio::test]
async fn preflight_prepares_credentials_and_closes_without_sending_audio() {
    let http = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let prepare_url = format!("http://{}/session", http.local_addr().unwrap());
    let app = axum::Router::new().route(
        "/session",
        axum::routing::post(|| async {
            axum::Json(json!({"client_secret": {"value": "ephemeral-test"}}))
        }),
    );
    let _http = AbortOnDropHandle::new(tokio::spawn(async move {
        axum::serve(http, app).await.unwrap();
    }));
    let ws = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut plan = plan(format!("ws://{}", ws.local_addr().unwrap()));
    plan.prepare
        .push(StreamingPrepareStep::HttpJson(HttpJsonPlan {
            method: "POST".into(),
            url: prepare_url,
            headers: vec![],
            body: json!({}),
            extract_json_path: "client_secret.value".into(),
            extract_to_var: "client_secret".into(),
        }));
    plan.websocket
        .headers
        .push(("Authorization".into(), "Bearer ${client_secret}".into()));
    let server = tokio::spawn(async move {
        let (stream, _) = ws.accept().await.unwrap();
        let mut socket =
            tokio_tungstenite::accept_hdr_async(stream, |request: &Request, response: Response| {
                assert_eq!(request.headers()["authorization"], "Bearer ephemeral-test");
                Ok(response)
            })
            .await
            .unwrap();
        let update = socket.next().await.unwrap().unwrap().into_text().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&update).unwrap()["type"],
            "session.update"
        );
        socket
            .send(Message::Text(
                json!({"type": "session.updated"}).to_string(),
            ))
            .await
            .unwrap();
        assert!(matches!(socket.next().await, Some(Ok(Message::Close(_)))));
    });
    probe_session(plan).await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn invalid_prepared_secret_is_rejected_before_websocket_connect() {
    for secret in [json!(null), json!(42), json!("")] {
        let http = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let prepare_url = format!("http://{}/session", http.local_addr().unwrap());
        let app = axum::Router::new().route(
            "/session",
            axum::routing::post(move || {
                let secret = secret.clone();
                async move { axum::Json(json!({"secret": secret})) }
            }),
        );
        let _http = AbortOnDropHandle::new(tokio::spawn(async move {
            axum::serve(http, app).await.unwrap();
        }));
        let ws = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut plan = plan(format!("ws://{}", ws.local_addr().unwrap()));
        plan.prepare
            .push(StreamingPrepareStep::HttpJson(HttpJsonPlan {
                method: "POST".into(),
                url: prepare_url,
                headers: vec![],
                body: json!({}),
                extract_json_path: "secret".into(),
                extract_to_var: "client_secret".into(),
            }));
        let error = probe_session(plan).await.unwrap_err();
        assert_eq!(error.0, "session_prepare_failed");
        assert!(futures::poll!(Box::pin(ws.accept())).is_pending());
    }
}

#[tokio::test]
async fn acknowledgement_timeout_closes_the_socket() {
    let ws = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let plan = plan(format!("ws://{}", ws.local_addr().unwrap()));
    let server = tokio::spawn(async move {
        let (stream, _) = ws.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        assert!(socket.next().await.unwrap().is_ok());
        // Creation is not configuration acknowledgement.
        // 会话创建不等于配置确认。
        socket
            .send(Message::Text(
                json!({"type": "session.created"}).to_string(),
            ))
            .await
            .unwrap();
        assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
    });
    let result = RealtimeSession {
        plan,
        ws_url_override: None,
        client_secret_override: None,
        environment: Default::default(),
    }
    .connect(Duration::from_millis(100), None, |_| {})
    .await;
    assert_eq!(result.unwrap_err().code, "timeout");
    tokio::time::timeout(Duration::from_secs(1), server)
        .await
        .unwrap()
        .unwrap();
}
