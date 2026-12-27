//! Request/response lifecycle, readiness and cancellation contracts.
//! 请求/响应生命周期、就绪与取消契约。

mod common;

use common::file_asr as fixture;

use axum::{body::Bytes, routing::post, Json, Router};
use serde_json::json;
use spear_next::spearlet::{
    config::SpearletConfig,
    execution::hostcall::{
        fd_table::{EP_CTL_ADD, FD_CTL_SET_FLAGS},
        types::PollEvents,
    },
};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn send_returns_before_completion_and_epoll_recv_never_resubmits() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/audio/transcriptions",
        post({
            let gate = gate.clone();
            let calls = calls.clone();
            move |_body: Bytes| {
                let gate = gate.clone();
                let calls = calls.clone();
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    gate.notified().await;
                    Json(json!({"text":"ready"}))
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![fixture::backend(
        "asr_openai_http",
        &format!("http://{}/v1", listener.local_addr().unwrap()),
    )];
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    tokio::task::spawn_blocking(move || {
        let host = fixture::host(cfg);
        let request = host.asr_create();
        assert_eq!(
            host.asr_ctl(request, 1, br#"{"format":"wav","timeout_ms":5000}"#),
            0
        );
        let audio = fixture::wav();
        for bytes in audio.chunks(1024) {
            assert_eq!(host.asr_write(request, bytes), bytes.len() as i32);
        }
        let response = host.asr_send(request, 0).unwrap();
        assert_eq!(host.asr_send(request, 0), Err(-libc::EALREADY));
        assert_eq!(host.asr_write(request, b"x"), -libc::EALREADY);
        assert_eq!(
            host.asr_ctl(request, 1, br#"{"format":"wav"}"#),
            -libc::EALREADY
        );
        assert_eq!(host.asr_close(request), 0);
        host.spear_fd_ctl(
            response,
            FD_CTL_SET_FLAGS,
            Some(br#"{"set":["O_NONBLOCK"]}"#),
        )
        .unwrap();
        assert_eq!(host.asr_recv(response), Err(-libc::EAGAIN));
        let ep = host.spear_ep_create();
        assert_eq!(
            host.spear_ep_ctl(ep, EP_CTL_ADD, response, PollEvents::IN.bits() as i32),
            0
        );
        gate.notify_one();
        let ready = host.spear_ep_wait_ready(ep, 5000).unwrap();
        assert!(ready
            .iter()
            .any(|&(fd, mask)| fd == response && mask & 1 != 0));
        let first = host.asr_recv(response).unwrap();
        assert_eq!(first, host.asr_recv(response).unwrap());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&first).unwrap()["text"],
            "ready"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(host.asr_close(response), 0);
        assert_eq!(host.asr_recv(response), Err(-libc::EBADF));
        assert_eq!(host.spear_ep_close(ep), 0);
    })
    .await
    .unwrap();
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_response_wakes_blocking_reader_and_timeout_preserves_error() {
    let app = Router::new().route(
        "/v1/audio/transcriptions",
        post(|_body: Bytes| async {
            tokio::time::sleep(Duration::from_secs(10)).await;
            Json(json!({"text":"late"}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![fixture::backend(
        "asr_openai_http",
        &format!("http://{}/v1", listener.local_addr().unwrap()),
    )];
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let host = fixture::host(cfg);
    let fd = fixture::submit(&host, fixture::wav(), br#"{"format":"wav"}"#).unwrap();
    let reader = host.clone();
    let waiting = tokio::task::spawn_blocking(move || reader.asr_recv(fd));
    assert_eq!(host.asr_close(fd), 0);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .unwrap()
            .unwrap(),
        Err(-libc::EBADF)
    );
    // Race scoped teardown against readers, as reused WasmEdge imports can do.
    // 模拟复用 WasmEdge import 的 scope 清理与读取并发。
    for n in 0..16 {
        host.set_scoped_execution_id(Some(format!("asr-reader-scope-{n}")));
        let fd = fixture::submit(&host, fixture::wav(), br#"{"format":"wav"}"#).unwrap();
        let reader = host.clone();
        let waiting = tokio::task::spawn_blocking(move || reader.asr_recv(fd));
        let scope = host.execution_scope_handle();
        let closing = tokio::task::spawn_blocking(move || scope.write().finish());
        let (read_result, tasks) = tokio::time::timeout(Duration::from_secs(2), async {
            (waiting.await.unwrap(), closing.await.unwrap())
        })
        .await
        .unwrap();
        tasks.shutdown().await;
        assert_eq!(read_result, Err(-libc::EBADF));
    }
    host.set_scoped_execution_id(Some("asr-timeout-scope".into()));
    let result = tokio::task::spawn_blocking(move || {
        let fd = fixture::submit(
            &host,
            fixture::wav(),
            br#"{"format":"wav","timeout_ms":30}"#,
        )
        .unwrap();
        let result: serde_json::Value =
            serde_json::from_slice(&host.asr_recv(fd).unwrap()).unwrap();
        assert_eq!(host.asr_close(fd), 0);
        result
    })
    .await
    .unwrap();
    assert_eq!(result["error"]["code"], "timeout");
    assert!(result["error"]["retryable"].is_boolean());
    server.abort();
}

#[test]
fn request_bounds_are_cumulative_and_failed_configuration_does_not_mutate() {
    let host = fixture::host(SpearletConfig::default());
    let request = host.asr_create();
    assert_eq!(host.asr_send(request, 1), Err(-libc::EINVAL));
    assert_eq!(host.asr_send(request, 0), Err(-libc::EINVAL));
    assert_eq!(host.asr_recv(request), Err(-libc::EBADF));
    assert_eq!(host.asr_ctl(request, 1, br#"{"format":"wav"}"#), 0);
    assert_eq!(
        host.asr_ctl(request, 1, br#"{"format":"wav","unexpected":1}"#),
        -libc::EINVAL
    );
    assert_eq!(host.asr_ctl(request, 99, br#"{}"#), -libc::EINVAL);
    let max = spear_next::spearlet::execution::ai::audio::MAX_AUDIO_BYTES;
    let mut audio = fixture::wav();
    audio.resize(max, 0);
    assert_eq!(host.asr_write(request, &audio), max as i32);
    assert_eq!(host.asr_write(request, b"x"), -libc::EFBIG);
    let response = host.asr_send(request, 0).unwrap();
    assert_eq!(host.asr_close(response), 0);
    assert_eq!(host.asr_close(request), 0);
}

#[test]
fn reused_execution_scope_closes_asr_descriptors() {
    let host = fixture::host(SpearletConfig::default());
    host.set_scoped_execution_id(Some("file-asr-execution-one".into()));
    let request = host.asr_create();
    assert_eq!(host.asr_ctl(request, 1, br#"{"format":"wav"}"#), 0);
    assert!(host.asr_write(request, &fixture::wav()) > 0);
    let response = host.asr_send(request, 0).unwrap();
    host.execution_scope_handle().write().finish();
    // Teardown rejects late requests until another execution explicitly begins.
    // 清理后拒绝迟到请求，直到显式开始下一次执行。
    assert_eq!(host.asr_create(), -libc::ECANCELED);
    host.set_scoped_execution_id(Some("file-asr-execution-two".into()));
    assert!(host.asr_create() >= 0);
    assert_eq!(host.asr_write(request, b"private"), -libc::EBADF);
    assert_eq!(host.asr_recv(response), Err(-libc::EBADF));
}

#[test]
fn filetrans_parameters_do_not_route_to_synchronous_backend() {
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![fixture::backend("asr_openai_http", "http://127.0.0.1:1/v1")];
    let host = fixture::host(cfg);
    let response = fixture::submit(
        &host,
        fixture::wav(),
        br#"{"format":"wav","parameters":{"diarization_enabled":true}}"#,
    )
    .unwrap();
    let result: serde_json::Value =
        serde_json::from_slice(&host.asr_recv(response).unwrap()).unwrap();
    assert_eq!(result["error"]["code"], "no_candidate_backend");
    assert_eq!(host.asr_close(response), 0);
}

#[test]
fn final_table_release_cancels_pending_work() {
    use spear_next::spearlet::execution::hostcall::{
        fd_table::FdTable,
        response::ResponseState,
        types::{FdEntry, FdFlags, FdInner, FdKind},
    };
    let state = Arc::new(ResponseState::default());
    let table = Arc::new(FdTable::new(1000));
    table.alloc(FdEntry {
        kind: FdKind::AsrResponse,
        flags: FdFlags::EMPTY,
        poll_mask: PollEvents::EMPTY,
        watchers: Default::default(),
        closed: false,
        inner: FdInner::AsrResponse(state.clone()),
    });
    // A completion worker can briefly outlive the last host reference.
    // 完成工作线程可能短暂超过最后一个 host 引用的寿命。
    let worker = Arc::downgrade(&table).upgrade().unwrap();
    drop(table);
    assert!(!state.cancel.is_cancelled());
    drop(worker);
    assert!(state.cancel.is_cancelled());
}
