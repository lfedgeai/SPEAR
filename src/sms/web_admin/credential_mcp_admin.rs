use axum::{
    extract::{Path, Query},
    Json,
};
use serde::Deserialize;

use crate::proto::sms::{
    DeleteCredentialRequest, ListCredentialMaterialsRequest, ListCredentialsRequest,
    UpsertCredentialRequest,
};
use crate::sms::admin_api::{
    builtin_mcp_responses, credential_info_to_response, mcp_preview_tool_to_response,
    mcp_server_to_response, AdminCredentialListResponse, AdminCredentialMutationResponse,
    AdminMcpPreviewResponse, AdminMcpServerDetailResponse, AdminMcpServerListResponse,
    AdminRevisionMutationResponse,
};
use crate::sms::gateway::GatewayState;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct CredentialListQuery {
    pub(crate) q: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct McpServerListQuery {
    pub(crate) q: Option<String>,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
}

#[derive(Deserialize)]
pub(crate) struct McpServerUpsertBody {
    pub(crate) server_id: String,
    pub(crate) display_name: Option<String>,
    pub(crate) transport: String,
    pub(crate) stdio: Option<McpStdioBody>,
    pub(crate) http: Option<McpHttpBody>,
    pub(crate) budgets: Option<McpBudgetsBody>,
}

#[derive(Deserialize)]
pub(crate) struct McpServerPreviewBody {
    pub(crate) server_id: Option<String>,
    pub(crate) display_name: Option<String>,
    pub(crate) transport: String,
    pub(crate) stdio: Option<McpStdioBody>,
    pub(crate) http: Option<McpHttpBody>,
    pub(crate) budgets: Option<McpBudgetsBody>,
}

#[derive(Deserialize)]
pub(crate) struct McpStdioBody {
    command: String,
    args: Option<Vec<String>>,
    env: Option<std::collections::HashMap<String, String>>,
    cwd: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct McpHttpBody {
    url: String,
    headers: Option<std::collections::HashMap<String, String>>,
    auth_ref: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct UpsertCredentialBody {
    pub(crate) name: String,
    pub(crate) secret: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) disabled: Option<bool>,
}

#[derive(Deserialize)]
pub(crate) struct McpBudgetsBody {
    tool_timeout_ms: Option<u64>,
    max_concurrency: Option<u64>,
    max_tool_output_bytes: Option<u64>,
}

pub(crate) async fn list_credentials_admin(
    state: GatewayState,
    query: Query<CredentialListQuery>,
) -> Json<AdminCredentialListResponse> {
    let query = query.0;
    let mut client = state.admin_credential_client.clone();
    match client.list_credentials(ListCredentialsRequest {}).await {
        Ok(resp) => {
            let inner = resp.into_inner();
            let mut backend_client = state.ai_backend_control_plane_client.clone();
            let referenced_by_count = match backend_client
                .list_ai_backends(crate::proto::sms::ListAiBackendsRequest {
                    limit: 0,
                    offset: 0,
                    q: String::new(),
                    hosting: String::new(),
                    desired_state: String::new(),
                    provider_name: String::new(),
                    model: String::new(),
                })
                .await
            {
                Ok(resp) => {
                    let mut counts = std::collections::HashMap::<String, usize>::new();
                    for backend in resp.into_inner().backends {
                        let credential_ref = backend.credential_ref.as_deref().unwrap_or("").trim();
                        if credential_ref.is_empty() {
                            continue;
                        }
                        *counts.entry(credential_ref.to_string()).or_insert(0) += 1;
                    }
                    counts
                }
                Err(_) => std::collections::HashMap::new(),
            };
            let mut credentials = inner
                .credentials
                .into_iter()
                .map(|credential| {
                    let referenced = referenced_by_count
                        .get(&credential.name)
                        .copied()
                        .unwrap_or(0);
                    credential_info_to_response(credential, referenced)
                })
                .collect::<Vec<_>>();
            credentials.sort_by(|left, right| right.updated_at_ms.cmp(&left.updated_at_ms));

            let enabled_count = credentials
                .iter()
                .filter(|credential| !credential.disabled)
                .count();
            let disabled_count = credentials.len().saturating_sub(enabled_count);

            if let Some(status) = query.status.as_deref().map(str::trim) {
                match status {
                    "enabled" => credentials.retain(|credential| !credential.disabled),
                    "disabled" => credentials.retain(|credential| credential.disabled),
                    _ => {}
                }
            }
            if let Some(needle) = query
                .q
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                let needle = needle.to_lowercase();
                credentials.retain(|credential| {
                    [
                        credential.name.as_str(),
                        credential.provider_kind.as_str(),
                        credential.description.as_deref().unwrap_or(""),
                    ]
                    .iter()
                    .any(|value| value.to_lowercase().contains(&needle))
                });
            }

            let total_count = credentials.len();
            let offset = query.offset.unwrap_or(0).min(total_count);
            let limit = query.limit.unwrap_or(total_count.saturating_sub(offset));
            let credentials = credentials
                .into_iter()
                .skip(offset)
                .take(limit)
                .collect::<Vec<_>>();
            Json(AdminCredentialListResponse {
                success: true,
                revision: inner.revision,
                total_count,
                enabled_count,
                disabled_count,
                credentials,
                message: None,
            })
        }
        Err(error) => Json(AdminCredentialListResponse {
            success: false,
            revision: 0,
            total_count: 0,
            enabled_count: 0,
            disabled_count: 0,
            credentials: Vec::new(),
            message: Some(error.to_string()),
        }),
    }
}

pub(crate) async fn upsert_credential_admin(
    state: GatewayState,
    body: Json<UpsertCredentialBody>,
) -> Json<AdminCredentialMutationResponse> {
    let body = body.0;
    if body.name.trim().is_empty() {
        return Json(AdminCredentialMutationResponse {
            success: false,
            revision: 0,
            deleted: None,
            message: Some("name is required".to_string()),
        });
    }
    let mut client = state.admin_credential_client.clone();
    let response = match client
        .upsert_credential(UpsertCredentialRequest {
            name: body.name,
            secret: body.secret.unwrap_or_default(),
            description: body.description.unwrap_or_default(),
            disabled: body.disabled.unwrap_or(false),
        })
        .await
    {
        Ok(response) => response.into_inner(),
        Err(error) => {
            return Json(AdminCredentialMutationResponse {
                success: false,
                revision: 0,
                deleted: None,
                message: Some(error.to_string()),
            })
        }
    };
    Json(AdminCredentialMutationResponse {
        success: true,
        revision: response.revision,
        deleted: None,
        message: None,
    })
}

pub(crate) async fn delete_credential_admin(
    state: GatewayState,
    path: Path<String>,
) -> Json<AdminCredentialMutationResponse> {
    let name = path.0;
    if name.trim().is_empty() {
        return Json(AdminCredentialMutationResponse {
            success: false,
            revision: 0,
            deleted: None,
            message: Some("name is required".to_string()),
        });
    }
    let mut client = state.admin_credential_client.clone();
    let response = match client
        .delete_credential(DeleteCredentialRequest { name })
        .await
    {
        Ok(response) => response.into_inner(),
        Err(error) => {
            return Json(AdminCredentialMutationResponse {
                success: false,
                revision: 0,
                deleted: None,
                message: Some(error.to_string()),
            })
        }
    };
    Json(AdminCredentialMutationResponse {
        success: true,
        revision: response.revision,
        deleted: Some(response.deleted),
        message: None,
    })
}

pub(crate) async fn list_mcp_servers(
    state: GatewayState,
    query: Query<McpServerListQuery>,
) -> Json<AdminMcpServerListResponse> {
    let query = query.0;
    let mut client = state.mcp_registry_client.clone();
    let (revision, external, message) = match client
        .list_mcp_servers(crate::proto::sms::ListMcpServersRequest { since_revision: 0 })
        .await
    {
        Ok(response) => {
            let inner = response.into_inner();
            (inner.revision, inner.servers, None)
        }
        Err(error) => (
            0,
            Vec::new(),
            Some(format!("External MCP registry unavailable: {error}")),
        ),
    };
    // Builtins remain selectable when the external registry is unavailable.
    // 外部注册表不可用时，内建能力仍可选择。
    let mut servers = builtin_mcp_responses();
    servers.extend(
        external
            .into_iter()
            .filter(|server| !crate::mcp_catalog::is_builtin(&server.server_id))
            .map(mcp_server_to_response),
    );
    if let Some(needle) = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let needle = needle.to_lowercase();
        servers.retain(|server| {
            let transport = match server.transport {
                1 => "stdio",
                2 => "streamable_http",
                _ => "",
            };
            [
                server.server_id.as_str(),
                server.display_name.as_str(),
                server.kind,
                transport,
                server
                    .stdio
                    .as_ref()
                    .map(|stdio| stdio.command.as_str())
                    .unwrap_or(""),
                server
                    .http
                    .as_ref()
                    .map(|http| http.url.as_str())
                    .unwrap_or(""),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&needle))
        });
    }
    let total_count = servers.len();
    let offset = query.offset.unwrap_or(0).min(total_count);
    let limit = query.limit.unwrap_or(total_count.saturating_sub(offset));
    let servers = servers
        .into_iter()
        .skip(offset)
        .take(limit)
        .collect::<Vec<_>>();
    Json(AdminMcpServerListResponse {
        success: true,
        revision,
        total_count,
        servers,
        message,
    })
}

