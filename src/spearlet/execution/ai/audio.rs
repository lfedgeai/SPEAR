//! Bounded, caller-owned file audio. No host paths or arbitrary URLs are fetched.
//! 有界且由调用方持有的文件音频，不读取宿主路径或任意 URL。

use serde::{Deserialize, Serialize};
use std::fmt;

use super::ir::{CanonicalError, Operation};

// Bound per-request buffered audio independently of upstream upload limits.
// 独立于上游上传限制，为每个请求的音频缓冲设置上限。
pub const MAX_AUDIO_BYTES: usize = 6 * 1024 * 1024;
pub const MAX_TRANSCRIPTION_TIMEOUT_MS: u64 = 1_800_000;
pub const DEFAULT_TRANSCRIPTION_TIMEOUT_MS: u64 = 120_000;

/// Typed Qwen HTTP ASR options for Filetrans; unrelated parameters are rejected.
/// 用于 Filetrans 的强类型 Qwen HTTP ASR 选项，拒绝无关参数。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QwenAsrHttpParameters {
    pub channel_id: Option<Vec<u32>>,
    pub diarization_enabled: Option<bool>,
    pub speaker_count: Option<u32>,
}

impl QwenAsrHttpParameters {
    pub fn validate(&self) -> Result<(), CanonicalError> {
        if self
            .channel_id
            .as_ref()
            .is_some_and(|v| v.is_empty() || v.len() > 2 || v.iter().any(|n| *n > 1))
            || self
                .speaker_count
                .is_some_and(|n| !(2..=100).contains(&n) || self.diarization_enabled != Some(true))
        {
            return Err(asr_error(
                "invalid_request",
                "invalid Filetrans parameters",
                false,
            ));
        }
        Ok(())
    }

    pub fn wire_value(&self) -> serde_json::Value {
        let mut value =
            serde_json::json!({"channel_id": self.channel_id.clone().unwrap_or_else(|| vec![0])});
        if let Some(enabled) = self.diarization_enabled {
            value["diarization_enabled"] = enabled.into();
        }
        if let Some(count) = self.speaker_count {
            value["speaker_count"] = count.into();
        }
        value
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioFormat {
    Wav,
    Mp3,
    Flac,
}

impl AudioFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Wav => "audio/wav",
            Self::Mp3 => "audio/mpeg",
            Self::Flac => "audio/flac",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioFile {
    pub format: AudioFormat,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for AudioFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print recorded audio in diagnostic logs.
        // 不在诊断日志中打印录音内容。
        f.debug_struct("AudioFile")
            .field("format", &self.format)
            .field("size_bytes", &self.bytes.len())
            .finish()
    }
}

impl AudioFile {
    pub fn validate(&self) -> Result<(), CanonicalError> {
        if self.bytes.is_empty() || self.bytes.len() > MAX_AUDIO_BYTES {
            return Err(asr_error(
                "invalid_audio",
                "audio must contain 1..=6291456 bytes",
                false,
            ));
        }
        let valid = match self.format {
            AudioFormat::Wav => {
                self.bytes.starts_with(b"RIFF") && self.bytes.get(8..12) == Some(b"WAVE")
            }
            AudioFormat::Flac => self.bytes.starts_with(b"fLaC"),
            AudioFormat::Mp3 => {
                self.bytes.starts_with(b"ID3")
                    || (self.bytes.len() >= 2
                        && self.bytes[0] == 0xff
                        && self.bytes[1] & 0xe0 == 0xe0)
            }
        };
        if !valid {
            return Err(asr_error(
                "invalid_audio",
                "audio header does not match its format",
                false,
            ));
        }
        Ok(())
    }
}

pub fn asr_error(code: &str, message: &str, retryable: bool) -> CanonicalError {
    CanonicalError {
        code: code.into(),
        message: message.into(),
        retryable,
        operation: Some(Operation::SpeechToText),
    }
}
