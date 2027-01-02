//! Request-local MCP discovery shared by ordinary chat and guest tool orchestration.
//! 普通聊天与 guest 工具编排共用的请求级 MCP 工具发现。

use super::{cchat::ChatSessionSnapshot, DefaultHostApi};
use crate::proto::sms::McpServerRecord;
use crate::spearlet::mcp::{
    budgets::clamp_mcp_list_tools_timeout_ms,
    client::RequestScopedClient,
    policy::{
        decide_mcp_exec_for_target, present_openai_mcp_tools, resolve_mcp_tool_target,
        McpPresentedTool, McpToolCallCatalog,
    },
    registry_sync::McpRegistrySnapshot,
};
use crate::spearlet::param_keys::chat as chat_keys;
use std::time::Duration;

pub(super) struct InjectedMcpToolsSnapshot {
    pub snapshot: ChatSessionSnapshot,
    pub mcp_tool_catalog: McpToolCallCatalog,
}

pub(super) struct ScopedMcpClient {
    client: RequestScopedClient,
}

impl ScopedMcpClient {
    pub fn new() -> Self {
        Self {
            client: RequestScopedClient::default(),
        }
    }

    /// Cleanup is awaited by the owner, including after cancellation, with one total budget.
    /// 所有者在取消后仍等待清理，且整个清理过程共用一个时间预算。
    pub async fn shutdown(&mut self) {
        if self.client.requires_shutdown()
            && tokio::time::timeout(Duration::from_secs(2), self.client.shutdown())
                .await
                .is_err()
        {
            tracing::warn!("request-local MCP cleanup timed out");
        }
    }

    pub async fn call_tool(
        &mut self,
        server: &McpServerRecord,
        name: &str,
        args: &str,
    ) -> Result<serde_json::Value, String> {
        self.client.call_tool(server, name, args).await
    }

    pub async fn inject_tools(
        &mut self,
        snapshot: &ChatSessionSnapshot,
        registry: Option<&McpRegistrySnapshot>,
        builtin_tools: Vec<McpPresentedTool>,
    ) -> InjectedMcpToolsSnapshot {
        let mut out = InjectedMcpToolsSnapshot {
            snapshot: snapshot.clone(),
            mcp_tool_catalog: Default::default(),
        };
        if !snapshot.mcp.is_effectively_enabled() {
            return out;
        }
        append_tools(
            &mut out,
            builtin_tools
                .into_iter()
                .filter(|tool| snapshot.mcp.server_ids.contains(&tool.server_id))
                .collect(),
        );
        let Some(registry) = registry else {
            tracing::debug!(chat_fd = snapshot.fd, "MCP registry unavailable");
            return out;
        };
        for id in &snapshot.mcp.server_ids {
            if crate::mcp_catalog::is_builtin(id) {
                continue;
            }
            let Some(server) = registry
                .servers
                .iter()
                .find(|server| server.server_id == *id)
            else {
                tracing::debug!(chat_fd = snapshot.fd, server_id = id, "unknown MCP server");
                continue;
            };
            let timeout_ms = clamp_mcp_list_tools_timeout_ms(
                server.budgets.as_ref().map(|budget| budget.tool_timeout_ms),
            );
            let tools = match tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                self.client.list_tools(server),
            )
            .await
            {
                Ok(Ok(tools)) => tools,
                Ok(Err(error)) => {
                    tracing::debug!(chat_fd = snapshot.fd, server_id = id, %error, "MCP tools/list failed");
                    continue;
                }
                Err(_) => {
                    tracing::debug!(
                        chat_fd = snapshot.fd,
                        server_id = id,
                        timeout_ms,
                        "MCP tools/list timed out"
                    );
                    continue;
                }
            };
            append_tools(&mut out, present_openai_mcp_tools(id, &tools));
        }
        out
    }
}