pub(crate) async fn get_mcp_server(
    state: GatewayState,
    path: Path<String>,
) -> Json<AdminMcpServerDetailResponse> {
    let server_id = path.0;
    if let Some(server) = builtin_mcp_responses()
        .into_iter()
        .find(|server| server.server_id == server_id)
    {
        return Json(AdminMcpServerDetailResponse {
            success: true,
            found: true,
            server: Some(server),
            message: None,
        });
    }
    if server_id.trim().is_empty() {
        return Json(AdminMcpServerDetailResponse {
            success: true,
            found: false,
            server: None,
            message: None,
        });
    }
    let mut client = state.mcp_registry_client.clone();
    let response = match client
        .list_mcp_servers(crate::proto::sms::ListMcpServersRequest { since_revision: 0 })
        .await
    {
        Ok(response) => response.into_inner(),
        Err(error) => {
            return Json(AdminMcpServerDetailResponse {
                success: false,
                found: false,
                server: None,
                message: Some(error.to_string()),
            })
        }
    };

    for server in response.servers {
        if server.server_id != server_id {
            continue;
        }
        return Json(AdminMcpServerDetailResponse {
            success: true,
            found: true,
            server: Some(mcp_server_to_response(server)),
            message: None,
        });
    }

    Json(AdminMcpServerDetailResponse {
        success: true,
        found: false,
        server: None,
        message: None,
    })
}

