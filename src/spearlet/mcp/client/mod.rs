use std::collections::HashMap;

use crate::proto::sms::{CredentialMaterial, McpServerRecord, McpTransport};

mod stdio;
mod streamable_http;

// Resolves `${ENV:NAME}` placeholders once in the transport layer so both stdio and HTTP
// adapters share the same expansion rules.
// 在 transport 层统一解析 `${ENV:NAME}` 占位符，让 stdio 与 HTTP adapter 共享同一套展开规则。
fn resolve_env_value(raw: &str) -> Result<String, String> {
    let Some(inner) = raw.strip_prefix("${ENV:").and_then(|s| s.strip_suffix('}')) else {
        return Ok(raw.to_string());
    };

    let inner = inner.trim();
    if inner.is_empty() {
        return Err("invalid env reference: empty variable name".to_string());
    }

    let (var, default) = inner
        .split_once(":-")
        .map(|(a, b)| (a.trim(), Some(b.to_string())))
        .unwrap_or((inner, None));

    if var.is_empty() {
        return Err("invalid env reference: empty variable name".to_string());
    }

    match std::env::var(var) {
        Ok(v) => Ok(v),
        Err(_) => default.ok_or_else(|| format!("missing environment variable: {}", var)),
    }
}

// Map-style config fields use the same resolver as env variables so admins get one consistent
// interpolation model across transports.
// map 类配置字段复用同一套解析逻辑，避免不同 transport 出现不一致的插值行为。
fn resolve_string_map(
    values: &HashMap<String, String>,
    field_name: &str,
) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::with_capacity(values.len());
    for (k, v) in values.iter() {
        let resolved = resolve_env_value(v)
            .map_err(|e| format!("{} {} resolve failed: {}", field_name, k, e))?;
        out.push((k.clone(), resolved));
    }
    Ok(out)
}

enum ResolvedTransportConfig {
    Stdio(stdio::ResolvedStdioConfig),
    StreamableHttp(streamable_http::ResolvedStreamableHttpConfig),
}

enum RequestScopedTransportClient {
    Stdio(stdio::ResolvedStdioConfig),
    StreamableHttp(streamable_http::StreamableHttpRuntimeClient),
}

/// Keep one lazily initialized transport client per `server_id` within a single chat/tool request
/// so stateful MCP servers can preserve session state without leaking it across unrelated requests.
/// 在单次 chat/tool 请求内按 `server_id` 复用惰性初始化的 transport client，让有状态
/// MCP server 可以保留 session 状态，同时避免把状态泄漏到无关请求之间。
#[derive(Default)]
pub struct RequestScopedClient {
    transports: HashMap<String, RequestScopedTransportClient>,
}

impl RequestScopedClient {
    fn get_or_create(
        &mut self,
        record: &McpServerRecord,
    ) -> Result<&mut RequestScopedTransportClient, String> {
        let server_id = record.server_id.clone();
        if !self.transports.contains_key(&server_id) {
            let transport = match resolve_transport(record)? {
                ResolvedTransportConfig::Stdio(config) => {
                    RequestScopedTransportClient::Stdio(config)
                }
                ResolvedTransportConfig::StreamableHttp(config) => {
                    RequestScopedTransportClient::StreamableHttp(
                        streamable_http::StreamableHttpRuntimeClient::new(config),
                    )
                }
            };
            self.transports.insert(server_id.clone(), transport);
        }
        self.transports
            .get_mut(&server_id)
            .ok_or_else(|| format!("mcp transport for server {} unavailable", server_id))
    }

    pub async fn list_tools(
        &mut self,
        record: &McpServerRecord,
    ) -> Result<Vec<serde_json::Value>, String> {
        match self.get_or_create(record)? {
            RequestScopedTransportClient::Stdio(config) => stdio::list_tools(config).await,
            RequestScopedTransportClient::StreamableHttp(client) => client.list_tools().await,
        }
    }

