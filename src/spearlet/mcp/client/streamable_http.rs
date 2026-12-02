use std::collections::HashMap;

use futures::StreamExt;
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION},
    StatusCode,
};
use rmcp::transport::common::http_header::{
    EVENT_STREAM_MIME_TYPE, HEADER_SESSION_ID, JSON_MIME_TYPE,
};
use serde_json::{json, Value};
use sse_stream::SseStream;

use crate::proto::sms::McpServerRecord;
use crate::spearlet::{
    ai::credential_resolver::{global as global_credential_resolver, CredentialResolver},
    config::SpearletConfig,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedStreamableHttpConfig {
    pub(super) url: String,
    pub(super) headers: HashMap<String, String>,
    pub(super) auth_token: Option<String>,
}

impl ResolvedStreamableHttpConfig {
    pub(super) fn from_record(
        record: &McpServerRecord,
        resolve_auth_secret: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, String> {
        let http = record
            .http
            .as_ref()
            .ok_or_else(|| format!("mcp server {}: missing http config", record.server_id))?;
        let url = http.url.trim();
        if url.is_empty() {
            return Err(format!("mcp server {}: missing http url", record.server_id));
        }

        let headers = super::resolve_string_map(&http.headers, "header")
            .map_err(|e| format!("mcp server {}: {}", record.server_id, e))?
            .into_iter()
            .collect::<HashMap<_, _>>();

        if headers
            .keys()
            .any(|key| key.eq_ignore_ascii_case(AUTHORIZATION.as_str()))
            && !http.auth_ref.trim().is_empty()
        {
            return Err(format!(
                "mcp server {}: http.headers Authorization cannot be combined with auth_ref",
                record.server_id
            ));
        }

        let auth_token = resolve_auth_token(http.auth_ref.trim(), resolve_auth_secret)
            .map_err(|e| format!("mcp server {}: {}", record.server_id, e))?;

        Ok(Self {
            url: url.to_string(),
            headers,
            auth_token,
        })
    }
}

const JSON_RPC_VERSION: &str = "2.0";
const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const SPEAR_MCP_CLIENT_NAME: &str = "spear";

#[derive(Debug)]
enum JsonRpcPostBody {
    Accepted,
    Json(Value),
}

#[derive(Debug)]
struct JsonRpcPostResponse {
    body: JsonRpcPostBody,
    session_id: Option<String>,
}

#[derive(Debug)]
struct PreparedHttpSession {
    client: reqwest::Client,
    session_id: Option<String>,
}

#[derive(Debug)]
pub(super) struct StreamableHttpRuntimeClient {
    config: ResolvedStreamableHttpConfig,
    session: Option<PreparedHttpSession>,
}

pub(super) fn default_auth_secret_lookup(auth_ref: &str) -> Option<String> {
    let resolver = global_credential_resolver()
        .unwrap_or_else(|| CredentialResolver::from_config(&SpearletConfig::default()));
    resolver.resolve_api_key(Some(auth_ref))
}

fn resolve_auth_token(
    auth_ref: &str,
    resolve_auth_secret: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<String>, String> {
    if auth_ref.is_empty() {
        return Ok(None);
    }
    resolve_auth_secret(auth_ref)
        .ok_or_else(|| format!("auth_ref '{}' is not available on this node", auth_ref))
        .map(Some)
}

fn build_default_headers(headers: &HashMap<String, String>) -> Result<HeaderMap, String> {
    let mut out = HeaderMap::new();
    for (key, value) in headers.iter() {
        let name = HeaderName::from_bytes(key.as_bytes())
            .map_err(|e| format!("invalid http header name '{}': {}", key, e))?;
        let value = HeaderValue::from_str(value)
            .map_err(|e| format!("invalid http header value for '{}': {}", key, e))?;
        out.insert(name, value);
    }
    Ok(out)
}

fn build_http_client(config: &ResolvedStreamableHttpConfig) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .default_headers(build_default_headers(&config.headers)?)
        .build()
        .map_err(|e| format!("build http client failed: {}", e))
}

fn build_post_request<'a>(
    client: &'a reqwest::Client,
    config: &'a ResolvedStreamableHttpConfig,
    session_id: Option<&'a str>,
) -> reqwest::RequestBuilder {
    let mut request = client
        .post(&config.url)
        .header(ACCEPT, [EVENT_STREAM_MIME_TYPE, JSON_MIME_TYPE].join(", "));
    if let Some(token) = config.auth_token.as_ref() {
        request = request.bearer_auth(token);
    }
    if let Some(session_id) = session_id {
        request = request.header(HEADER_SESSION_ID, session_id);
    }
    request
}

fn format_http_error(status: StatusCode, body: &str, www_authenticate: Option<String>) -> String {
    let status_text = status
        .canonical_reason()
        .unwrap_or("HTTP error")
        .to_ascii_lowercase();
    let body = body.trim();
    let header = www_authenticate.unwrap_or_default();
    if !header.trim().is_empty() {
        return if body.is_empty() {
            format!("http {} {} ({})", status.as_u16(), status_text, header)
        } else {
            format!(
                "http {} {}: {} ({})",
                status.as_u16(),
                status_text,
                body,
                header
            )
        };
    }
    if body.is_empty() {
        return format!("http {} {}", status.as_u16(), status_text);
    }
    format!("http {} {}: {}", status.as_u16(), status_text, body)
}

// Some hosted MCP servers answer POST requests with SSE instead of a plain JSON body. We only
// need the first JSON-RPC message for Spear's list/call flow, so we drain the first non-empty
// event and decode it as JSON.
// 一些托管 MCP server 会用 SSE 响应 POST，而不是直接返回 JSON。Spear 的 list/call 流程只需要首个
// JSON-RPC 消息，因此这里读取第一个非空事件并把它解码成 JSON。
async fn read_first_sse_json(response: reqwest::Response) -> Result<Value, String> {
    let mut stream = SseStream::from_bytes_stream(response.bytes_stream()).boxed();
    while let Some(event) = stream.next().await {
        let event = event.map_err(|e| format!("read sse event failed: {}", e))?;
        let payload = event.data.unwrap_or_default();
        if payload.trim().is_empty() {
            continue;
        }
        return serde_json::from_str(&payload)
            .map_err(|e| format!("decode sse json payload failed: {}", e));
    }
    Err("empty sse stream".to_string())
}

async fn post_json_rpc(
    client: &reqwest::Client,
    config: &ResolvedStreamableHttpConfig,
    session_id: Option<&str>,
    payload: &Value,
) -> Result<JsonRpcPostResponse, String> {
    let response = build_post_request(client, config, session_id)
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("send request failed: {}", e))?;
    let status = response.status();
    let session_id = response
        .headers()
        .get(HEADER_SESSION_ID)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_string());
    let www_authenticate = response
        .headers()
        .get(reqwest::header::WWW_AUTHENTICATE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_string());

    if matches!(status, StatusCode::ACCEPTED | StatusCode::NO_CONTENT) {
        return Ok(JsonRpcPostResponse {
            body: JsonRpcPostBody::Accepted,
            session_id,
        });
    }
    if !status.is_success() {
        let body = response
            .text()
            .await
            .unwrap_or_else(|_| String::from("<response body unavailable>"));
        return Err(format_http_error(status, &body, www_authenticate));
    }

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .map(|value| String::from_utf8_lossy(value.as_bytes()).to_string());
    let body = match content_type.as_deref() {
        Some(content_type) if content_type.starts_with(JSON_MIME_TYPE) => JsonRpcPostBody::Json(
            response
                .json()
                .await
                .map_err(|e| format!("decode json response failed: {}", e))?,
        ),
        Some(content_type) if content_type.starts_with(EVENT_STREAM_MIME_TYPE) => {
            JsonRpcPostBody::Json(read_first_sse_json(response).await?)
        }
        Some(content_type) => {
            return Err(format!("unexpected content-type: {}", content_type));
        }
        None => {
            return Err("missing content-type".to_string());
        }
    };

    Ok(JsonRpcPostResponse { body, session_id })
}