pub(crate) async fn upsert_mcp_server(
    state: GatewayState,
    body: Json<McpServerUpsertBody>,
) -> Json<AdminRevisionMutationResponse> {
    let body = body.0;
    let record = match build_mcp_record(
        Some(body.server_id),
        body.display_name,
        body.transport,
        body.stdio,
        body.http,
        body.budgets,
        true,
    ) {
        Ok(record) => record,
        Err(message) => {
            return Json(AdminRevisionMutationResponse {
                success: false,
                revision: 0,
                message: Some(message),
            });
        }
    };

    let mut client = state.mcp_registry_client.clone();
    match client
        .upsert_mcp_server(crate::proto::sms::UpsertMcpServerRequest {
            record: Some(record),
        })
        .await
    {
        Ok(response) => Json(AdminRevisionMutationResponse {
            success: true,
            revision: response.into_inner().revision,
            message: None,
        }),
        Err(error) => Json(AdminRevisionMutationResponse {
            success: false,
            revision: 0,
            message: Some(error.to_string()),
        }),
    }
}

pub(crate) async fn preview_mcp_server(
    state: GatewayState,
    body: Json<McpServerPreviewBody>,
) -> Json<AdminMcpPreviewResponse> {
    let body = body.0;
    let transport_name = body.transport.clone();
    let record = match build_mcp_record(
        body.server_id,
        body.display_name,
        body.transport,
        body.stdio,
        body.http,
        body.budgets,
        false,
    ) {
        Ok(record) => record,
        Err(message) => {
            return Json(AdminMcpPreviewResponse {
                success: false,
                transport: None,
                tool_count: 0,
                tools: Vec::new(),
                message: Some(message),
            });
        }
    };

    let credentials = match list_credential_materials(&state).await {
        Ok(credentials) => credentials,
        Err(message) => {
            return Json(AdminMcpPreviewResponse {
                success: false,
                transport: Some(transport_name),
                tool_count: 0,
                tools: Vec::new(),
                message: Some(message),
            });
        }
    };

    // Preview reuses the same transport resolution path as runtime, but injects credential
    // materials fetched from SMS so Web Admin can validate auth_ref before saving.
    // 预览复用与运行时相同的 transport 解析链路，同时注入从 SMS 拉取的 credential materials，
    // 这样 Web Admin 在保存前也能校验 auth_ref。
    match crate::spearlet::mcp::client::preview_list_tools(&record, &credentials).await {
        Ok(tools) => Json(AdminMcpPreviewResponse {
            success: true,
            transport: Some(transport_name.clone()),
            tool_count: tools.len(),
            tools: tools
                .into_iter()
                .map(mcp_preview_tool_to_response)
                .collect::<Vec<_>>(),
            message: None,
        }),
        Err(message) => Json(AdminMcpPreviewResponse {
            success: false,
            transport: Some(transport_name),
            tool_count: 0,
            tools: Vec::new(),
            message: Some(message),
        }),
    }
}

