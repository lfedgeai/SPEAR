//! Shared session acknowledgement and audio encoding for the implemented protocols.
//! 已实现协议共用的会话确认和音频编码。

use base64::Engine;

pub fn audio_append(audio: &[u8]) -> String {
    serde_json::json!({
        "type": "input_audio_buffer.append",
        "audio": base64::engine::general_purpose::STANDARD.encode(audio),
    })
    .to_string()
}

pub fn session_acknowledged(event: &serde_json::Value) -> Result<bool, String> {
    match event["type"].as_str() {
        Some("session.updated" | "transcription_session.updated") => Ok(true),
        Some("error") => Err(event["error"]["message"]
            .as_str()
            .unwrap_or("session rejected")
            .into()),
        _ => Ok(false),
    }
}
