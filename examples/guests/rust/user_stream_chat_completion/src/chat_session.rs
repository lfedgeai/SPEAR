//! Downstream chat completion helper for the Rust user-stream chat sample.
//! Rust 版 user-stream chat completion 示例的下游对话辅助模块。

use serde_json::json;
use spear_wasm_helper::chat_response::extract_non_empty_display_or_error_text;
use spear_wasm::{cchat_close, cchat_recv_alloc, ChatRequestContext, Fd, SpearError};

use crate::config::CHAT_TIMEOUT_MS;
use crate::transcript::ChatTranscript;

pub fn send_chat_completion(
    transcript: &ChatTranscript,
    prompt: &str,
    model: Option<&str>,
) -> Result<Option<String>, SpearError> {
    let mut request_ctx = ChatRequestContext::create()?;
    let result =
        send_chat_completion_with_request_context(&mut request_ctx, transcript, prompt, model);
    let close_result = request_ctx.close();
    match (result, close_result) {
        (Ok(text), Ok(())) => Ok(text),
        (Err(err), _) => Err(err),
        (Ok(_), Err(err)) => Err(err),
    }
}

fn send_chat_completion_with_request_context(
    request_ctx: &mut ChatRequestContext,
    transcript: &ChatTranscript,
    prompt: &str,
    model: Option<&str>,
) -> Result<Option<String>, SpearError> {
    transcript.write_request_messages(request_ctx, prompt)?;
    request_ctx.set_param_json(&timeout_param_json())?;
    if let Some(model_name) = normalized_model(model) {
        request_ctx.set_param_json(&model_param_json(model_name))?;
    }
    let response_fd = request_ctx.send_default()?;
    let response = recv_response_text(response_fd);
    let close_result = cchat_close(response_fd);
    match (response, close_result) {
        (Ok(text), Ok(())) => Ok(text),
        (Err(err), _) => Err(err),
        (Ok(_), Err(err)) => Err(err),
    }
}

fn recv_response_text(response_fd: Fd) -> Result<Option<String>, SpearError> {
    let bytes = cchat_recv_alloc(response_fd)?;
    let raw = String::from_utf8_lossy(&bytes).into_owned();
    Ok(extract_non_empty_display_or_error_text(&raw))
}

fn timeout_param_json() -> String {
    json!({
        "key": "timeout_ms",
        "value": CHAT_TIMEOUT_MS,
    })
    .to_string()
}

fn model_param_json(model: &str) -> String {
    json!({
        "key": "model",
        "value": model,
    })
    .to_string()
}

fn normalized_model(model: Option<&str>) -> Option<&str> {
    model.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_json_uses_expected_value() {
        let json = timeout_param_json();
        assert!(json.contains("\"timeout_ms\""));
        assert!(json.contains("30000"));
    }

    #[test]
    fn model_json_uses_trimmed_value() {
        let model = normalized_model(Some("  deepseek-v4-pro  ")).unwrap();
        let json = model_param_json(model);
        assert!(json.contains("\"model\""));
        assert!(json.contains("deepseek-v4-pro"));
    }

    #[test]
    fn normalized_model_rejects_blank_values() {
        assert_eq!(normalized_model(None), None);
        assert_eq!(normalized_model(Some("   ")), None);
    }

    #[test]
    fn recv_response_helper_treats_blank_assistant_content_as_none() {
        let raw = r#"{"choices":[{"message":{"content":"  ","tool_calls":[]}}]}"#;
        assert_eq!(extract_non_empty_display_or_error_text(raw), None);
    }

    #[test]
    fn recv_response_helper_surfaces_backend_error_message() {
        let raw =
            r#"{"error":{"message":"no candidate backend for model=\"hi\": available_models=[\"qwen4-max\"]"}}"#;
        assert_eq!(
            extract_non_empty_display_or_error_text(raw).as_deref(),
            Some("error: no candidate backend for model=\"hi\": available_models=[\"qwen4-max\"]")
        );
    }
}
