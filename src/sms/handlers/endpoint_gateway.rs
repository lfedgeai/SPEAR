//! Endpoint gateway handlers / Endpoint 网关处理器
//!
//! This module implements `GET /e/{endpoint}/ws` which upgrades to WebSocket and proxies SSF
//! frames to exactly one execution stream created for the current endpoint session.
//! 本模块实现 `GET /e/{endpoint}/ws`：升级为 WebSocket，并将 SSF 帧代理到当前 endpoint session
//! 自己触发创建的唯一 execution stream。

use super::common::ErrorResponse;
use crate::proto::sms::{ResolveEndpointRequest, Task};
use crate::sms::gateway::{
    admission::prepare_gateway_trigger_admission,
    session::{OpenSession, SessionBinding},
    GatewayState,
};
use crate::sms::session_trigger_store::GatewayTriggerCallKind;
use axum::{
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Json},
};
use futures::{SinkExt, StreamExt};
use serde_json::json;
use std::time::Duration;
use tokio::sync::mpsc;
use tonic::Request;
use tracing::{info, warn};
use uuid::Uuid;
const GATEWAY_ENDPOINT_MAX_LEN: usize = 64;

const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
const MAX_ACTIVE_STREAMS_PER_CONN: usize = 1024;

const HANDSHAKE_TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
/// Endpoint gateway WS handler / Endpoint 网关 WS 处理器
pub async fn endpoint_ws_proxy(
    Path(endpoint): Path<String>,
    State(state): State<GatewayState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let normalized = match normalize_gateway_endpoint(&endpoint) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "INVALID_ENDPOINT".to_string(),
                    message: e,
                }),
            )
                .into_response();
        }
    };

    let task = match tokio::time::timeout(
        HANDSHAKE_TOTAL_TIMEOUT,
        resolve_task_by_gateway_endpoint(&state, &normalized),
    )
    .await
    {
        Ok(Ok(Some(task))) => task,
        Ok(Ok(None)) => {
            return (
                StatusCode::NOT_FOUND,
                Json(ErrorResponse {
                    error: "ENDPOINT_NOT_FOUND".to_string(),
                    message: "endpoint not registered".to_string(),
                }),
            )
                .into_response();
        }
        Ok(Err(e)) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(ErrorResponse {
                    error: "TASK_RESOLVE_FAILED".to_string(),
                    message: e,
                }),
            )
                .into_response();
        }
        Err(_) => {
            return (
                StatusCode::GATEWAY_TIMEOUT,
                Json(ErrorResponse {
                    error: "UPSTREAM_TIMEOUT".to_string(),
                    message: "resolve task timeout".to_string(),
                }),
            )
                .into_response();
        }
    };

    if let Err(error) =
        prepare_gateway_trigger_admission(&state, &task, GatewayTriggerCallKind::DefaultEntry).await
    {
        return (
            error.http_status(),
            Json(ErrorResponse {
                error: error.code().to_string(),
                message: error.message(),
            }),
        )
            .into_response();
    }

    let accepted_protocol = pick_subprotocol(&headers);
    let ws = if accepted_protocol.is_some() {
        ws.protocols(["ssf.v1"])
    } else {
        ws
    };

    ws.on_upgrade(move |socket| async move {
        endpoint_ws_proxy_loop(state, normalized, task, socket).await;
    })
}

async fn resolve_task_by_gateway_endpoint(
    state: &GatewayState,
    gateway_endpoint: &str,
) -> Result<Option<crate::proto::sms::Task>, String> {
    let mut client = state.task_client.clone();
    let resp = client
        .resolve_endpoint(Request::new(ResolveEndpointRequest {
            endpoint: gateway_endpoint.to_string(),
        }))
        .await
        .map_err(|e| format!("task_service error: {e}"))?
        .into_inner();
    if !resp.matched {
        return Ok(None);
    }
    let Some(resolution) = resp.resolution else {
        return Err("task_service returned empty resolution".to_string());
    };
    if !resolution.routable {
        return Ok(None);
    }
    let Some(task) = resolution.item.and_then(|item| item.task) else {
        return Err("task_service returned empty task".to_string());
    };
    if task.task_id.is_empty() {
        return Err("task_service returned empty task".to_string());
    }
    Ok(Some(task))
}

