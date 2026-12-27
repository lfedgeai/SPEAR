//! File-ASR descriptor state and typed request options.
//! 文件 ASR 描述符状态与强类型请求选项。

use crate::spearlet::execution::ai::audio::{
    AudioFormat, QwenAsrHttpParameters, DEFAULT_TRANSCRIPTION_TIMEOUT_MS,
    MAX_TRANSCRIPTION_TIMEOUT_MS,
};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsrOptions {
    pub format: AudioFormat,
    pub backend: Option<String>,
    pub model: Option<String>,
    pub timeout_ms: Option<u64>,
    /// Optional Qwen HTTP ASR parameters, not protocol-neutral transcription options.
    /// 可选 Qwen HTTP ASR 参数，并非协议无关的通用转写选项。
    pub parameters: Option<QwenAsrHttpParameters>,
}

impl AsrOptions {
    pub fn timeout_ms(&self) -> Result<u64, i32> {
        let timeout = self.timeout_ms.unwrap_or(DEFAULT_TRANSCRIPTION_TIMEOUT_MS);
        if timeout == 0 || timeout > MAX_TRANSCRIPTION_TIMEOUT_MS {
            return Err(-libc::EINVAL);
        }
        if let Some(parameters) = &self.parameters {
            parameters.validate().map_err(|_| -libc::EINVAL)?;
        }
        Ok(timeout)
    }
}

#[derive(Default)]
pub struct AsrRequestState {
    pub audio: Vec<u8>,
    pub options: Option<AsrOptions>,
    pub sent: bool,
}

// Audio and options may contain private data; descriptor debug never dumps them.
// 音频和选项可能包含私密数据，描述符调试不输出这些内容。
impl std::fmt::Debug for AsrRequestState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AsrRequestState")
            .field("size", &self.audio.len())
            .field("sent", &self.sent)
            .finish()
    }
}
