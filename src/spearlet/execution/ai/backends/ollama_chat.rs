use serde_json::{json, Value};
use std::time::Duration;

use crate::spearlet::execution::ai::backends::http_json::{
    build_backend_response_metadata, build_json_payload_response, ensure_chat_operation,
    filtered_chat_params, insert_tools_if_any, join_url, parse_json_response_body, post_json,
    require_non_empty_field, upstream_status_error,
};
use crate::spearlet::execution::ai::backends::BackendAdapter;
use crate::spearlet::execution::ai::ir::{AiRequest, CanonicalError, Operation, Payload};

pub struct OllamaChatBackendAdapter {
    name: String,
    provider_name: Option<String>,
    api_profile: Option<String>,
    base_url: String,
    fixed_model: Option<String>,
}

impl OllamaChatBackendAdapter {
    pub fn new(
        name: impl Into<String>,
        base_url: impl Into<String>,
        fixed_model: Option<String>,
    ) -> Self {
        Self {
            name: name.into(),
            provider_name: None,
            api_profile: Some("ollama_chat".to_string()),
            base_url: base_url.into(),
            fixed_model,
        }
    }

    /// Vendor identity comes from configuration, not the Ollama wire protocol.
    /// 厂商身份来自配置，不从 Ollama 线协议推断。
    pub fn with_backend_identity(
        mut self,
        provider_name: Option<String>,
        api_profile: Option<String>,
    ) -> Self {
        self.provider_name = normalize_optional_string(provider_name);
        self.api_profile = normalize_optional_string(api_profile);
        self
    }

    fn build_chat_body(&self, req: &AiRequest) -> Result<Value, CanonicalError> {
        let Payload::ChatCompletions(p) = &req.payload else {
            return Err(CanonicalError {
                code: "invalid_request".to_string(),
                message: "expected chat_completions payload".to_string(),
                retryable: false,
                operation: Some(req.operation.clone()),
            });
        };

        let model = self
            .fixed_model
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| p.model.clone());

        let messages = p
            .messages
            .iter()
            .map(|m| {
                let content = if let Some(s) = m.content.as_str() {
                    s.to_string()
                } else {
                    serde_json::to_string(&m.content).unwrap_or_default()
                };
                json!({
                    "role": m.role,
                    "content": content,
                })
            })
            .collect::<Vec<_>>();

        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": false,
        });

        if let Some(obj) = body.as_object_mut() {
            insert_tools_if_any(obj, &p.tools);
            let options = filtered_chat_params(&p.params);
            if !options.is_empty() {
                obj.insert("options".to_string(), Value::Object(options));
            }
        }

        Ok(body)
    }

    fn to_openai_chat_completion(
        &self,
        req: &AiRequest,
        model: String,
        assistant_content: String,
    ) -> Value {
        json!({
            "id": req.request_id,
            "object": "chat.completion",
            "created": chrono::Utc::now().timestamp(),
            "model": model,
            "choices": [
                {
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": assistant_content,
                    },
                    "finish_reason": "stop",
                }
            ]
        })
    }

    fn extract_error_message(v: &Value) -> Option<String> {
        v.get("error")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
    }
}

impl BackendAdapter for OllamaChatBackendAdapter {
    fn name(&self) -> &str {
        &self.name
    }

    fn invoke<'a>(&'a self, req: &'a AiRequest) -> super::InvocationFuture<'a> {
        Box::pin(async move {
            ensure_chat_operation(req, "ollama_chat supports chat_completions only")?;

            let body_json = self.build_chat_body(req)?;
            let model = body_json
                .get("model")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let model = require_non_empty_field(req.operation.clone(), &model, "model")?;

            let body_bytes = serde_json::to_vec(&body_json).map_err(|e| CanonicalError {
                code: "serialization".to_string(),
                message: e.to_string(),
                retryable: false,
                operation: Some(req.operation.clone()),
            })?;

            let url = join_url(&self.base_url, "api/chat");
            let timeout = req.timeout_ms.map(Duration::from_millis);
            let resp =
                post_json(Operation::ChatCompletions, url, body_bytes, timeout, None).await?;

            let status_u16 = resp.status as u16;
            let ok = (200..300).contains(&status_u16);
            let parsed = parse_json_response_body(req.operation.clone(), resp.status, &resp.body)?;

            if !ok {
                let extra = Self::extract_error_message(&parsed);
                return Err(upstream_status_error(
                    req.operation.clone(),
                    resp.status,
                    extra,
                ));
            }

            let assistant_content = parsed
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_str())
                .unwrap_or("")
                .to_string();
            let openai_like = self.to_openai_chat_completion(req, model.clone(), assistant_content);
            let backend_meta = build_backend_response_metadata(
                &self.name,
                self.provider_name.as_deref(),
                self.api_profile.as_deref(),
                openai_like.get("model").and_then(|value| value.as_str()),
                Some(&self.base_url),
                None,
            );

            Ok(build_json_payload_response(
                req,
                &self.name,
                openai_like,
                resp.body,
                Some(backend_meta),
            ))
        })
    }
}

fn normalize_optional_string(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spearlet::execution::ai::ir::ResultPayload;
    use axum::{routing::post, Json, Router};
    use serde_json::json;
    use std::collections::HashMap;
    use tokio::net::TcpListener;

    fn chat_req(model: &str) -> AiRequest {
        use crate::spearlet::execution::ai::ir::{
            ChatCompletionsPayload, ChatMessage, RoutingHints,
        };

        AiRequest {
            version: 1,
            request_id: "r1".to_string(),
            operation: Operation::ChatCompletions,
            meta: HashMap::new(),
            routing: RoutingHints::default(),
            requirements: Default::default(),
            timeout_ms: None,
            payload: Payload::ChatCompletions(ChatCompletionsPayload {
                model: model.to_string(),
                messages: vec![ChatMessage {
                    role: "user".to_string(),
                    content: Value::String("hi".to_string()),
                    tool_call_id: None,
                    tool_calls: None,
                    name: None,
                }],
                tools: vec![],
                params: HashMap::new(),
            }),
            extra: HashMap::new(),
        }
    }

    async fn start_mock_chat() -> String {
        let app = Router::new().route(
            "/api/chat",
            post(|Json(_v): Json<Value>| async move {
                Json(json!({
                    "model": "llama3",
                    "message": {"role": "assistant", "content": "ok"},
                    "done": true
                }))
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{}", addr)
    }

    #[tokio::test]
    async fn test_missing_model_is_error() {
        let adapter = OllamaChatBackendAdapter::new("o", "http://127.0.0.1:11434", None);
        let mut req = chat_req("");
        if let Payload::ChatCompletions(p) = &mut req.payload {
            p.model = "".to_string();
        }
        let err = adapter.invoke(&req).await.unwrap_err();
        assert_eq!(err.code, "invalid_request");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_invoke_returns_openai_like_shape() {
        let base = start_mock_chat().await;
        let adapter = OllamaChatBackendAdapter::new("o", base, Some("llama3".to_string()));
        let req = chat_req("ignored");
        let resp = adapter.invoke(&req).await.unwrap();
        let v = match resp.result {
            ResultPayload::Payload(v) => v,
            _ => panic!("unexpected"),
        };
        assert!(v.get("choices").is_some());
        assert_eq!(
            v["choices"][0]["message"]["content"],
            Value::String("ok".to_string())
        );
    }
}