    pub async fn call_tool(
        &mut self,
        record: &McpServerRecord,
        tool_name: &str,
        args_json: &str,
    ) -> Result<serde_json::Value, String> {
        match self.get_or_create(record)? {
            RequestScopedTransportClient::Stdio(config) => {
                stdio::call_tool(config, tool_name, args_json).await
            }
            RequestScopedTransportClient::StreamableHttp(client) => {
                client.call_tool(tool_name, args_json).await
            }
        }
    }

    pub async fn shutdown(&mut self) {
        for transport in self.transports.values_mut() {
            if let RequestScopedTransportClient::StreamableHttp(client) = transport {
                client.shutdown().await;
            }
        }
    }

    pub fn requires_shutdown(&self) -> bool {
        self.transports.values().any(|transport| match transport {
            RequestScopedTransportClient::Stdio(_) => false,
            RequestScopedTransportClient::StreamableHttp(client) => client.has_session(),
        })
    }
}

fn resolve_transport_with_auth_lookup(
    record: &McpServerRecord,
    resolve_auth_secret: &dyn Fn(&str) -> Option<String>,
) -> Result<ResolvedTransportConfig, String> {
    match McpTransport::try_from(record.transport).unwrap_or(McpTransport::Unspecified) {
        McpTransport::Stdio => {
            stdio::ResolvedStdioConfig::from_record(record).map(ResolvedTransportConfig::Stdio)
        }
        McpTransport::StreamableHttp => {
            streamable_http::ResolvedStreamableHttpConfig::from_record(record, resolve_auth_secret)
                .map(ResolvedTransportConfig::StreamableHttp)
        }
        other => Err(format!(
            "mcp server {} uses unsupported transport {:?}",
            record.server_id, other
        )),
    }
}

fn resolve_transport(record: &McpServerRecord) -> Result<ResolvedTransportConfig, String> {
    resolve_transport_with_auth_lookup(record, &streamable_http::default_auth_secret_lookup)
}

pub async fn list_tools(record: &McpServerRecord) -> Result<Vec<serde_json::Value>, String> {
    match resolve_transport(record)? {
        ResolvedTransportConfig::Stdio(config) => stdio::list_tools(&config).await,
        ResolvedTransportConfig::StreamableHttp(config) => {
            streamable_http::list_tools(&config).await
        }
    }
}

// Preview keeps the same transport compilation path as runtime, but allows the caller to inject
// a temporary credential view from SMS without mutating global Spearlet state.
// 预览与运行时共用同一条 transport 编译路径，但允许调用方注入来自 SMS 的临时凭据视图，
// 从而避免修改全局 Spearlet 状态。
pub async fn preview_list_tools(
    record: &McpServerRecord,
    credentials: &[CredentialMaterial],
) -> Result<Vec<serde_json::Value>, String> {
    let auth_secrets = credentials
        .iter()
        .filter(|credential| !credential.disabled)
        .map(|credential| (credential.name.as_str(), credential.secret.as_str()))
        .collect::<HashMap<_, _>>();
    let lookup = |auth_ref: &str| {
        auth_secrets
            .get(auth_ref)
            .map(|secret| (*secret).to_string())
    };
    match resolve_transport_with_auth_lookup(record, &lookup)? {
        ResolvedTransportConfig::Stdio(config) => stdio::list_tools(&config).await,
        ResolvedTransportConfig::StreamableHttp(config) => {
            streamable_http::list_tools(&config).await
        }
    }
}

