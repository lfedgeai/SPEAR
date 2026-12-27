//! HTTP wire, routing, bounds and response-FD contracts for file ASR.
//! 文件 ASR 的 HTTP 协议、路由、边界与响应 FD 契约。

mod common;

use common::file_asr as fixture;

use axum::{
    body::Bytes,
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use spear_next::ai_backend_types::ApiProfile;
use spear_next::spearlet::ai::backend_assembly::build_instance_from_config;
use spear_next::spearlet::config::SpearletConfig;
use spear_next::spearlet::execution::ai::audio::{AudioFile, AudioFormat, MAX_AUDIO_BYTES};
use spear_next::spearlet::execution::ai::ir::{AiRequest, Operation, Payload, SpeechToTextPayload};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

async fn serve(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    (
        url,
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }),
    )
}

fn request(timeout_ms: u64) -> AiRequest {
    AiRequest {
        version: 1,
        request_id: "file-asr-contract".into(),
        operation: Operation::SpeechToText,
        meta: Default::default(),
        routing: Default::default(),
        requirements: Default::default(),
        timeout_ms: Some(timeout_ms),
        extra: Default::default(),
        payload: Payload::SpeechToText(SpeechToTextPayload {
            model: None,
            sample_rate: None,
            audio: Some(AudioFile {
                format: AudioFormat::Wav,
                bytes: fixture::wav(),
            }),
        }),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn openai_multipart_to_cached_host_response_preserves_identity() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let app = Router::new().route(
        "/v1/audio/transcriptions",
        post(move |headers: HeaderMap, body: Bytes| {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                assert!(headers["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with("multipart/form-data; boundary="));
                let text = String::from_utf8_lossy(&body);
                assert!(text.contains("name=\"model\"\r\n\r\nfixture-model"));
                assert!(text.contains("name=\"response_format\"\r\n\r\njson"));
                assert!(text.contains("filename=\"audio.wav\""));
                assert!(body
                    .windows(12)
                    .any(|x| x.starts_with(b"RIFF") && &x[8..12] == b"WAVE"));
                Json(json!({"text": "hello from file"}))
            }
        }),
    );
    let (url, server) = serve(app).await;
    tokio::task::spawn_blocking(move || {
        let mut cfg = SpearletConfig::default();
        cfg.ai.backends = vec![fixture::backend("asr_openai_http", &url)];
        let host = fixture::host(cfg);
        let fd = fixture::submit(&host, fixture::wav(), br#"{"format":"wav"}"#).unwrap();
        let first = host.asr_recv(fd).unwrap();
        assert_eq!(host.asr_recv(fd).unwrap(), first);
        let result: Value = serde_json::from_slice(&first).unwrap();
        assert_eq!(result["text"], "hello from file");
        assert_eq!(result["_backend"]["provider_name"], "my-audio-gateway");
        assert_eq!(result["_backend"]["api_profile"], "asr_openai_http");
        assert_eq!(host.asr_close(fd), 0);
        assert_eq!(host.asr_recv(fd), Err(-libc::EBADF));
        assert_eq!(host.asr_close(fd), -libc::EBADF);
    })
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn qwen_file_profile_never_falls_back_to_chat_transcription() {
    // The public Qwen profile only uses native Filetrans, never audio chat JSON.
    // 对外 Qwen profile 仅使用原生 Filetrans，不回退为音频聊天 JSON。
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                Json(json!({"choices": [{"message": {"content": "unexpected transcript"}}]}))
            }
        }),
    );
    let (url, server) = serve(app).await;
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![fixture::backend("asr_qwen_http", &url)];
    let result = tokio::task::spawn_blocking(move || {
        let host = fixture::host(cfg);
        let fd = fixture::submit(&host, fixture::wav(), br#"{"format":"wav"}"#).unwrap();
        let result: Value = serde_json::from_slice(&host.asr_recv(fd).unwrap()).unwrap();
        assert_eq!(host.asr_close(fd), 0);
        result
    })
    .await
    .unwrap();
    assert_eq!(result["error"]["code"], "upstream_error");
    assert!(result.get("text").is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    server.abort();
}

#[test]
fn malformed_audio_options_and_oversized_inputs_fail_before_routing() {
    let host = fixture::host(SpearletConfig::default());
    for options in [
        br#"{"format":"pcm"}"#.as_slice(),
        br#"{"format":"wav","url":"https://example.com/audio"}"#,
        br#"{"format":"wav","timeout_ms":0}"#,
        br#"{"format":"wav","timeout_ms":1800001}"#,
    ] {
        assert_eq!(
            fixture::submit(&host, fixture::wav(), options),
            Err(-libc::EINVAL)
        );
    }
    for bytes in [vec![], b"not audio".to_vec()] {
        assert_eq!(
            fixture::submit(&host, bytes, br#"{"format":"wav"}"#),
            Err(-libc::EINVAL)
        );
    }
    assert_eq!(
        fixture::submit(&host, vec![0; MAX_AUDIO_BYTES + 1], br#"{"format":"wav"}"#),
        Err(-libc::EFBIG)
    );
}

#[test]
fn file_hostcall_never_falls_back_to_realtime_backend() {
    let mut cfg = SpearletConfig::default();
    let mut backend = fixture::backend("rt_asr_qwen_ws", "http://127.0.0.1:1/v1");
    backend.transports = vec!["websocket".into()];
    cfg.ai.backends = vec![backend];
    let host = fixture::host(cfg);
    let fd = fixture::submit(&host, fixture::wav(), br#"{"format":"wav"}"#).unwrap();
    let result: Value = serde_json::from_slice(&host.asr_recv(fd).unwrap()).unwrap();
    assert!(result.get("error").is_some());
    assert!(result.get("text").is_none());
    assert_eq!(host.asr_close(fd), 0);
}

#[test]
fn profiles_require_speech_http_and_accept_custom_identity() {
    for profile in ["asr_openai_http", "asr_qwen_http"] {
        let parsed = ApiProfile::parse(profile);
        assert!(parsed
            .validate_capabilities(&["speech_to_text".into()], &["http".into()])
            .is_ok());
        assert!(parsed
            .validate_capabilities(&["chat_completions".into()], &["http".into()])
            .is_err());
        assert!(parsed
            .validate_capabilities(&["speech_to_text".into()], &["websocket".into()])
            .is_err());
        assert!(build_instance_from_config(
            &fixture::backend(profile, "http://127.0.0.1/v1"),
            None,
            false
        )
        .is_some());
    }
    // Removed identifiers are unsupported, not aliases for the native protocol.
    // 已移除的标识符不受支持，不作为原生协议的别名。
    let removed = "asr_qwen_filetrans_http";
    assert!(matches!(ApiProfile::parse(removed), ApiProfile::Unknown(_)));
    assert!(build_instance_from_config(
        &fixture::backend(removed, "http://127.0.0.1/api/v1"),
        None,
        false,
    )
    .is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upstream_failures_are_bounded_structural_and_do_not_leak_body() {
    for (status, body, code, retryable) in [
        (
            401,
            "secret echoed by server".to_string(),
            "upstream_error",
            false,
        ),
        (429, "busy".into(), "upstream_error", true),
        (503, "unavailable".into(), "upstream_error", true),
        (302, "redirect".into(), "upstream_error", false),
        (200, "not json".into(), "invalid_response", false),
        (200, "{}".into(), "invalid_response", false),
        (200, "x".repeat(1024 * 1024 + 1), "invalid_response", false),
    ] {
        // Consume the upload before replying so the fixture tests response semantics,
        // not a server closing a connection mid-upload.
        // 回复前消费上传内容，使夹具验证响应语义，而非上传途中断开连接。
        let app = Router::new().route(
            "/v1/audio/transcriptions",
            post(move |_upload: Bytes| {
                let body = body.clone();
                async move { (StatusCode::from_u16(status).unwrap(), body) }
            }),
        );
        let (url, server) = serve(app).await;
        let adapter =
            build_instance_from_config(&fixture::backend("asr_openai_http", &url), None, false)
                .unwrap()
                .adapter;
        let error = adapter.invoke(&request(5_000)).await.unwrap_err();
        assert_eq!(error.code, code, "status={status}");
        assert_eq!(error.retryable, retryable);
        assert!(!error.message.contains("secret"));
        server.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slow_upstream_hits_deadline_and_missing_credentials_fail_closed() {
    let app = Router::new().route(
        "/v1/audio/transcriptions",
        post(|_upload: Bytes| async {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            Json(json!({"text": "too late"}))
        }),
    );
    let (url, server) = serve(app).await;
    let mut config = fixture::backend("asr_openai_http", &url);
    let adapter = build_instance_from_config(&config, None, false)
        .unwrap()
        .adapter;
    let error = adapter.invoke(&request(30)).await.unwrap_err();
    assert_eq!(error.code, "timeout");
    config.credential_ref = Some("not-configured".into());
    let adapter = build_instance_from_config(&config, None, false)
        .unwrap()
        .adapter;
    assert_eq!(
        adapter.invoke(&request(100)).await.unwrap_err().code,
        "credential_missing"
    );
    server.abort();
}

#[tokio::test]
async fn openai_file_preflight_reports_model_access_not_audio_verification() {
    use spear_next::spearlet::ai::{
        backend_assembly::backend_spec_from_config, credential_resolver::CredentialResolver,
        remote_preflight::preflight_remote_backend,
    };
    let app = Router::new().route(
        "/v1/models",
        axum::routing::get(|| async { Json(json!({"data": [{"id": "fixture-model"}]})) }),
    );
    let (url, server) = serve(app).await;
    let spec = backend_spec_from_config(&fixture::backend("asr_openai_http", &url));
    let report = preflight_remote_backend(
        &reqwest::Client::new(),
        &CredentialResolver::from_config(&SpearletConfig::default()),
        &spec,
        &["connectivity".into(), "model_access".into()],
    )
    .await;
    assert!(report.success, "{}", report.message);
    assert_eq!(report.phase, "model_access");
    assert_eq!(report.model_accessible, Some(true));
    assert!(report
        .checks
        .iter()
        .all(|c| matches!(c.name.as_str(), "connectivity" | "model_access")));
    server.abort();
}
