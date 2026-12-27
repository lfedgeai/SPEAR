//! Qwen HTTP ASR contracts for temporary upload and asynchronous Filetrans jobs.
//! Qwen HTTP ASR 的临时上传与异步 Filetrans 任务契约。

mod common;

use common::file_asr as fixture;

use axum::{
    body::Bytes,
    extract::Query,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use spear_next::spearlet::{
    ai::{
        backend_assembly::{backend_spec_from_config, build_instance_from_config},
        credential_resolver::CredentialResolver,
        remote_preflight::preflight_remote_backend,
    },
    config::{AiCredentialConfig, SpearletConfig},
    execution::ai::{
        audio::{AudioFile, AudioFormat},
        backends::asr_transport::resource_client,
        ir::{AiRequest, Operation, Payload, ResultPayload, SpeechToTextPayload},
    },
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

struct Server {
    url: String,
    calls: Arc<[AtomicUsize; 4]>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn server(outcome: &'static str) -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let calls = Arc::new(std::array::from_fn(|_| AtomicUsize::new(0)));
    let upload_url = format!("{origin}/oss");
    let result_url = format!("{origin}/result");
    let submit_calls = calls.clone();
    let upload_calls = calls.clone();
    let poll_calls = calls.clone();
    let download_calls = calls.clone();
    let app = Router::new()
        .route("/api/v1/uploads", get(move |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| {
            let upload_url = upload_url.clone();
            async move {
                assert_eq!(headers["authorization"], "Bearer fixture-secret");
                assert_eq!(query["model"], "fixture-model");
                assert_eq!(query["action"], "getPolicy");
                if outcome == "policy_unavailable" {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                Json(json!({"data": {"upload_host": upload_url, "upload_dir": "temporary/audio",
                    "policy":"policy-secret", "signature":"signature-secret", "oss_access_key_id":"oss-key",
                    "x_oss_object_acl":"private", "x_oss_forbid_overwrite":"true",
                    "max_file_size_mb":100, "expire_in_seconds":300}})).into_response()
            }
        }))
        .route("/oss", post(move |headers: HeaderMap, body: Bytes| {
            let calls = upload_calls.clone();
            async move {
                calls[0].fetch_add(1, Ordering::SeqCst);
                assert!(!headers.contains_key("authorization"));
                let text = String::from_utf8_lossy(&body);
                assert!(text.contains("name=\"key\"\r\n\r\ntemporary/audio/"));
                let file = text.find("name=\"file\"").unwrap();
                assert!(text.find("name=\"success_action_status\"").unwrap() < file);
                assert!(!text[file + 11..].contains("Content-Disposition"));
                assert!(body.windows(4).any(|b| b == b"RIFF"));
                axum::http::StatusCode::OK
            }
        }))
        .route("/api/v1/services/audio/asr/transcription", post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let calls = submit_calls.clone();
            async move {
                calls[1].fetch_add(1, Ordering::SeqCst);
                assert_eq!(headers["authorization"], "Bearer fixture-secret");
                assert_eq!(headers["x-dashscope-async"], "enable");
                assert_eq!(headers["x-dashscope-ossresourceresolve"], "enable");
                assert_eq!(body["model"], "fixture-model");
                assert!(body["input"]["file_urls"][0].as_str().unwrap().starts_with("oss://temporary/audio/"));
                assert_eq!(body["parameters"]["channel_id"], json!([0]));
                if outcome == "submit_unavailable" {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                Json(json!({"output":{"task_id":"job-1","task_status":"PENDING"}})).into_response()
            }
        }))
        .route("/api/v1/tasks/job-1", get(move |headers: HeaderMap| {
            let result_url = result_url.clone();
            let calls = poll_calls.clone();
            async move {
                assert_eq!(headers["authorization"], "Bearer fixture-secret");
                let n = calls[2].fetch_add(1, Ordering::SeqCst);
                if outcome == "poll_unavailable" {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                if outcome == "pending" || (outcome == "success" && n == 0) {
                    return Json(json!({"output":{"task_status":"RUNNING"}})).into_response();
                }
                if outcome == "failed" { return Json(json!({"output":{"task_status":"FAILED","message":"secret"}})).into_response(); }
                if outcome == "unknown" { return Json(json!({"output":{"task_status":"FUTURE_STATE"}})).into_response(); }
                Json(json!({"output":{"task_status":"SUCCEEDED", "results":[{
                    "subtask_status": if outcome == "subtask_failed" { "FAILED" } else { "SUCCEEDED" },
                    "transcription_url": if outcome == "private_url" { "http://169.254.169.254/latest" } else { &result_url }
                }]}})).into_response()
            }
        }))
        .route("/result", get(move |headers: HeaderMap| {
            let calls = download_calls.clone();
            async move {
                calls[3].fetch_add(1, Ordering::SeqCst);
                assert!(!headers.contains_key("authorization"));
                if outcome == "download_unavailable" {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                Json(json!({"file_url":"oss://private", "transcripts":[{
                    "channel_id":0, "text":"final words", "sentences":[{"text":"final words","begin_time":0,"end_time":100}]
                }]})).into_response()
            }
        }));
    Server {
        url: format!("{origin}/api/v1"),
        calls,
        task: tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }),
    }
}

fn config(
    url: &str,
) -> (
    spear_next::spearlet::config::AiBackendConfig,
    CredentialResolver,
) {
    let mut backend = fixture::backend("asr_qwen_http", url);
    backend.credential_ref = Some("qwen-asr-http-test".into());
    let mut cfg = SpearletConfig::default();
    cfg.ai.credentials = vec![AiCredentialConfig {
        name: "qwen-asr-http-test".into(),
        kind: "env".into(),
        api_key_env: "QWEN_ASR_HTTP_TEST_KEY".into(),
    }];
    let resolver = CredentialResolver::from_config_with_env(
        &cfg,
        &HashMap::from([("QWEN_ASR_HTTP_TEST_KEY".into(), "fixture-secret".into())]),
    );
    (backend, resolver)
}

fn request(timeout: u64) -> AiRequest {
    AiRequest {
        version: 1,
        request_id: "qwen-asr-http-contract".into(),
        operation: Operation::SpeechToText,
        meta: Default::default(),
        routing: Default::default(),
        requirements: Default::default(),
        extra: Default::default(),
        timeout_ms: Some(timeout),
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

#[tokio::test]
async fn upload_submit_poll_download_preserves_identity_and_timestamps() {
    let server = server("success").await;
    let (cfg, resolver) = config(&server.url);
    let instance = build_instance_from_config(&cfg, Some(&resolver), false).unwrap();
    let response = instance.adapter.invoke(&request(10_000)).await.unwrap();
    let ResultPayload::Payload(value) = response.result else {
        panic!("expected payload");
    };
    assert_eq!(value["text"], "final words");
    assert_eq!(value["transcripts"][0]["sentences"][0]["end_time"], 100);
    assert!(!value.to_string().contains("oss://"));
    let metadata = response.backend_meta.unwrap();
    assert_eq!(metadata.api_profile.as_deref(), Some("asr_qwen_http"));
    assert_eq!(metadata.provider_name.as_deref(), Some("my-audio-gateway"));
    assert_eq!(
        server
            .calls
            .iter()
            .map(|n| n.load(Ordering::SeqCst))
            .collect::<Vec<_>>(),
        [1, 1, 2, 1]
    );
}

#[tokio::test]
async fn failed_subtasks_unknown_states_and_private_results_are_not_success() {
    for (outcome, code) in [
        ("failed", "transcription_failed"),
        ("subtask_failed", "transcription_failed"),
        ("unknown", "invalid_response"),
        ("private_url", "unsafe_resource_url"),
    ] {
        let server = server(outcome).await;
        let (cfg, resolver) = config(&server.url);
        let instance = build_instance_from_config(&cfg, Some(&resolver), false).unwrap();
        let error = instance.adapter.invoke(&request(5000)).await.unwrap_err();
        assert_eq!(error.code, code);
        assert!(!error.message.contains("secret"));
        assert_eq!(server.calls[1].load(Ordering::SeqCst), 1);
        assert_eq!(server.calls[3].load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn retryability_stops_at_the_billable_submission_boundary() {
    // Pre-submit failures may be retried; later failures must not suggest a new paid task.
    // 提交前失败可以重试；后续失败不能建议创建新的付费任务。
    for (outcome, retryable, counts) in [
        ("policy_unavailable", true, [0, 0, 0, 0]),
        ("submit_unavailable", false, [1, 1, 0, 0]),
        ("poll_unavailable", false, [1, 1, 1, 0]),
        ("download_unavailable", false, [1, 1, 1, 1]),
    ] {
        let server = server(outcome).await;
        let (cfg, resolver) = config(&server.url);
        let instance = build_instance_from_config(&cfg, Some(&resolver), false).unwrap();
        let error = instance.adapter.invoke(&request(5000)).await.unwrap_err();
        assert_eq!(error.code, "upstream_error", "{outcome}");
        assert_eq!(error.retryable, retryable, "{outcome}");
        assert!(
            error.message.contains("503"),
            "{outcome}: {}",
            error.message
        );
        assert_eq!(
            server
                .calls
                .iter()
                .map(|n| n.load(Ordering::SeqCst))
                .collect::<Vec<_>>(),
            counts,
            "{outcome}"
        );
    }
}

#[tokio::test]
async fn deadline_drops_polling_without_resubmission() {
    let server = server("pending").await;
    let (cfg, resolver) = config(&server.url);
    let instance = build_instance_from_config(&cfg, Some(&resolver), false).unwrap();
    assert_eq!(
        instance
            .adapter
            .invoke(&request(200))
            .await
            .unwrap_err()
            .code,
        "timeout"
    );
    assert_eq!(server.calls[1].load(Ordering::SeqCst), 1);
    assert_eq!(server.calls[2].load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn preflight_checks_upload_permission_without_uploading_or_claiming_transcription() {
    let server = server("success").await;
    let (cfg, resolver) = config(&server.url);
    let spec = backend_spec_from_config(&cfg);
    let report = preflight_remote_backend(&reqwest::Client::new(), &resolver, &spec, &[]).await;
    assert!(report.success, "{}", report.message);
    assert_eq!(report.phase, "upload_authorization");
    assert_eq!(report.model_accessible, None);
    let report = preflight_remote_backend(
        &reqwest::Client::new(),
        &resolver,
        &spec,
        &["model_access".into()],
    )
    .await;
    assert!(!report.success);
    assert!(server.calls.iter().all(|n| n.load(Ordering::SeqCst) == 0));
}

#[tokio::test]
async fn external_resource_urls_reject_private_addresses_credentials_and_redirect_schemes() {
    for url in [
        "http://example.com/a",
        "https://127.0.0.1/a",
        "https://[::1]/a",
        "https://user:pass@example.com/a",
        "file:///tmp/a",
    ] {
        assert!(
            resource_client(url, "https://api.example.com/api/v1")
                .await
                .is_err(),
            "{url}"
        );
    }
}