async fn endpoint_ws_proxy_loop(
    state: GatewayState,
    gateway_endpoint: String,
    task: Task,
    socket: WebSocket,
) {
    let mut session = OpenSession::new(&state.session_trigger_store, &task, &gateway_endpoint);
    let conn_id = Uuid::new_v4().to_string();
    info!(
        conn_id = %conn_id,
        gateway_endpoint = %gateway_endpoint,
        task_id = %task.task_id,
        session_id = %session.id(),
        "endpoint gateway ws connected"
    );

    let (mut client_tx, mut client_rx) = socket.split();

    let (client_out_tx, mut client_out_rx) = mpsc::unbounded_channel::<Message>();
    let client_writer = tokio::spawn(async move {
        while let Some(msg) = client_out_rx.recv().await {
            if client_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    let mut upstream =
        match SessionBinding::connect(&state, &task, session.id(), client_out_tx.clone()).await {
            Ok(binding) => binding,
            Err(error) => {
                warn!(
                    conn_id = %conn_id,
                    session_id = %session.id(),
                    error = %error,
                    "endpoint gateway failed to establish session upstream"
                );
                let _ = client_out_tx.send(Message::Close(Some(CloseFrame {
                    code: 1013,
                    reason: "upstream unavailable".into(),
                })));
                session.upstream_unavailable();
                drop(client_out_tx);
                let _ = client_writer.await;
                info!(
                    conn_id = %conn_id,
                    session_id = %session.id(),
                    "endpoint gateway ws disconnected"
                );
                return;
            }
        };
    while let Some(Ok(msg)) = client_rx.next().await {
        match msg {
            Message::Binary(b) => {
                if b.len() > MAX_FRAME_BYTES {
                    let _ = client_out_tx.send(Message::Close(Some(CloseFrame {
                        code: 1009,
                        reason: "frame too large".into(),
                    })));
                    break;
                }
                let hdr = match spear_ssf::parse_v1_header(&b) {
                    Ok(h) => h,
                    Err(_) => {
                        let _ = client_out_tx.send(Message::Close(Some(CloseFrame {
                            code: 1008,
                            reason: "invalid protocol".into(),
                        })));
                        break;
                    }
                };

                let client_stream_id = hdr.stream_id;
                if spear_ssf::is_close(&hdr) {
                    if upstream.end_stream(client_stream_id) {
                        if upstream.forward(&b).await.is_err() {
                            let _ = client_out_tx.send(Message::Binary(build_ssf_error_frame(
                                client_stream_id,
                                "UPSTREAM_WS_FAILED",
                                "upstream ws failed",
                                true,
                            )));
                        }
                    } else {
                        let _ = client_out_tx.send(Message::Binary(build_ssf_error_frame(
                            client_stream_id,
                            "STREAM_NOT_FOUND",
                            "stream not found",
                            false,
                        )));
                    }
                    continue;
                }

                if !upstream.admit_stream(client_stream_id, MAX_ACTIVE_STREAMS_PER_CONN) {
                    let _ = client_out_tx.send(Message::Binary(build_ssf_error_frame(
                        client_stream_id,
                        "RATE_LIMITED",
                        "too many active streams",
                        true,
                    )));
                    continue;
                }
                if let Err(e) = upstream.forward(&b).await {
                    upstream.end_stream(client_stream_id);
                    warn!(
                        conn_id = %conn_id,
                        execution_id = %upstream.execution_id(),
                        error = %e,
                        "forward to session upstream failed"
                    );
                    let _ = client_out_tx.send(Message::Binary(build_ssf_error_frame(
                        client_stream_id,
                        "UPSTREAM_WS_FAILED",
                        "upstream ws failed",
                        true,
                    )));
                }
            }
            Message::Ping(p) => {
                let _ = client_out_tx.send(Message::Pong(p));
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    drop(upstream);
    info!(
        conn_id = %conn_id,
        session_id = %session.id(),
        "endpoint gateway ws disconnected"
    );
    drop(session);
    drop(client_out_tx);
    let _ = client_writer.await;
}

fn build_ssf_error_frame(
    stream_id: u32,
    code: &str,
    message: &str,
    retryable: bool,
) -> prost::bytes::Bytes {
    let meta = serde_json::to_vec(&json!({
        "error": {
            "code": code,
            "message": message,
            "retryable": retryable,
        }
    }))
    .unwrap_or_else(|_| b"{}".to_vec());
    let data: Vec<u8> = Vec::new();
    prost::bytes::Bytes::from(spear_ssf::build_v1_frame(
        stream_id,
        spear_ssf::MsgType::Error.as_u16(),
        0,
        1,
        &meta,
        &data,
    ))
}

fn normalize_gateway_endpoint(v: &str) -> Result<String, String> {
    let trimmed = v.trim();
    if trimmed.is_empty() {
        return Err("endpoint is required".to_string());
    }
    if trimmed.len() > GATEWAY_ENDPOINT_MAX_LEN {
        return Err(format!(
            "endpoint too long: {} (max {})",
            trimmed.len(),
            GATEWAY_ENDPOINT_MAX_LEN
        ));
    }
    if !trimmed
        .as_bytes()
        .iter()
        .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
    {
        return Err("endpoint must match ^[A-Za-z0-9_-]+$".to_string());
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn pick_subprotocol(headers: &HeaderMap) -> Option<String> {
    let v = headers.get("sec-websocket-protocol")?.to_str().ok()?;
    for item in v.split(',') {
        let p = item.trim();
        if p.eq_ignore_ascii_case("ssf.v1") {
            return Some("ssf.v1".to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn extract_meta_json(frame: &[u8]) -> serde_json::Value {
        let header_len = u16::from_le_bytes([frame[6], frame[7]]) as usize;
        let meta_len = u32::from_le_bytes([frame[24], frame[25], frame[26], frame[27]]) as usize;
        let meta = &frame[header_len..header_len + meta_len];
        serde_json::from_slice(meta).unwrap()
    }

    #[test]
    fn normalize_gateway_endpoint_accepts_and_normalizes() {
        assert_eq!(normalize_gateway_endpoint("Echo_01").unwrap(), "echo_01");
        assert_eq!(normalize_gateway_endpoint("  E-CHO  ").unwrap(), "e-cho");
        assert!(normalize_gateway_endpoint("").is_err());
        assert!(normalize_gateway_endpoint(" ").is_err());
        assert!(normalize_gateway_endpoint("a/b").is_err());
        assert!(normalize_gateway_endpoint(&"a".repeat(GATEWAY_ENDPOINT_MAX_LEN + 1)).is_err());
    }

    #[test]
    fn pick_subprotocol_parses_header() {
        let mut headers = HeaderMap::new();
        assert!(pick_subprotocol(&headers).is_none());
        headers.insert("sec-websocket-protocol", "ssf.v1".parse().unwrap());
        assert_eq!(pick_subprotocol(&headers).unwrap(), "ssf.v1");
        headers.insert(
            "sec-websocket-protocol",
            "foo, SSF.V1 ,bar".parse().unwrap(),
        );
        assert_eq!(pick_subprotocol(&headers).unwrap(), "ssf.v1");
    }

    #[test]
    fn ssf_header_parse_and_rewrite_roundtrip() {
        let meta = br#"{"k":"v"}"#;
        let data = b"abc";
        let mut frame = spear_ssf::build_v1_frame(7, 2, 0, 1, meta, data);
        let hdr = spear_ssf::parse_v1_header(&frame).unwrap();
        assert_eq!(hdr.stream_id, 7);
        assert_eq!(hdr.msg_type, 2);

        spear_ssf::rewrite_stream_id_inplace(&mut frame, 42).unwrap();
        let hdr2 = spear_ssf::parse_v1_header(&frame).unwrap();
        assert_eq!(hdr2.stream_id, 42);
        assert_eq!(hdr2.msg_type, 2);
    }

    #[test]
    fn ssf_header_parse_rejects_invalid_frames() {
        let mut frame = spear_ssf::build_v1_frame(1, 1, 0, 1, b"{}", b"");
        frame[0] = b'X';
        assert!(spear_ssf::parse_v1_header(&frame).is_err());

        let mut frame = spear_ssf::build_v1_frame(1, 1, 0, 1, b"{}", b"");
        frame[4] = 2;
        frame[5] = 0;
        assert!(spear_ssf::parse_v1_header(&frame).is_err());

        let mut frame = spear_ssf::build_v1_frame(1, 1, 0, 1, b"{}", b"");
        frame.truncate(10);
        assert!(spear_ssf::parse_v1_header(&frame).is_err());

        let mut frame = spear_ssf::build_v1_frame(1, 1, 0, 1, b"{}", b"");
        frame[28..32].copy_from_slice(&1u32.to_le_bytes());
        assert!(spear_ssf::parse_v1_header(&frame).is_err());
    }

    #[test]
    fn build_ssf_error_frame_contains_structured_error_meta() {
        let frame = build_ssf_error_frame(9, "TASK_ERROR", "boom", true);
        let hdr = spear_ssf::parse_v1_header(&frame).unwrap();
        assert_eq!(hdr.stream_id, 9);
        assert_eq!(hdr.msg_type, spear_ssf::MsgType::Error.as_u16());

        let v = extract_meta_json(&frame);
        assert_eq!(v["error"]["code"].as_str().unwrap(), "TASK_ERROR");
        assert_eq!(v["error"]["message"].as_str().unwrap(), "boom");
        assert_eq!(v["error"]["retryable"].as_bool().unwrap(), true);
    }

    #[test]
    fn session_trigger_admission_error_maps_to_public_http_surface() {
        use crate::sms::gateway::admission::GatewayTriggerAdmissionError;
        let no_idle = GatewayTriggerAdmissionError::NoIdleInstance;
        assert_eq!(no_idle.code(), "NO_IDLE_INSTANCE");
        assert_eq!(no_idle.http_status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(no_idle.message(), "task has no idle instances available");

        let no_ready = GatewayTriggerAdmissionError::NoReadyNode;
        assert_eq!(no_ready.code(), "NO_READY_NODE");
        assert_eq!(no_ready.http_status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            no_ready.message(),
            "task has no ready nodes for idle instances"
        );

        let idx = GatewayTriggerAdmissionError::ExecutionIndex("execution_index error".to_string());
        assert_eq!(idx.code(), "EXECUTION_INDEX_ERROR");
        assert_eq!(idx.http_status(), StatusCode::BAD_GATEWAY);

        let node = GatewayTriggerAdmissionError::NodeLookup("node lookup error".to_string());
        assert_eq!(node.code(), "NODE_LOOKUP_ERROR");
        assert_eq!(node.http_status(), StatusCode::BAD_GATEWAY);
    }

    #[test]
    fn gateway_trigger_submit_error_maps_to_public_http_surface() {
        use crate::sms::gateway::{
            admission::GatewayTriggerAdmissionError, trigger::GatewayTriggerSubmitError,
        };
        let invoke =
            GatewayTriggerSubmitError::InvokeFailed("all idle-instance nodes failed".to_string());
        assert_eq!(invoke.code(), "INVOKE_FAILED");
        assert_eq!(invoke.http_status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(invoke.message(), "all idle-instance nodes failed");

        let invalid = GatewayTriggerSubmitError::InvalidTriggerShape(
            "detached trigger must not carry session_id".to_string(),
        );
        assert_eq!(invalid.code(), "INVALID_TRIGGER_SHAPE");
        assert_eq!(invalid.http_status(), StatusCode::BAD_REQUEST);

        let unsupported = GatewayTriggerSubmitError::UnsupportedCallKind(
            "session trigger currently supports default_entry only".to_string(),
        );
        assert_eq!(unsupported.code(), "UNSUPPORTED_TRIGGER_CALL_KIND");
        assert_eq!(unsupported.http_status(), StatusCode::BAD_REQUEST);

        let boot = GatewayTriggerSubmitError::Admission(
            GatewayTriggerAdmissionError::NoBootstrappedIdleInstance,
        );
        assert_eq!(boot.code(), "NO_BOOTSTRAPPED_IDLE_INSTANCE");
        assert_eq!(boot.http_status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            boot.message(),
            "task has no bootstrapped idle instances for remote function calls"
        );

        let start = GatewayTriggerSubmitError::ExecutionStartFailed(
            "execution not visible in time".to_string(),
        );
        assert_eq!(start.code(), "EXECUTION_START_FAILED");
        assert_eq!(start.http_status(), StatusCode::BAD_GATEWAY);
        assert_eq!(start.message(), "execution not visible in time");
    }
}