async fn delete_session(
    client: &reqwest::Client,
    config: &ResolvedStreamableHttpConfig,
    session_id: &str,
) -> Result<(), String> {
    let mut request = client
        .delete(&config.url)
        .header(HEADER_SESSION_ID, session_id);
    if let Some(token) = config.auth_token.as_ref() {
        request = request.bearer_auth(token);
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("send delete session failed: {}", e))?;
    let status = response.status();
    if status == StatusCode::METHOD_NOT_ALLOWED {
        return Ok(());
    }
    if status.is_success() {
        return Ok(());
    }
    let body = response
        .text()
        .await
        .unwrap_or_else(|_| String::from("<response body unavailable>"));
    Err(format_http_error(status, &body, None))
}

fn initialize_payload() -> Value {
    json!({
        "jsonrpc": JSON_RPC_VERSION,
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": SPEAR_MCP_CLIENT_NAME,
                "version": env!("CARGO_PKG_VERSION"),
            }
        }
    })
}

fn initialized_payload() -> Value {
    json!({
        "jsonrpc": JSON_RPC_VERSION,
        "method": "notifications/initialized",
        "params": {}
    })
}

// We keep the Streamable HTTP handshake explicit so preview and runtime can surface whether
// failure happened during initialize, initialized notification, or the actual MCP method call.
// 这里显式执行 Streamable HTTP 握手，这样预览与运行时都能清楚区分失败发生在 initialize、
// initialized notification，还是实际 MCP 方法调用阶段。
async fn open_session(
    config: &ResolvedStreamableHttpConfig,
) -> Result<PreparedHttpSession, String> {
    let client = build_http_client(config)?;
    let initialize_response = post_json_rpc(&client, config, None, &initialize_payload())
        .await
        .map_err(|e| format!("initialize failed: {}", e))?;
    let mut session_id = initialize_response.session_id;
    match initialize_response.body {
        JsonRpcPostBody::Json(body) => {
            if body.get("result").is_none() {
                return Err(format!(
                    "initialize failed: missing result in response: {}",
                    body
                ));
            }
        }
        JsonRpcPostBody::Accepted => {
            return Err("initialize failed: server returned accepted without result".to_string());
        }
    }

    let initialized_response = post_json_rpc(
        &client,
        config,
        session_id.as_deref(),
        &initialized_payload(),
    )
    .await
    .map_err(|e| format!("initialized notification failed: {}", e))?;
    if session_id.is_none() {
        session_id = initialized_response.session_id;
    }

    Ok(PreparedHttpSession { client, session_id })
}

