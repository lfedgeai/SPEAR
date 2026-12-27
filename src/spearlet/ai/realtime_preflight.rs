//! Realtime preflight reuses the runtime adapter's URL, authentication and session events.
//! 实时预检复用运行时 adapter 的 URL、鉴权与会话事件。

use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::backend_assembly::build_adapter_from_spec;
use super::credential_resolver::CredentialResolver;
use super::remote_preflight::RemoteBackendPreflightReport;
use crate::ai_backend_preflight::PreflightCheck;
use crate::proto::sms::BackendSpec;
use crate::spearlet::execution::ai::ir::{AiRequest, Operation, Payload, SpeechToTextPayload};
use crate::spearlet::execution::ai::realtime::RealtimeSession;
use crate::spearlet::execution::ai::streaming::{StreamingPlan, StreamingWebsocketPlan};

#[cfg(test)]
mod connection_tests;

/// Probe session acceptance without sending audio or claiming transcription quality.
/// 探测会话是否被接受，不发送音频，也不声称已验证转写质量。
pub(super) async fn preflight_realtime(
    resolver: &CredentialResolver,
    spec: &BackendSpec,
    requested: &[String],
) -> RemoteBackendPreflightReport {
    let started = Instant::now();
    let mut report = RemoteBackendPreflightReport {
        success: false,
        provider_name: spec.provider_name.clone(),
        phase: "input".into(),
        error_code: None,
        message: String::new(),
        resolved_endpoint: None,
        http_status: None,
        provider_code: None,
        latency_ms: None,
        checks: requested
            .iter()
            .map(|name| PreflightCheck {
                name: name.clone(),
                ok: false,
            })
            .collect(),
        auth_valid: None,
        model_accessible: None,
    };
    let result = match connection_plan(resolver, spec) {
        Ok(plan) => {
            report.resolved_endpoint = Some(plan.websocket.url.clone());
            report.phase = "session".into();
            tokio::time::timeout(Duration::from_secs(15), probe_session(plan))
                .await
                .unwrap_or_else(|_| {
                    Err(("timeout".into(), "realtime session probe timed out".into()))
                })
        }
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => {
            report.success = true;
            report.http_status = Some(101);
            report.auth_valid = requested.iter().any(|name| name == "auth").then_some(true);
            report.model_accessible = requested
                .iter()
                .any(|name| name == "model_access")
                .then_some(true);
            for check in &mut report.checks {
                check.ok = true;
            }
            report.message = "realtime handshake and session configuration accepted; audio transcription was not tested".into();
        }
        Err((code, message)) => {
            report.error_code = Some(code);
            report.message = message;
        }
    }
    report.latency_ms = Some(started.elapsed().as_millis() as u64);
    report
}

fn connection_plan(
    resolver: &CredentialResolver,
    spec: &BackendSpec,
) -> Result<StreamingWebsocketPlan, (String, String)> {
    let adapter = build_adapter_from_spec(spec, Some(resolver), false).ok_or_else(|| {
        (
            "invalid_configuration".into(),
            "cannot assemble realtime adapter".into(),
        )
    })?;
    let request = AiRequest {
        version: 1,
        request_id: "preflight".into(),
        operation: Operation::SpeechToText,
        meta: Default::default(),
        routing: Default::default(),
        requirements: Default::default(),
        timeout_ms: Some(15_000),
        payload: Payload::SpeechToText(SpeechToTextPayload {
            model: Some(spec.model.clone()),
            audio: None,
            sample_rate: None,
        }),
        extra: Default::default(),
    };
    let StreamingPlan::Websocket(plan) = adapter
        .streaming_plan(&request)
        .map_err(|error| (error.code, error.message))?;
    Ok(plan)
}

async fn probe_session(plan: StreamingWebsocketPlan) -> Result<(), (String, String)> {
    let config = WebSocketConfig {
        max_message_size: Some(64 * 1024),
        max_frame_size: Some(64 * 1024),
        ..Default::default()
    };
    let mut socket = RealtimeSession {
        plan,
        ws_url_override: None,
        client_secret_override: None,
        environment: Default::default(),
    }
    .connect(Duration::from_secs(15), Some(config), |_| {})
    .await
    .map_err(|error| (error.code.into(), error.message))?;
    let _ = socket.close(None).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spearlet::config::SpearletConfig;
    use futures::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    // Mock both protocol acknowledgements and rejection without external credentials.
    // 无需外部凭据，模拟两种协议的确认和拒绝。
    #[tokio::test]
    async fn probes_existing_profiles_for_custom_provider() {
        for (profile, acknowledgement) in [
            ("rt_asr_qwen_ws", "session.updated"),
            ("rt_asr_openai_ws", "transcription_session.updated"),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let update = socket.next().await.unwrap().unwrap().into_text().unwrap();
                let update: serde_json::Value = serde_json::from_str(&update).unwrap();
                assert_eq!(update["type"], "session.update");
                if profile == "rt_asr_openai_ws" {
                    assert_eq!(
                        update["session"]["audio"]["input"]["transcription"]["model"],
                        "custom-model"
                    );
                } else {
                    assert_eq!(update["session"]["input_audio_format"], "pcm");
                }
                socket
                    .send(Message::Text(
                        serde_json::json!({"type": acknowledgement}).to_string(),
                    ))
                    .await
                    .unwrap();
                let _ = socket.next().await;
            });
            let spec = BackendSpec {
                name: "custom-asr".into(),
                api_profile: profile.into(),
                provider_name: "my-company-asr-proxy".into(),
                model: "custom-model".into(),
                base_url,
                operations: vec!["speech_to_text".into()],
                transports: vec!["websocket".into()],
                hosting: crate::proto::sms::BackendHosting::Remote as i32,
                ..Default::default()
            };
            let resolver = CredentialResolver::from_config(&SpearletConfig::default());
            let plan = connection_plan(&resolver, &spec).unwrap();
            if profile == "rt_asr_qwen_ws" {
                assert!(plan
                    .websocket
                    .url
                    .contains("/api-ws/v1/realtime?model=custom-model"));
            }
            let report = preflight_realtime(
                &resolver,
                &spec,
                &["connectivity".into(), "model_access".into()],
            )
            .await;
            assert!(report.success, "{}", report.message);
            assert_eq!(report.provider_name, "my-company-asr-proxy");
            assert_eq!(report.model_accessible, Some(true));
            assert!(report.checks.iter().all(|check| check.ok));
            server.await.unwrap();
        }
    }

    #[tokio::test]
    async fn handshake_alone_or_session_error_cannot_pass() {
        for rejection in [false, true] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                if rejection {
                    socket
                        .send(Message::Text(
                            serde_json::json!({
                                "type": "error", "error": {"message": "model denied"}
                            })
                            .to_string(),
                        ))
                        .await
                        .unwrap();
                } else {
                    socket.close(None).await.unwrap();
                }
            });
            let plan = StreamingWebsocketPlan {
                prepare: vec![],
                websocket: crate::spearlet::execution::ai::streaming::WebsocketPlan {
                    url,
                    headers: vec![],
                    client_events: vec![],
                    features: Default::default(),
                },
            };
            let error = tokio::time::timeout(Duration::from_secs(2), probe_session(plan))
                .await
                .unwrap()
                .unwrap_err();
            assert_eq!(
                error.0,
                if rejection {
                    "session_rejected"
                } else {
                    "session_closed"
                }
            );
            server.await.unwrap();
        }
    }
}