pub async fn call_tool(
    record: &McpServerRecord,
    tool_name: &str,
    args_json: &str,
) -> Result<serde_json::Value, String> {
    match resolve_transport(record)? {
        ResolvedTransportConfig::Stdio(config) => {
            stdio::call_tool(&config, tool_name, args_json).await
        }
        ResolvedTransportConfig::StreamableHttp(config) => {
            streamable_http::call_tool(&config, tool_name, args_json).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use crate::proto::sms::{
        CredentialMaterial, McpHttpConfig, McpServerRecord, McpStdioConfig, McpTransport,
    };
    use crate::spearlet::ai::dynamic_credential_store::{
        global_dynamic_credentials, global_dynamic_credentials_test_lock,
    };
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        response::{IntoResponse, Response},
        routing::post,
        Json, Router,
    };
    use rmcp::{
        handler::server::{router::tool::ToolRouter, wrapper::Parameters},
        model::{CallToolRequestParam, ServerCapabilities, ServerInfo},
        schemars, tool, tool_handler, tool_router,
        transport::{
            common::http_header::HEADER_SESSION_ID,
            streamable_http_server::{
                session::local::LocalSessionManager, tower::StreamableHttpService,
            },
            StreamableHttpServerConfig,
        },
        ServerHandler, ServiceExt,
    };
    use tokio_util::sync::CancellationToken;

    #[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
    struct SumRequest {
        a: i32,
        b: i32,
    }

    #[derive(Debug, Clone)]
    struct Calculator {
        tool_router: ToolRouter<Self>,
    }

    impl Calculator {
        fn new() -> Self {
            Self {
                tool_router: Self::tool_router(),
            }
        }
    }

    #[tool_router]
    impl Calculator {
        #[tool(description = "Calculate the sum of two numbers")]
        fn sum(&self, Parameters(SumRequest { a, b }): Parameters<SumRequest>) -> String {
            (a + b).to_string()
        }
    }

    #[tool_handler]
    impl ServerHandler for Calculator {
        fn get_info(&self) -> ServerInfo {
            ServerInfo {
                instructions: Some("A simple calculator".into()),
                capabilities: ServerCapabilities::builder().enable_tools().build(),
                ..Default::default()
            }
        }
    }

    #[derive(Clone, Default)]
    struct MockRemoteHttpState {
        methods: Arc<Mutex<Vec<String>>>,
    }

    #[derive(Clone, Default)]
    struct MockStatefulHttpState {
        methods: Arc<Mutex<Vec<String>>>,
        active_sessions: Arc<Mutex<HashMap<String, bool>>>,
    }

    fn expect_authenticated_headers(headers: &HeaderMap) -> Result<(), Response> {
        let auth_header = headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        if auth_header != Some("Bearer secret-token") {
            return Err((StatusCode::UNAUTHORIZED, "missing bearer token").into_response());
        }
        let trace_header = headers
            .get("x-trace-id")
            .and_then(|value| value.to_str().ok());
        if trace_header != Some("trace-123") {
            return Err((StatusCode::BAD_REQUEST, "missing custom header").into_response());
        }
        Ok(())
    }

    async fn mock_remote_http_post(
        State(state): State<MockRemoteHttpState>,
        headers: HeaderMap,
        body: String,
    ) -> Response {
        if let Err(response) = expect_authenticated_headers(&headers) {
            return response;
        }
        let payload: serde_json::Value = match serde_json::from_str(&body) {
            Ok(payload) => payload,
            Err(_) => return (StatusCode::BAD_REQUEST, "invalid json").into_response(),
        };
        let method = payload
            .get("method")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_string();
        state.methods.lock().expect("lock").push(method.clone());

        match method.as_str() {
            "initialize" => (
                StatusCode::OK,
                [
                    ("content-type", "application/json"),
                    (HEADER_SESSION_ID, "session-1"),
                ],
                Json(serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": payload.get("id").cloned().unwrap_or(serde_json::json!(1)),
                    "result": {
                        "protocolVersion": "2024-11-05",
                        "capabilities": { "tools": {} },
                        "serverInfo": {
                            "name": "mock-remote",
                            "version": "1.0.0"
                        }
                    }
                })),
            )
                .into_response(),
            "notifications/initialized" => {
                if headers
                    .get(HEADER_SESSION_ID)
                    .and_then(|value| value.to_str().ok())
                    != Some("session-1")
                {
                    return (StatusCode::BAD_REQUEST, "missing session header").into_response();
                }
                (StatusCode::ACCEPTED, [(HEADER_SESSION_ID, "session-1")], "").into_response()
            }
            "tools/list" => {
                if headers
                    .get(HEADER_SESSION_ID)
                    .and_then(|value| value.to_str().ok())
                    != Some("session-1")
                {
                    return (StatusCode::BAD_REQUEST, "missing session header").into_response();
                }
                (
                    StatusCode::OK,
                    [
                        ("content-type", "application/json"),
                        (HEADER_SESSION_ID, "session-1"),
                    ],
                    Json(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": payload.get("id").cloned().unwrap_or(serde_json::json!(2)),
                        "result": {
                            "tools": [
                                {
                                    "name": "sum",
                                    "description": "Calculate a sum",
                                    "inputSchema": {
                                        "type": "object",
                                        "properties": {
                                            "a": { "type": "integer" },
                                            "b": { "type": "integer" }
                                        },
                                        "required": ["a", "b"]
                                    }
                                }
                            ]
                        }
                    })),
                )
                    .into_response()
            }
            "tools/call" => {
                if headers
                    .get(HEADER_SESSION_ID)
                    .and_then(|value| value.to_str().ok())
                    != Some("session-1")
                {
                    return (StatusCode::BAD_REQUEST, "missing session header").into_response();
                }
                let result_text = payload
                    .get("params")
                    .and_then(|value| value.get("arguments"))
                    .and_then(|value| value.get("a"))
                    .and_then(|value| value.as_i64())
                    .zip(
                        payload
                            .get("params")
                            .and_then(|value| value.get("arguments"))
                            .and_then(|value| value.get("b"))
                            .and_then(|value| value.as_i64()),
                    )
                    .map(|(a, b)| (a + b).to_string())
                    .unwrap_or_else(|| "0".to_string());
                (
                    StatusCode::OK,
                    [
                        ("content-type", "application/json"),
                        (HEADER_SESSION_ID, "session-1"),
                    ],
                    Json(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": payload.get("id").cloned().unwrap_or(serde_json::json!(2)),
                        "result": {
                            "content": [
                                {
                                    "type": "text",
                                    "text": result_text
                                }
                            ],
                            "isError": false
                        }
                    })),
                )
                    .into_response()
            }
            _ => (StatusCode::BAD_REQUEST, "unknown method").into_response(),
        }
    }

    async fn mock_remote_http_delete(
        State(state): State<MockRemoteHttpState>,
        headers: HeaderMap,
    ) -> Response {
        if let Err(response) = expect_authenticated_headers(&headers) {
            return response;
        }
        if headers
            .get(HEADER_SESSION_ID)
            .and_then(|value| value.to_str().ok())
            != Some("session-1")
        {
            return (StatusCode::BAD_REQUEST, "missing session header").into_response();
        }
        state
            .methods
            .lock()
            .expect("lock")
            .push("delete_session".to_string());
        StatusCode::NO_CONTENT.into_response()
    }

    async fn mock_stateful_http_post(
        State(state): State<MockStatefulHttpState>,
        headers: HeaderMap,
        body: String,
    ) -> Response {
        let payload: serde_json::Value = match serde_json::from_str(&body) {
            Ok(payload) => payload,
            Err(_) => return (StatusCode::BAD_REQUEST, "invalid json").into_response(),
        };
        let method = payload
            .get("method")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_string();
        let session_id = headers
            .get(HEADER_SESSION_ID)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        state
            .methods
            .lock()
            .expect("lock")
            .push(format!("{}@{}", method, session_id));

        match method.as_str() {
            "initialize" => (
                StatusCode::OK,
                [
                    ("content-type", "application/json"),
                    (HEADER_SESSION_ID, "session-1"),
                ],
                Json(serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": payload.get("id").cloned().unwrap_or(serde_json::json!(1)),
                    "result": {
                        "protocolVersion": "2024-11-05",
                        "capabilities": { "tools": {} },
                        "serverInfo": {
                            "name": "stateful-remote",
                            "version": "1.0.0"
                        }
                    }
                })),
            )
                .into_response(),
            "notifications/initialized" => {
                if session_id != "session-1" {
                    return (StatusCode::BAD_REQUEST, "missing session header").into_response();
                }
                (StatusCode::ACCEPTED, [(HEADER_SESSION_ID, "session-1")], "").into_response()
            }
            "tools/list" => {
                if session_id != "session-1" {
                    return (StatusCode::BAD_REQUEST, "missing session header").into_response();
                }
                (
                    StatusCode::OK,
                    [
                        ("content-type", "application/json"),
                        (HEADER_SESSION_ID, "session-1"),
                    ],
                    Json(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": payload.get("id").cloned().unwrap_or(serde_json::json!(2)),
                        "result": {
                            "tools": [
                                { "name": "connect_loaded_cluster", "description": "connect", "inputSchema": { "type": "object" } },
                                { "name": "list_kube_nodes", "description": "list nodes", "inputSchema": { "type": "object" } }
                            ]
                        }
                    })),
                )
                    .into_response()
            }
            "tools/call" => {
                if session_id != "session-1" {
                    return (StatusCode::BAD_REQUEST, "missing session header").into_response();
                }
                let tool_name = payload
                    .get("params")
                    .and_then(|value| value.get("name"))
                    .and_then(|value| value.as_str())
                    .unwrap_or_default();
                match tool_name {
                    "connect_loaded_cluster" => {
                        state
                            .active_sessions
                            .lock()
                            .expect("lock")
                            .insert(session_id.clone(), true);
                        (
                            StatusCode::OK,
                            [
                                ("content-type", "application/json"),
                                (HEADER_SESSION_ID, "session-1"),
                            ],
                            Json(serde_json::json!({
                                "jsonrpc": "2.0",
                                "id": payload.get("id").cloned().unwrap_or(serde_json::json!(2)),
                                "result": { "connected": true }
                            })),
                        )
                            .into_response()
                    }
                    "list_kube_nodes" => {
                        let active = state
                            .active_sessions
                            .lock()
                            .expect("lock")
                            .get(&session_id)
                            .copied()
                            .unwrap_or(false);
                        (
                            StatusCode::OK,
                            [
                                ("content-type", "application/json"),
                                (HEADER_SESSION_ID, "session-1"),
                            ],
                            Json(serde_json::json!({
                                "jsonrpc": "2.0",
                                "id": payload.get("id").cloned().unwrap_or(serde_json::json!(2)),
                                "result": if active {
                                    serde_json::json!({ "content": [{ "type": "text", "text": "node-a" }], "isError": false })
                                } else {
                                    serde_json::json!({ "content": [{ "type": "text", "text": "connection is not active" }], "isError": true })
                                }
                            })),
                        )
                            .into_response()
                    }
                    _ => (StatusCode::BAD_REQUEST, "unknown tool").into_response(),
                }
            }
            _ => (StatusCode::BAD_REQUEST, "unknown method").into_response(),
        }
    }

    async fn mock_stateful_http_delete(
        State(state): State<MockStatefulHttpState>,
        headers: HeaderMap,
    ) -> Response {
        let session_id = headers
            .get(HEADER_SESSION_ID)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        state
            .methods
            .lock()
            .expect("lock")
            .push(format!("delete@{}", session_id));
        StatusCode::NO_CONTENT.into_response()
    }

    #[test]
    fn test_resolve_env_value_passthrough() {
        assert_eq!(resolve_env_value("abc").unwrap(), "abc");
    }

    #[test]
    fn test_resolve_env_value_required() {
        let name = format!("SPEAR_TEST_ENV_REQUIRED_{}", std::process::id());
        std::env::set_var(&name, "v1");
        assert_eq!(
            resolve_env_value(&format!("${{ENV:{}}}", name)).unwrap(),
            "v1"
        );
        std::env::remove_var(&name);
    }

    #[test]
    fn test_resolve_env_value_missing() {
        let name = format!("SPEAR_TEST_ENV_MISSING_{}", std::process::id());
        std::env::remove_var(&name);
        let err = resolve_env_value(&format!("${{ENV:{}}}", name)).unwrap_err();
        assert!(err.contains(&name));
    }

    #[test]
    fn test_resolve_env_value_default() {
        let name = format!("SPEAR_TEST_ENV_DEFAULT_{}", std::process::id());
        std::env::remove_var(&name);
        assert_eq!(
            resolve_env_value(&format!("${{ENV:{}:-fallback}}", name)).unwrap(),
            "fallback"
        );
    }

    #[test]
    fn test_streamable_http_resolves_headers_and_auth_ref() {
        let _guard = global_dynamic_credentials_test_lock().lock().expect("lock");
        let store = global_dynamic_credentials();
        store.clear();
        store.set_credentials(vec![CredentialMaterial {
            name: "mcp-auth".to_string(),
            provider_kind: "inline_encrypted".to_string(),
            secret: "secret-token".to_string(),
            version: 1,
            disabled: false,
            updated_at_ms: 0,
        }]);
        std::env::set_var("MCP_HEADER_VALUE", "trace-123");

        let record = McpServerRecord {
            server_id: "remote".to_string(),
            transport: McpTransport::StreamableHttp as i32,
            http: Some(McpHttpConfig {
                url: "https://example.com/mcp".to_string(),
                headers: HashMap::from([(
                    "x-trace-id".to_string(),
                    "${ENV:MCP_HEADER_VALUE}".to_string(),
                )]),
                auth_ref: "mcp-auth".to_string(),
            }),
            ..Default::default()
        };

        let config = streamable_http::ResolvedStreamableHttpConfig::from_record(
            &record,
            &streamable_http::default_auth_secret_lookup,
        )
        .unwrap();
        assert_eq!(config.url, "https://example.com/mcp");
        assert_eq!(
            config.headers.get("x-trace-id").map(String::as_str),
            Some("trace-123")
        );
        assert_eq!(config.auth_token.as_deref(), Some("secret-token"));

        std::env::remove_var("MCP_HEADER_VALUE");
        store.clear();
    }

    #[tokio::test]
    async fn test_streamable_http_list_tools_and_call_tool() {
        let cancellation = CancellationToken::new();
        let service: StreamableHttpService<Calculator, LocalSessionManager> =
            StreamableHttpService::new(
                || Ok(Calculator::new()),
                Default::default(),
                StreamableHttpServerConfig {
                    stateful_mode: true,
                    sse_keep_alive: None,
                    cancellation_token: cancellation.child_token(),
                },
            );
        let router = Router::new().nest_service("/mcp", service);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn({
            let cancellation = cancellation.clone();
            async move {
                let _ = axum::serve(listener, router)
                    .with_graceful_shutdown(async move { cancellation.cancelled_owned().await })
                    .await;
            }
        });

        let record = McpServerRecord {
            server_id: "calculator".to_string(),
            transport: McpTransport::StreamableHttp as i32,
            http: Some(McpHttpConfig {
                url: format!("http://{}/mcp", addr),
                headers: HashMap::new(),
                auth_ref: String::new(),
            }),
            ..Default::default()
        };

        let tools = list_tools(&record).await.unwrap();
        assert!(!tools.is_empty(), "tools = {:?}", tools);

        let result = call_tool(&record, "sum", r#"{"a":2,"b":3}"#).await.unwrap();
        let direct = serde_json::to_value(
            ().serve(rmcp::transport::StreamableHttpClientTransport::from_uri(
                format!("http://{}/mcp", addr),
            ))
            .await
            .unwrap()
            .call_tool(CallToolRequestParam {
                name: "sum".into(),
                arguments: serde_json::json!({"a": 2, "b": 3}).as_object().cloned(),
            })
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(result, direct);

        cancellation.cancel();
        let _ = handle.await;
    }

    #[tokio::test]
    async fn test_streamable_http_preview_and_runtime_support_auth_headers() {
        let _guard = global_dynamic_credentials_test_lock().lock().expect("lock");
        let store = global_dynamic_credentials();
        store.clear();
        let credentials = vec![CredentialMaterial {
            name: "mcp-auth".to_string(),
            provider_kind: "inline_encrypted".to_string(),
            secret: "secret-token".to_string(),
            version: 1,
            disabled: false,
            updated_at_ms: 0,
        }];
        store.set_credentials(credentials.clone());
        std::env::set_var("MCP_HEADER_VALUE", "trace-123");

        let state = MockRemoteHttpState::default();
        let router = Router::new()
            .route(
                "/mcp",
                post(mock_remote_http_post).delete(mock_remote_http_delete),
            )
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        let record = McpServerRecord {
            server_id: "remote-auth".to_string(),
            transport: McpTransport::StreamableHttp as i32,
            http: Some(McpHttpConfig {
                url: format!("http://{}/mcp", addr),
                headers: HashMap::from([(
                    "x-trace-id".to_string(),
                    "${ENV:MCP_HEADER_VALUE}".to_string(),
                )]),
                auth_ref: "mcp-auth".to_string(),
            }),
            ..Default::default()
        };

        let preview_tools = preview_list_tools(&record, &credentials).await.unwrap();
        assert_eq!(preview_tools.len(), 1);

        let runtime_tools = list_tools(&record).await.unwrap();
        assert_eq!(runtime_tools.len(), 1);

        let tool_result = call_tool(&record, "sum", r#"{"a":2,"b":3}"#).await.unwrap();
        assert_eq!(tool_result["content"][0]["text"].as_str(), Some("5"));

        let methods = state.methods.lock().expect("lock").clone();
        assert!(methods.contains(&"initialize".to_string()));
        assert!(methods.contains(&"notifications/initialized".to_string()));
        assert!(methods.contains(&"tools/list".to_string()));
        assert!(methods.contains(&"tools/call".to_string()));
        assert!(methods.contains(&"delete_session".to_string()));

        handle.abort();
        std::env::remove_var("MCP_HEADER_VALUE");
        store.clear();
    }

    #[tokio::test]
    async fn test_request_scoped_client_reuses_stateful_streamable_http_session() {
        let state = MockStatefulHttpState::default();
        let router = Router::new()
            .route(
                "/mcp",
                post(mock_stateful_http_post).delete(mock_stateful_http_delete),
            )
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        let record = McpServerRecord {
            server_id: "stateful-remote".to_string(),
            transport: McpTransport::StreamableHttp as i32,
            http: Some(McpHttpConfig {
                url: format!("http://{}/mcp", addr),
                headers: HashMap::new(),
                auth_ref: String::new(),
            }),
            ..Default::default()
        };

        let mut client = RequestScopedClient::default();
        let tools = client.list_tools(&record).await.unwrap();
        assert_eq!(tools.len(), 2);

        let connect = client
            .call_tool(&record, "connect_loaded_cluster", "{}")
            .await
            .unwrap();
        assert_eq!(connect["connected"], serde_json::json!(true));

        let nodes = client
            .call_tool(&record, "list_kube_nodes", "{}")
            .await
            .unwrap();
        assert_eq!(nodes["content"][0]["text"].as_str(), Some("node-a"));

        client.shutdown().await;

        let methods = state.methods.lock().expect("lock").clone();
        assert_eq!(
            methods,
            vec![
                "initialize@".to_string(),
                "notifications/initialized@session-1".to_string(),
                "tools/list@session-1".to_string(),
                "tools/call@session-1".to_string(),
                "tools/call@session-1".to_string(),
                "delete@session-1".to_string(),
            ]
        );

        handle.abort();
    }

    #[test]
    fn test_stdio_record_requires_stdio_config() {
        let record = McpServerRecord {
            server_id: "local".to_string(),
            transport: McpTransport::Stdio as i32,
            stdio: None,
            ..Default::default()
        };
        let err = stdio::ResolvedStdioConfig::from_record(&record).unwrap_err();
        assert!(err.contains("missing stdio config"));
    }

    #[test]
    fn test_stdio_env_resolves_placeholders() {
        std::env::set_var("SPEAR_MCP_STDIO_TEST", "demo");
        let record = McpServerRecord {
            server_id: "local".to_string(),
            transport: McpTransport::Stdio as i32,
            stdio: Some(McpStdioConfig {
                command: "echo".to_string(),
                args: vec![],
                env: HashMap::from([(
                    "TOKEN".to_string(),
                    "${ENV:SPEAR_MCP_STDIO_TEST}".to_string(),
                )]),
                cwd: String::new(),
            }),
            ..Default::default()
        };
        let config = stdio::ResolvedStdioConfig::from_record(&record).unwrap();
        assert_eq!(config.env, vec![("TOKEN".to_string(), "demo".to_string())]);
        std::env::remove_var("SPEAR_MCP_STDIO_TEST");
    }
}