pub(crate) async fn delete_mcp_server(
    state: GatewayState,
    path: Path<String>,
) -> Json<AdminRevisionMutationResponse> {
    let server_id = path.0;
    if server_id.trim().is_empty() {
        return Json(AdminRevisionMutationResponse {
            success: false,
            revision: 0,
            message: Some("server_id is required".to_string()),
        });
    }
    let mut client = state.mcp_registry_client.clone();
    match client
        .delete_mcp_server(crate::proto::sms::DeleteMcpServerRequest {
            server_id: server_id.trim().to_string(),
        })
        .await
    {
        Ok(response) => Json(AdminRevisionMutationResponse {
            success: true,
            revision: response.into_inner().revision,
            message: None,
        }),
        Err(error) => Json(AdminRevisionMutationResponse {
            success: false,
            revision: 0,
            message: Some(error.to_string()),
        }),
    }
}

fn build_mcp_record(
    server_id: Option<String>,
    display_name: Option<String>,
    transport: String,
    stdio: Option<McpStdioBody>,
    http: Option<McpHttpBody>,
    budgets: Option<McpBudgetsBody>,
    require_server_id: bool,
) -> Result<crate::proto::sms::McpServerRecord, String> {
    use crate::proto::sms::{
        McpBudgets, McpHttpConfig, McpServerRecord, McpStdioConfig, McpTransport,
    };

    let server_id = server_id.unwrap_or_default();
    let server_id = server_id.trim().to_string();
    if require_server_id && server_id.is_empty() {
        return Err("server_id is required".to_string());
    }

    let transport = match transport.as_str() {
        "stdio" => McpTransport::Stdio as i32,
        "streamable_http" => McpTransport::StreamableHttp as i32,
        _ => return Err("invalid transport".to_string()),
    };

    let stdio = stdio.map(|stdio| McpStdioConfig {
        command: stdio.command,
        args: stdio.args.unwrap_or_default(),
        env: stdio.env.unwrap_or_default(),
        cwd: stdio.cwd.unwrap_or_default(),
    });
    let http = http.map(|http| McpHttpConfig {
        url: http.url,
        headers: http.headers.unwrap_or_default(),
        auth_ref: http.auth_ref.unwrap_or_default(),
    });
    let budgets = budgets.map(|budgets| McpBudgets {
        tool_timeout_ms: budgets.tool_timeout_ms.unwrap_or(0),
        max_concurrency: budgets.max_concurrency.unwrap_or(0),
        max_tool_output_bytes: budgets.max_tool_output_bytes.unwrap_or(0),
    });

    Ok(McpServerRecord {
        server_id: if server_id.is_empty() {
            "__preview__".to_string()
        } else {
            server_id
        },
        display_name: display_name.unwrap_or_default(),
        transport,
        stdio,
        http,
        budgets,
        updated_at_ms: 0,
    })
}

async fn list_credential_materials(
    state: &GatewayState,
) -> Result<Vec<crate::proto::sms::CredentialMaterial>, String> {
    let mut client = state.admin_credential_client.clone();
    client
        .list_credential_materials(ListCredentialMaterialsRequest {})
        .await
        .map(|response| response.into_inner().credentials)
        .map_err(|error| error.to_string())
}
