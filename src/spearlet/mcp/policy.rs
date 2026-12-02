use crate::proto::sms::McpServerRecord;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

use crate::spearlet::mcp::budgets::{clamp_mcp_max_tool_output_bytes, clamp_mcp_tool_timeout_ms};
use crate::spearlet::param_keys::{chat as chat_keys, mcp as mcp_keys};

#[derive(Clone, Debug, Default)]
pub struct McpSessionParams {
    pub enabled: bool,
    pub server_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpExecDecision {
    pub server_id: String,
    pub tool_name: String,
    pub timeout_ms: u64,
    pub max_tool_output_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpToolTarget {
    pub server_id: String,
    pub tool_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpPresentedTool {
    pub public_name: String,
    pub server_id: String,
    pub tool_name: String,
    pub tool_def_json: String,
}

#[derive(Clone, Debug, Default)]
pub struct McpToolCallCatalog {
    entries: HashMap<String, McpToolTarget>,
}

impl McpToolCallCatalog {
    pub fn insert(&mut self, public_name: String, server_id: String, tool_name: String) {
        self.entries.insert(
            public_name,
            McpToolTarget {
                server_id,
                tool_name,
            },
        );
    }

    pub fn resolve(&self, public_name: &str) -> Option<&McpToolTarget> {
        self.entries.get(public_name)
    }
}

impl McpSessionParams {
    pub fn is_effectively_enabled(&self) -> bool {
        self.enabled && !self.server_ids.is_empty()
    }

    pub fn materialize_into(&self, params: &mut HashMap<String, Value>) {
        if !self.is_effectively_enabled() {
            return;
        }
        params.insert(mcp_keys::param::ENABLED.to_string(), Value::Bool(true));
        params.insert(
            mcp_keys::param::SERVER_IDS.to_string(),
            Value::Array(
                self.server_ids
                    .iter()
                    .map(|s| Value::String(s.clone()))
                    .collect(),
            ),
        );
    }
}

#[cfg(test)]
fn encode_tool_token(s: &str) -> String {
    URL_SAFE_NO_PAD.encode(s.as_bytes())
}

fn decode_tool_token(s: &str) -> Result<String, String> {
    let bytes = URL_SAFE_NO_PAD
        .decode(s.as_bytes())
        .map_err(|_| "invalid mcp tool name".to_string())?;
    String::from_utf8(bytes).map_err(|_| "invalid mcp tool name".to_string())
}

#[cfg(test)]
fn encode_openai_mcp_tool_name(server_id: &str, tool_name: &str) -> String {
    format!(
        "{}{}__{}",
        mcp_keys::tool::NAMESPACE_PREFIX_DBL_UNDERSCORE,
        encode_tool_token(server_id),
        encode_tool_token(tool_name)
    )
}

/// Build one provider-facing alias that stays short enough for strict function-name limits while
/// still remaining understandable in logs.
/// 构造一个面向 provider 的短别名，在满足严格函数名长度限制的同时，仍然保留一定日志可读性。
fn make_openai_mcp_tool_alias(server_id: &str, tool_name: &str) -> String {
    const MAX_ALIAS_LEN: usize = 64;
    const HASH_HEX_LEN: usize = 12;
    const SERVER_SLUG_LEN: usize = 12;
    const TOOL_SLUG_LEN: usize = 24;

    let server_slug = slugify_alias_component(server_id, SERVER_SLUG_LEN, "server");
    let tool_slug = slugify_alias_component(tool_name, TOOL_SLUG_LEN, "tool");
    let hash = short_pair_hash(server_id, tool_name, HASH_HEX_LEN);
    let mut alias = format!("mcp_{}_{}_{}", server_slug, tool_slug, hash);
    if alias.len() > MAX_ALIAS_LEN {
        alias.truncate(MAX_ALIAS_LEN);
    }
    alias
}

/// Keep only provider-safe ASCII identifier characters and collapse separators so the resulting
/// alias is deterministic and compact.
/// 仅保留 provider 安全的 ASCII 标识符字符并折叠分隔符，确保生成的别名稳定且紧凑。
fn slugify_alias_component(input: &str, max_len: usize, fallback: &str) -> String {
    let mut out = String::with_capacity(max_len.min(input.len()));
    let mut last_was_separator = false;

    for ch in input.chars() {
        if out.len() >= max_len {
            break;
        }
        let normalized = if ch.is_ascii_alphanumeric() {
            Some(ch.to_ascii_lowercase())
        } else if ch == '_' || ch == '-' || ch == '.' {
            Some('_')
        } else {
            None
        };

        match normalized {
            Some('_') if out.is_empty() || last_was_separator => {}
            Some(value) => {
                out.push(value);
                last_was_separator = value == '_';
            }
            None => {}
        }
    }

    while out.ends_with('_') {
        out.pop();
    }

    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

/// Use a deterministic hash suffix so aliases remain stable and effectively collision-free even
/// when multiple servers expose similarly named tools.
/// 使用稳定哈希后缀，让别名在多个 server 暴露相似工具名时仍保持稳定且几乎无冲突。
fn short_pair_hash(server_id: &str, tool_name: &str, hex_len: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(server_id.as_bytes());
    hasher.update([0]);
    hasher.update(tool_name.as_bytes());
    let digest = hasher.finalize();
    let hex = digest
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect::<String>();
    hex[..hex_len.min(hex.len())].to_string()
}

pub fn parse_namespaced_mcp_tool_name(namespaced: &str) -> Result<(String, String), String> {
    if let Some(rest) = namespaced.strip_prefix(mcp_keys::tool::NAMESPACE_PREFIX_DBL_UNDERSCORE) {
        let mut it = rest.splitn(2, "__");
        let sid_enc = it.next().unwrap_or("");
        let tool_enc = it.next().unwrap_or("");
        if sid_enc.is_empty() || tool_enc.is_empty() {
            return Err("invalid mcp tool name".to_string());
        }
        let server_id = decode_tool_token(sid_enc)?;
        let tool_name = decode_tool_token(tool_enc)?;
        if server_id.is_empty() || tool_name.is_empty() {
            return Err("invalid mcp tool name".to_string());
        }
        return Ok((server_id, tool_name));
    }

    let rest = namespaced
        .strip_prefix(mcp_keys::tool::NAMESPACE_PREFIX_DOT)
        .unwrap_or(namespaced);
    let (server_id, tool_name) = rest
        .split_once('.')
        .ok_or_else(|| "invalid mcp tool name".to_string())?;
    if server_id.is_empty() || tool_name.is_empty() {
        return Err("invalid mcp tool name".to_string());
    }
    Ok((server_id.to_string(), tool_name.to_string()))
}

pub fn resolve_mcp_tool_target(
    catalog: &McpToolCallCatalog,
    public_name: &str,
) -> Result<McpToolTarget, String> {
    if let Some(target) = catalog.resolve(public_name) {
        return Ok(target.clone());
    }

    let (server_id, tool_name) = parse_namespaced_mcp_tool_name(public_name)?;
    Ok(McpToolTarget {
        server_id,
        tool_name,
    })
}

pub fn decide_mcp_exec_for_target(
    session: &McpSessionParams,
    params: &HashMap<String, Value>,
    server: &McpServerRecord,
    target: &McpToolTarget,
) -> Result<McpExecDecision, String> {
    if server.server_id != target.server_id {
        return Err("unknown mcp server".to_string());
    }
    if !session
        .server_ids
        .iter()
        .any(|sid| sid == &target.server_id)
    {
        return Err("mcp server not enabled in session".to_string());
    }

    let timeout_ms = clamp_mcp_tool_timeout_ms(server.budgets.as_ref().map(|b| b.tool_timeout_ms));
    let max_tool_output_bytes = clamp_mcp_max_tool_output_bytes(
        params
            .get(chat_keys::MAX_TOOL_OUTPUT_BYTES)
            .and_then(|v| v.as_u64()),
    );

    Ok(McpExecDecision {
        server_id: target.server_id.clone(),
        tool_name: target.tool_name.clone(),
        timeout_ms,
        max_tool_output_bytes,
    })
}

pub fn decide_mcp_exec(
    session: &McpSessionParams,
    params: &HashMap<String, Value>,
    server: &McpServerRecord,
    namespaced_tool_name: &str,
) -> Result<McpExecDecision, String> {
    let target = resolve_mcp_tool_target(&McpToolCallCatalog::default(), namespaced_tool_name)?;
    decide_mcp_exec_for_target(session, params, server, &target)
}

pub fn present_openai_mcp_tools(
    server_id: &str,
    tools: &[serde_json::Value],
) -> Vec<McpPresentedTool> {
    let mut out = Vec::new();
    for t in tools.iter() {
        let name = t.get("name").and_then(|x| x.as_str()).unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let public_name = make_openai_mcp_tool_alias(server_id, name);
        let desc = t.get("description").and_then(|x| x.as_str()).unwrap_or("");
        let params = t
            .get("inputSchema")
            .cloned()
            .or_else(|| t.get("input_schema").cloned())
            .unwrap_or_else(|| serde_json::json!({"type":"object"}));
        let tool_def = serde_json::json!({
            "type": "function",
            "function": {
                "name": public_name,
                "description": desc,
                "parameters": params
            }
        });
        if let Ok(s) = serde_json::to_string(&tool_def) {
            out.push(McpPresentedTool {
                public_name,
                server_id: server_id.to_string(),
                tool_name: name.to_string(),
                tool_def_json: s,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{McpBudgets, McpServerRecord, McpTransport};
    use crate::spearlet::mcp::budgets::{
        DEFAULT_MCP_MAX_TOOL_OUTPUT_BYTES, DEFAULT_MCP_TOOL_TIMEOUT_MS,
        MAX_MCP_MAX_TOOL_OUTPUT_BYTES, MAX_MCP_TOOL_TIMEOUT_MS,
    };

    #[test]
    fn test_parse_namespaced() {
        assert_eq!(
            parse_namespaced_mcp_tool_name("mcp.fs.read_file").unwrap(),
            ("fs".to_string(), "read_file".to_string())
        );
        assert_eq!(
            parse_namespaced_mcp_tool_name(&encode_openai_mcp_tool_name("fs", "read_file"))
                .unwrap(),
            ("fs".to_string(), "read_file".to_string())
        );
        assert!(parse_namespaced_mcp_tool_name("mcp.fs").is_err());
    }

    #[test]
    fn test_present_openai_mcp_tools_uses_short_public_alias() {
        let tools = vec![
            serde_json::json!({"name":"read_file","description":"d"}),
            serde_json::json!({"name":"delete_file","description":"d"}),
        ];
        let out = present_openai_mcp_tools("fs", &tools);
        assert_eq!(out.len(), 2);
        let v: serde_json::Value = serde_json::from_str(&out[0].tool_def_json).unwrap();
        assert_eq!(
            v["function"]["name"],
            Value::String(out[0].public_name.clone())
        );
        assert!(out[0].public_name.len() <= 64);
        assert_eq!(out[0].server_id, "fs");
        assert_eq!(out[0].tool_name, "read_file");
    }

    #[test]
    fn test_resolve_mcp_tool_target_prefers_catalog_alias() {
        let mut catalog = McpToolCallCatalog::default();
        catalog.insert(
            "mcp_fs_read_file_deadbeef".to_string(),
            "filesystem-prod".to_string(),
            "read_file".to_string(),
        );

        let target = resolve_mcp_tool_target(&catalog, "mcp_fs_read_file_deadbeef").unwrap();
        assert_eq!(
            target,
            McpToolTarget {
                server_id: "filesystem-prod".to_string(),
                tool_name: "read_file".to_string(),
            }
        );
    }

    #[test]
    fn test_present_openai_mcp_tools_keeps_alias_within_provider_limit_for_long_names() {
        let tools = vec![serde_json::json!({
            "name":"read_file_from_extremely_verbose_directory_structure_with_suffix",
            "description":"d"
        })];
        let out = present_openai_mcp_tools(
            "filesystem-production-region-primary-with-extra-words",
            &tools,
        );
        assert_eq!(out.len(), 1);
        assert!(out[0].public_name.len() <= 64);
        assert!(out[0].public_name.starts_with("mcp_"));
    }

    #[test]
    fn test_decide_exec_uses_budgets_and_limits() {
        let session = McpSessionParams {
            enabled: true,
            server_ids: vec!["fs".to_string()],
            ..Default::default()
        };

        let mut params = std::collections::HashMap::new();
        params.insert(
            "max_tool_output_bytes".to_string(),
            serde_json::Value::Number(1024.into()),
        );

        let server = McpServerRecord {
            server_id: "fs".to_string(),
            display_name: "".to_string(),
            transport: McpTransport::Stdio as i32,
            stdio: None,
            http: None,
            budgets: Some(McpBudgets {
                tool_timeout_ms: 1234,
                max_concurrency: 0,
                max_tool_output_bytes: 0,
            }),
            updated_at_ms: 0,
        };

        let d = decide_mcp_exec(&session, &params, &server, "mcp.fs.read_file").unwrap();
        assert_eq!(d.timeout_ms, 1234);
        assert_eq!(d.max_tool_output_bytes, 1024);
        assert_eq!(d.tool_name, "read_file");
    }

    #[test]
    fn test_decide_exec_uses_default_budget_constants() {
        let session = McpSessionParams {
            enabled: true,
            server_ids: vec!["fs".to_string()],
            ..Default::default()
        };

        let params = std::collections::HashMap::new();
        let server = McpServerRecord {
            server_id: "fs".to_string(),
            display_name: "".to_string(),
            transport: McpTransport::Stdio as i32,
            stdio: None,
            http: None,
            budgets: None,
            updated_at_ms: 0,
        };

        let d = decide_mcp_exec(&session, &params, &server, "mcp.fs.read_file").unwrap();
        assert_eq!(d.timeout_ms, DEFAULT_MCP_TOOL_TIMEOUT_MS);
        assert_eq!(d.max_tool_output_bytes, DEFAULT_MCP_MAX_TOOL_OUTPUT_BYTES);
    }

    #[test]
    fn test_decide_exec_clamps_to_constant_limits() {
        let session = McpSessionParams {
            enabled: true,
            server_ids: vec!["fs".to_string()],
            ..Default::default()
        };

        let mut params = std::collections::HashMap::new();
        params.insert(
            chat_keys::MAX_TOOL_OUTPUT_BYTES.to_string(),
            serde_json::Value::Number((MAX_MCP_MAX_TOOL_OUTPUT_BYTES * 2).into()),
        );

        let server = McpServerRecord {
            server_id: "fs".to_string(),
            display_name: "".to_string(),
            transport: McpTransport::Stdio as i32,
            stdio: None,
            http: None,
            budgets: Some(McpBudgets {
                tool_timeout_ms: MAX_MCP_TOOL_TIMEOUT_MS * 2,
                max_concurrency: 0,
                max_tool_output_bytes: 0,
            }),
            updated_at_ms: 0,
        };

        let d = decide_mcp_exec(&session, &params, &server, "mcp.fs.read_file").unwrap();
        assert_eq!(d.timeout_ms, MAX_MCP_TOOL_TIMEOUT_MS);
        assert_eq!(d.max_tool_output_bytes, MAX_MCP_MAX_TOOL_OUTPUT_BYTES);
    }
}