fn append_tools(out: &mut InjectedMcpToolsSnapshot, tools: Vec<McpPresentedTool>) {
    for tool in tools {
        out.mcp_tool_catalog
            .insert(tool.public_name, tool.server_id, tool.tool_name);
        out.snapshot.tools.push((0, tool.tool_def_json));
    }
}

impl DefaultHostApi {
    /// Task permission and session selection are both required at discovery and execution.
    /// 发现与执行均要求 Task 授权和 Session 选择同时成立。
    fn cchat_mcp_server_enabled(&self, snapshot: &ChatSessionSnapshot, id: &str) -> bool {
        snapshot.mcp.enabled
            && snapshot
                .mcp
                .server_ids
                .iter()
                .any(|selected| selected == id)
            && self
                .mcp_task_policy
                .as_ref()
                .map_or(!crate::mcp_catalog::is_builtin(id), |policy| {
                    policy.enabled
                        && policy
                            .allowed_server_ids
                            .iter()
                            .any(|allowed| allowed == id)
                })
    }

    pub(super) async fn cchat_inject_mcp_tools(
        &self,
        snapshot: &ChatSessionSnapshot,
        client: &mut ScopedMcpClient,
    ) -> InjectedMcpToolsSnapshot {
        let registry = self.mcp_registry.as_ref().map(|cache| cache.snapshot());
        let mut selected = snapshot.clone();
        selected
            .mcp
            .server_ids
            .retain(|id| self.cchat_mcp_server_enabled(snapshot, id));
        let builtin = self
            .builtin_mcp_registry
            .present_tools(&self.builtin_tool_context());
        let injected = client
            .inject_tools(&selected, registry.as_deref(), builtin)
            .await;
        tracing::debug!(
            chat_fd = snapshot.fd,
            mcp_enabled = snapshot.mcp.enabled,
            selected_servers = ?selected.mcp.server_ids,
            injected_tool_count = injected.snapshot.tools.len().saturating_sub(snapshot.tools.len()),
            "MCP tools resolved"
        );
        injected
    }

    pub(super) async fn cchat_exec_mcp_tool(
        &self,
        snapshot: &ChatSessionSnapshot,
        client: &mut ScopedMcpClient,
        catalog: &McpToolCallCatalog,
        name: &str,
        args: &str,
    ) -> Result<String, String> {
        let target = resolve_mcp_tool_target(catalog, name)?;
        if !self.cchat_mcp_server_enabled(snapshot, &target.server_id) {
            return Err("mcp server not enabled or allowed".into());
        }
        if self.builtin_mcp_registry.contains_server(&target.server_id)
            && catalog.resolve(name).is_none()
        {
            return Err("builtin tool was not advertised in this request".into());
        }
        // Register trusted execution ownership before any file tool can open a file handle.
        // 在文件工具打开句柄前登记可信 execution 归属。
        if target.server_id == "core" && target.tool_name.starts_with("files.") {
            self.file_client()
                .map_err(|code| format!("Filesystem context unavailable: {code}"))?;
        }
        if let Some(outcome) = self
            .builtin_mcp_registry
            .call_tool(self.builtin_tool_context(), &target, args)
            .await
        {
            let value = serde_json::to_string(&outcome?).map_err(|error| error.to_string())?;
            let limit = snapshot
                .params
                .get(chat_keys::MAX_TOOL_OUTPUT_BYTES)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(64 * 1024);
            // File cursors and binary payloads must never be silently truncated.
            // 文件游标与二进制载荷绝不能静默截断。
            if target.server_id == "core"
                && target.tool_name.starts_with("files.")
                && value.len() as u64 > limit
            {
                return Err(
                    "File tool output exceeds the configured limit; request a smaller page or read"
                        .to_string(),
                );
            }
            return Ok(truncate_output(value, limit));
        }
        let cache = self
            .mcp_registry
            .as_ref()
            .ok_or("mcp registry not available")?;
        let registry = cache.snapshot();
        let server = registry
            .servers
            .iter()
            .find(|server| server.server_id == target.server_id)
            .ok_or("unknown mcp server")?;
        let decision =
            decide_mcp_exec_for_target(&snapshot.mcp, &snapshot.params, server, &target)?;
        let value = tokio::time::timeout(
            Duration::from_millis(decision.timeout_ms),
            client.call_tool(server, &decision.tool_name, args),
        )
        .await
        .map_err(|_| "mcp tool timeout".to_string())??;
        let output = serde_json::to_string(&value).map_err(|error| error.to_string())?;
        Ok(truncate_output(output, decision.max_tool_output_bytes))
    }
}

