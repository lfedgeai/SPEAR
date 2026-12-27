//! Shared admin API mapping helpers for SMS.
//! SMS 的管理端 API 共享映射辅助模块。
//!
//! This module centralizes typed response models used by Web Admin handlers
//! so endpoint implementations can focus on orchestration and validation.
//! 此模块集中管理 Web Admin handler 使用的类型化响应模型，让接口实现专注于编排与校验。

use serde::Serialize;
use std::collections::HashMap;

use crate::proto::sms::{CredentialInfo, McpServerRecord};

fn empty_string_as_optional(value: String) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminCredentialInfoResponse {
    pub(crate) name: String,
    pub(crate) provider_kind: String,
    pub(crate) version: u64,
    pub(crate) description: Option<String>,
    pub(crate) disabled: bool,
    pub(crate) created_at_ms: i64,
    pub(crate) updated_at_ms: i64,
    pub(crate) referenced_by_count: usize,
}

pub(crate) fn credential_info_to_response(
    credential: CredentialInfo,
    referenced_by_count: usize,
) -> AdminCredentialInfoResponse {
    AdminCredentialInfoResponse {
        name: credential.name,
        provider_kind: credential.provider_kind,
        version: credential.version,
        description: empty_string_as_optional(credential.description),
        disabled: credential.disabled,
        created_at_ms: credential.created_at_ms,
        updated_at_ms: credential.updated_at_ms,
        referenced_by_count,
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminCredentialListResponse {
    pub(crate) success: bool,
    pub(crate) revision: u64,
    pub(crate) total_count: usize,
    pub(crate) enabled_count: usize,
    pub(crate) disabled_count: usize,
    pub(crate) credentials: Vec<AdminCredentialInfoResponse>,
    pub(crate) message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminCredentialMutationResponse {
    pub(crate) success: bool,
    pub(crate) revision: u64,
    pub(crate) deleted: Option<bool>,
    pub(crate) message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpStdioResponse {
    pub(crate) command: String,
    pub(crate) args: Vec<String>,
    pub(crate) env: HashMap<String, String>,
    pub(crate) cwd: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpHttpResponse {
    pub(crate) url: String,
    pub(crate) headers: HashMap<String, String>,
    pub(crate) auth_ref: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpBudgetsResponse {
    pub(crate) tool_timeout_ms: u64,
    pub(crate) max_concurrency: u64,
    pub(crate) max_tool_output_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpServerResponse {
    pub(crate) server_id: String,
    pub(crate) display_name: String,
    pub(crate) kind: &'static str,
    pub(crate) is_enabled_by_default: bool,
    pub(crate) transport: i32,
    pub(crate) stdio: Option<AdminMcpStdioResponse>,
    pub(crate) http: Option<AdminMcpHttpResponse>,
    pub(crate) budgets: Option<AdminMcpBudgetsResponse>,
    pub(crate) updated_at_ms: u64,
}

pub(crate) fn mcp_server_to_response(record: McpServerRecord) -> AdminMcpServerResponse {
    AdminMcpServerResponse {
        server_id: record.server_id,
        display_name: record.display_name,
        kind: "external",
        is_enabled_by_default: false,
        transport: record.transport,
        stdio: record.stdio.map(|stdio| AdminMcpStdioResponse {
            command: stdio.command,
            args: stdio.args,
            env: stdio.env,
            cwd: stdio.cwd,
        }),
        http: record.http.map(|http| AdminMcpHttpResponse {
            url: http.url,
            headers: http.headers,
            auth_ref: http.auth_ref,
        }),
        budgets: record.budgets.map(|budget| AdminMcpBudgetsResponse {
            tool_timeout_ms: budget.tool_timeout_ms,
            max_concurrency: budget.max_concurrency,
            max_tool_output_bytes: budget.max_tool_output_bytes,
        }),
        updated_at_ms: record.updated_at_ms,
    }
}

/// Builtin metadata is composed into read views, never persisted as an external server.
/// 内建元数据仅合并进读取视图，不作为外部 server 持久化。
pub(crate) fn builtin_mcp_responses() -> Vec<AdminMcpServerResponse> {
    crate::mcp_catalog::BUILTINS
        .iter()
        .map(|provider| AdminMcpServerResponse {
            server_id: provider.server_id.into(),
            display_name: provider.display_name.into(),
            kind: "builtin",
            is_enabled_by_default: provider.enabled_by_default,
            transport: 0,
            stdio: None,
            http: None,
            budgets: None,
            updated_at_ms: 0,
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpServerListResponse {
    pub(crate) success: bool,
    pub(crate) revision: u64,
    pub(crate) total_count: usize,
    pub(crate) servers: Vec<AdminMcpServerResponse>,
    pub(crate) message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpServerDetailResponse {
    pub(crate) success: bool,
    pub(crate) found: bool,
    pub(crate) server: Option<AdminMcpServerResponse>,
    pub(crate) message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminRevisionMutationResponse {
    pub(crate) success: bool,
    pub(crate) revision: u64,
    pub(crate) message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpPreviewToolResponse {
    pub(crate) name: String,
    pub(crate) title: Option<String>,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AdminMcpPreviewResponse {
    pub(crate) success: bool,
    pub(crate) transport: Option<String>,
    pub(crate) tool_count: usize,
    pub(crate) tools: Vec<AdminMcpPreviewToolResponse>,
    pub(crate) message: Option<String>,
}

pub(crate) fn mcp_preview_tool_to_response(
    value: serde_json::Value,
) -> AdminMcpPreviewToolResponse {
    let object = value.as_object();
    let name = object
        .and_then(|map| map.get("name"))
        .and_then(|value| value.as_str())
        .unwrap_or("<unnamed>")
        .to_string();
    let title = object
        .and_then(|map| map.get("title"))
        .and_then(|value| value.as_str())
        .map(ToString::to_string);
    let description = object
        .and_then(|map| map.get("description"))
        .and_then(|value| value.as_str())
        .map(ToString::to_string);
    AdminMcpPreviewToolResponse {
        name,
        title,
        description,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{McpBudgets, McpHttpConfig, McpStdioConfig, McpTransport};

    #[test]
    fn credential_mapping_keeps_reference_count() {
        let response = credential_info_to_response(
            CredentialInfo {
                name: "cred-a".to_string(),
                provider_kind: "openai".to_string(),
                version: 1,
                description: "desc".to_string(),
                disabled: false,
                created_at_ms: 10,
                updated_at_ms: 20,
            },
            3,
        );

        assert_eq!(response.name, "cred-a");
        assert_eq!(response.referenced_by_count, 3);
        assert_eq!(response.description.as_deref(), Some("desc"));
    }

    #[test]
    fn mcp_server_mapping_keeps_nested_fields() {
        let response = mcp_server_to_response(McpServerRecord {
            server_id: "srv-1".to_string(),
            display_name: "server".to_string(),
            transport: McpTransport::Stdio as i32,
            stdio: Some(McpStdioConfig {
                command: "node".to_string(),
                args: vec!["mcp.js".to_string()],
                env: HashMap::from([("ENV".to_string(), "prod".to_string())]),
                cwd: "/tmp".to_string(),
            }),
            http: Some(McpHttpConfig {
                url: "https://example.com/mcp".to_string(),
                headers: HashMap::from([("Authorization".to_string(), "Bearer token".to_string())]),
                auth_ref: "auth-a".to_string(),
            }),
            budgets: Some(McpBudgets {
                tool_timeout_ms: 1000,
                max_concurrency: 2,
                max_tool_output_bytes: 4096,
            }),
            updated_at_ms: 30,
        });

        assert_eq!(response.server_id, "srv-1");
        assert_eq!(
            response
                .stdio
                .as_ref()
                .and_then(|stdio| stdio.env.get("ENV"))
                .map(String::as_str),
            Some("prod")
        );
    }
}