async fn close_session(config: &ResolvedStreamableHttpConfig, session: &PreparedHttpSession) {
    if let Some(session_id) = session.session_id.as_deref() {
        let _ = delete_session(&session.client, config, session_id).await;
    }
}

impl StreamableHttpRuntimeClient {
    pub(super) fn new(config: ResolvedStreamableHttpConfig) -> Self {
        Self {
            config,
            session: None,
        }
    }

    pub(super) fn has_session(&self) -> bool {
        self.session.is_some()
    }

    /// Reuse one prepared MCP HTTP session for the current request scope so stateful servers can
    /// preserve connection context across consecutive `tools/list` and `tools/call` operations.
    /// 在当前请求作用域内复用同一个 MCP HTTP session，让有状态 server 能在连续的
    /// `tools/list` / `tools/call` 操作之间保留连接上下文。
    async fn ensure_session(&mut self) -> Result<&PreparedHttpSession, String> {
        if self.session.is_none() {
            self.session = Some(open_session(&self.config).await?);
        }
        self.session
            .as_ref()
            .ok_or_else(|| "mcp http session unavailable".to_string())
    }

    fn prepared_request_parts(&self) -> Result<(reqwest::Client, Option<String>), String> {
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| "mcp http session unavailable".to_string())?;
        Ok((session.client.clone(), session.session_id.clone()))
    }

    pub(super) async fn list_tools(&mut self) -> Result<Vec<serde_json::Value>, String> {
        self.ensure_session().await?;
        let (client, session_id) = self.prepared_request_parts()?;
        let response = post_json_rpc(
            &client,
            &self.config,
            session_id.as_deref(),
            &json!({
                "jsonrpc": JSON_RPC_VERSION,
                "id": 2,
                "method": "tools/list",
                "params": {}
            }),
        )
        .await
        .map_err(|e| format!("tools/list failed: {}", e))?;

        let JsonRpcPostBody::Json(body) = response.body else {
            return Err(
                "tools/list failed: server returned accepted without tool list".to_string(),
            );
        };
        let result = body
            .get("result")
            .cloned()
            .ok_or_else(|| format!("tools/list failed: missing result in response: {}", body))?;
        Ok(match result {
            Value::Array(items) => items,
            Value::Object(map) => map
                .get("tools")
                .and_then(|items| items.as_array())
                .cloned()
                .unwrap_or_default(),
            other => {
                return Err(format!(
                    "tools/list failed: unexpected result shape: {}",
                    other
                ));
            }
        })
    }

    pub(super) async fn call_tool(
        &mut self,
        tool_name: &str,
        args_json: &str,
    ) -> Result<serde_json::Value, String> {
        self.ensure_session().await?;
        let (client, session_id) = self.prepared_request_parts()?;
        let args_val = serde_json::from_str::<Value>(args_json).unwrap_or(Value::Null);
        let mut params = serde_json::Map::from_iter([(
            "name".to_string(),
            Value::String(tool_name.to_string()),
        )]);
        if let Some(arguments) = args_val.as_object().cloned() {
            params.insert("arguments".to_string(), Value::Object(arguments));
        }

        let response = post_json_rpc(
            &client,
            &self.config,
            session_id.as_deref(),
            &json!({
                "jsonrpc": JSON_RPC_VERSION,
                "id": 2,
                "method": "tools/call",
                "params": params
            }),
        )
        .await
        .map_err(|e| format!("tools/call failed: {}", e))?;

        let JsonRpcPostBody::Json(body) = response.body else {
            return Err(
                "tools/call failed: server returned accepted without tool result".to_string(),
            );
        };
        body.get("result")
            .cloned()
            .ok_or_else(|| format!("tools/call failed: missing result in response: {}", body))
    }

    pub(super) async fn shutdown(&mut self) {
        if let Some(session) = self.session.take() {
            close_session(&self.config, &session).await;
        }
    }
}

pub(super) async fn list_tools(
    config: &ResolvedStreamableHttpConfig,
) -> Result<Vec<serde_json::Value>, String> {
    let mut client = StreamableHttpRuntimeClient::new(config.clone());
    let result = client.list_tools().await;
    client.shutdown().await;
    result
}

pub(super) async fn call_tool(
    config: &ResolvedStreamableHttpConfig,
    tool_name: &str,
    args_json: &str,
) -> Result<serde_json::Value, String> {
    let mut client = StreamableHttpRuntimeClient::new(config.clone());
    let result = client.call_tool(tool_name, args_json).await;
    client.shutdown().await;
    result
}