/// Byte limits may split a Unicode scalar; keep a valid UTF-8 prefix instead of panicking.
/// 字节上限可能落在 Unicode 字符内部，保留合法 UTF-8 前缀，避免 panic。
fn truncate_output(mut output: String, limit: u64) -> String {
    let mut end = usize::try_from(limit)
        .unwrap_or(usize::MAX)
        .min(output.len());
    while !output.is_char_boundary(end) {
        end -= 1;
    }
    output.truncate(end);
    output
}

#[cfg(test)]
mod tests {
    use super::truncate_output;

    #[tokio::test]
    async fn builtin_execution_rechecks_task_and_session_policy() {
        use super::*;
        use crate::spearlet::execution::runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType};
        use crate::spearlet::mcp::task_subset::McpTaskPolicy;
        use std::sync::Arc;
        // A stale catalog or legacy namespaced call cannot bypass the current policy.
        // 旧目录或传统命名空间调用不能绕过当前策略。
        for (task_enabled, allowed, session_enabled, selected) in [
            (false, true, true, true),
            (true, false, true, true),
            (true, true, false, true),
            (true, true, true, false),
        ] {
            let api = DefaultHostApi::new(RuntimeConfig {
                runtime_type: RuntimeType::Wasm,
                settings: Default::default(),
                global_environment: Default::default(),
                spearlet_config: None,
                project_files: Default::default(),
                resource_pool: ResourcePoolConfig::default(),
            })
            .with_instance_id("agent".into())
            .with_task_policy(
                "task".into(),
                Arc::new(McpTaskPolicy {
                    enabled: task_enabled,
                    default_enabled_server_ids: vec!["core".into()],
                    allowed_server_ids: if allowed { vec!["core".into()] } else { vec![] },
                }),
            );
            let fd = api.cchat_create();
            let mut snapshot = api.cchat_snapshot(fd).unwrap();
            snapshot.mcp.enabled = session_enabled;
            snapshot.mcp.server_ids = if selected {
                vec!["core".into()]
            } else {
                vec![]
            };
            let mut catalog = McpToolCallCatalog::default();
            catalog.insert("alias".into(), "core".into(), "mailbox.get_state".into());
            let mut client = ScopedMcpClient::new();
            for name in ["alias", "mcp.core.mailbox.get_state"] {
                assert_eq!(
                    api.cchat_exec_mcp_tool(&snapshot, &mut client, &catalog, name, "{}")
                        .await,
                    Err("mcp server not enabled or allowed".into())
                );
            }
            assert!(api
                .cchat_inject_mcp_tools(&snapshot, &mut client)
                .await
                .snapshot
                .tools
                .is_empty());
            api.shutdown().await;
        }
    }

    #[test]
    fn output_budget_keeps_unicode_boundaries_and_handles_zero_or_large_limits() {
        // A byte budget must not panic in the middle of a multibyte tool result.
        // 字节预算不得在多字节工具结果的字符中间引发 panic。
        assert_eq!(truncate_output("a中文".into(), 3), "a");
        assert_eq!(truncate_output("a中文".into(), 4), "a中");
        assert_eq!(truncate_output("a中文".into(), 0), "");
        assert_eq!(truncate_output("a中文".into(), u64::MAX), "a中文");
    }
}
