//! Execute file-ASR ABI contracts inside the configured WASM engine.
//! 在配置的 WASM 引擎内执行文件 ASR ABI 契约。

use super::{
    assert_contract_log_contains, rt_cfg, run_contract_module, wat_data_bytes,
    ExecutionContractGuard, WasmRuntime,
};
use crate::spearlet::config::{AiBackendConfig, SpearletConfig};
use axum::{routing::post, Json, Router};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn file_transcription_abi_preserves_cached_response_and_bounds() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let app = Router::new().route(
        "/v1/audio/transcriptions",
        post(move || {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                Json(serde_json::json!({"text": "wasm transcription"}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut config = SpearletConfig::default();
    config.ai.backends = vec![AiBackendConfig {
        name: "wasm-file-asr".into(),
        api_profile: "asr_openai_http".into(),
        provider_name: Some("custom-speech-gateway".into()),
        hosting: Some("remote".into()),
        base_url,
        model: Some("test-model".into()),
        ops: vec!["speech_to_text".into()],
        transports: vec!["http".into()],
        ..Default::default()
    }];
    let mut runtime_config = rt_cfg();
    runtime_config.spearlet_config = Some(config);
    let runtime = WasmRuntime::new(&runtime_config).unwrap();
    let execution = ExecutionContractGuard::new("file-asr-abi");
    // Valid mono PCM WAV with one silent sample.
    // 包含一个静音采样的合法单声道 PCM WAV。
    let audio = b"RIFF\x26\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80\x3e\x00\x00\x00\x7d\x00\x00\x02\x00\x10\x00data\x02\x00\x00\x00\x00\x00";
    let options = br#"{"format":"wav","timeout_ms":5000}"#;
    let message = "file-asr-abi-ok";
    let wat = format!(
        r#"(module
      (import "spear" "asr_create" (func $create (result i32)))
      (import "spear" "asr_write" (func $write (param i32 i32 i32) (result i32)))
      (import "spear" "asr_ctl" (func $ctl (param i32 i32 i32 i32) (result i32)))
      (import "spear" "asr_send" (func $send (param i32 i32) (result i32)))
      (import "spear" "asr_recv" (func $recv (param i32 i32 i32) (result i32)))
      (import "spear" "asr_close" (func $close (param i32) (result i32)))
      (import "spear" "log" (func $log (param i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 128) "{audio}")
      (data (i32.const 256) "{options}")
      (data (i32.const 512) "{message_data}")
      (func (export "main") (local $fd i32) (local $request i32)
        ;; Reject size before reading guest memory or sending HTTP.
        ;; 读取 guest 内存或发送 HTTP 前拒绝超限长度。
        (local.set $request (call $create))
        (if (i32.ne (call $write (local.get $request) (i32.const 128) (i32.const 6291457)) (i32.const -22)) (then unreachable))
        (i32.store (i32.const 1000) (i32.const {options_len}))
        (if (i32.ne (call $ctl (local.get $request) (i32.const 1) (i32.const 256) (i32.const 1000)) (i32.const 0)) (then unreachable))
        (if (i32.ne (call $write (local.get $request) (i32.const 128) (i32.const {audio_len})) (i32.const {audio_len})) (then unreachable))
        (local.set $fd (call $send (local.get $request) (i32.const 0)))
        (if (i32.ne (call $close (local.get $request)) (i32.const 0)) (then unreachable))
        (if (i32.lt_s (local.get $fd) (i32.const 0)) (then unreachable))
        (i32.store (i32.const 1000) (i32.const 1))
        (if (i32.ne (call $recv (local.get $fd) (i32.const 2048) (i32.const 1000)) (i32.const -28)) (then unreachable))
        (i32.store (i32.const 1000) (i32.const 4096))
        (if (i32.le_s (call $recv (local.get $fd) (i32.const 2048) (i32.const 1000)) (i32.const 0)) (then unreachable))
        (if (i32.ne (i32.load8_u (i32.const 2048)) (i32.const 123)) (then unreachable))
        (if (i32.ne (call $close (local.get $fd)) (i32.const 0)) (then unreachable))
        (if (i32.ne (call $recv (local.get $fd) (i32.const 2048) (i32.const 1000)) (i32.const -9)) (then unreachable))
        (drop (call $log (i32.const 2) (i32.const 512) (i32.const {message_len})))
      )
    )"#,
        audio = wat_data_bytes(audio),
        options = wat_data_bytes(options),
        message_data = wat_data_bytes(message.as_bytes()),
        audio_len = audio.len(),
        options_len = options.len(),
        message_len = message.len()
    );
    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .unwrap();
    assert_contract_log_contains(execution.execution_id(), message);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}
