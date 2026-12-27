//! Opt-in real file transcription using the existing speech fixture.
//! 显式启用的真实文件转写测试，复用现有语音夹具。

mod common;

use common::file_asr as fixture;

use spear_next::spearlet::config::{AiCredentialConfig, SpearletConfig};

fn run(
    profile: &str,
    provider: &str,
    key_env: &str,
    base_url: &str,
    model: &str,
    env_prefix: &str,
) {
    if std::env::var("SPEAR_RUN_LIVE_TESTS").as_deref() != Ok("1") {
        eprintln!("file ASR live verification not requested; set SPEAR_RUN_LIVE_TESTS=1");
        return;
    }
    assert!(
        std::env::var(key_env).is_ok_and(|v| !v.trim().is_empty()),
        "live ASR explicitly requested but {key_env} is missing"
    );
    let url = std::env::var(format!("{env_prefix}_BASE_URL")).unwrap_or_else(|_| base_url.into());
    let model = std::env::var(format!("{env_prefix}_MODEL")).unwrap_or_else(|_| model.into());
    let mut backend = fixture::backend(profile, &url);
    backend.provider_name = Some(provider.into());
    backend.model = Some(model);
    backend.credential_ref = Some("file-asr-live".into());
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![backend];
    cfg.ai.credentials = vec![AiCredentialConfig {
        name: "file-asr-live".into(),
        kind: "env".into(),
        api_key_env: key_env.into(),
    }];
    let host = fixture::host(cfg);
    let fd = fixture::submit(
        &host,
        fixture::wav(),
        br#"{"format":"wav","timeout_ms":180000}"#,
    )
    .expect("ASR hostcall");
    let bytes = host.asr_recv(fd).expect("read result");
    assert_eq!(host.asr_close(fd), 0);
    let result: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(
        result.get("error").is_none(),
        "file ASR failed: {:?}",
        result.get("error")
    );
    assert!(
        !result["text"].as_str().unwrap_or("").trim().is_empty(),
        "missing final transcript"
    );
    assert_eq!(result["_backend"]["provider_name"], provider);
    assert_eq!(result["_backend"]["api_profile"], profile);
    // Report completion without recording secrets or recorded speech.
    // 只报告完成，不记录密钥或录音转写内容。
    eprintln!("{profile}: non-empty final file transcript received");
}

#[test]
fn openai_file_transcription_completes() {
    run(
        "asr_openai_http",
        "openai",
        "OPENAI_API_KEY",
        "https://api.openai.com/v1",
        "gpt-transcribe",
        "FILE_ASR_OPENAI",
    );
}

#[test]
fn qwen_filetrans_temporary_upload_completes() {
    run(
        "asr_qwen_http",
        "qwen",
        "DASHSCOPE_API_KEY",
        "https://cn-beijing.maas.qianwenaiapi.com/api/v1",
        "qwen-audio-3.0-asr-flash-filetrans",
        "FILE_ASR_QWEN",
    );
}
