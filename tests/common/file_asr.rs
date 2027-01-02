//! Shared valid WAV fixture and explicit file-ASR configuration.
//! 共享合法 WAV 夹具与显式文件 ASR 配置。

use spear_next::spearlet::config::{AiBackendConfig, SpearletConfig};
use spear_next::spearlet::execution::host_api::DefaultHostApi;
use spear_next::spearlet::execution::runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType};

pub fn wav() -> Vec<u8> {
    // Wrap the existing 16 kHz mono PCM fixture without transcoding or new assets.
    // 将已有的 16 kHz 单声道 PCM 夹具封装为 WAV，不转码或新增二进制资源。
    let pcm = include_bytes!("../fixtures/qwen_live_e2e_hello.pcm");
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&16000_u32.to_le_bytes());
    out.extend_from_slice(&32000_u32.to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

pub fn backend(profile: &str, url: &str) -> AiBackendConfig {
    AiBackendConfig {
        name: profile.into(),
        api_profile: profile.into(),
        provider_name: Some("my-audio-gateway".into()),
        hosting: Some("remote".into()),
        base_url: url.into(),
        model: Some("fixture-model".into()),
        ops: vec!["speech_to_text".into()],
        transports: vec!["http".into()],
        ..Default::default()
    }
}

pub fn host(cfg: SpearletConfig) -> DefaultHostApi {
    DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        spearlet_config: Some(cfg),
        settings: Default::default(),
        global_environment: Default::default(),
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
}

/// Exercise the request FD lifecycle without hiding submission errors.
/// 验证请求 FD 生命周期，不隐藏提交错误。
pub fn submit(host: &DefaultHostApi, audio: Vec<u8>, options: &[u8]) -> Result<i32, i32> {
    let fd = host.asr_create();
    if fd < 0 {
        return Err(fd);
    }
    let result = (|| {
        let rc = host.asr_ctl(fd, 1, options);
        if rc < 0 {
            return Err(rc);
        }
        let rc = host.asr_write(fd, &audio);
        if rc < 0 {
            return Err(rc);
        }
        host.asr_send(fd, 0)
    })();
    assert_eq!(host.asr_close(fd), 0);
    result
}
