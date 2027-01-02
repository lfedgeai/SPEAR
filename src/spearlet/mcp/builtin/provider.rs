//! Builtin MCP provider abstractions / 内建 MCP provider 抽象

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::spearlet::config::SpearletConfig;
use crate::spearlet::execution::runtime::RuntimeConfig;
use crate::spearlet::mcp::builtin::core::CoreBuiltinProvider;
use crate::spearlet::mcp::policy::{present_openai_mcp_tools, McpPresentedTool, McpToolTarget};

/// Trusted context derived from runtime rather than model input.
/// 从 runtime 派生而来的可信上下文，而不是来自模型输入。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuiltinToolContext {
    /// Current instance id if available / 当前 instance id（若可用）
    pub instance_id: Option<String>,
    /// Current task id if available / 当前 task id（若可用）
    pub task_id: Option<String>,
    /// Current execution id if available / 当前 execution id（若可用）
    pub execution_id: Option<String>,
}

impl BuiltinToolContext {
    /// Resolve the default agent mailbox id.
    /// 解析默认 agent mailbox id。
    pub fn default_agent_mailbox_id(&self) -> Result<String, String> {
        self.instance_id
            .as_ref()
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!("agent/{value}"))
            .ok_or_else(|| "instance_id is unavailable for mailbox access".to_string())
    }

    /// Resolve the sender identity used for mailbox messages.
    /// 解析 mailbox 消息使用的发送方标识。
    pub fn sender_id(&self) -> Result<String, String> {
        self.default_agent_mailbox_id()
    }

    /// Resolve one human-readable sender label when possible.
    /// 在可能时解析一个人类可读的发送方标签。
    pub fn sender_label(&self) -> Option<String> {
        self.task_id
            .as_ref()
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!("task:{value}"))
    }
}

/// Builtin MCP provider abstraction.
/// 内建 MCP provider 抽象。
#[async_trait]
pub trait BuiltinMcpProvider: Send + Sync {
    /// Stable server id such as `core`.
    /// 稳定的 server id，例如 `core`。
    fn server_id(&self) -> &'static str;

    /// Human-readable display name.
    /// 人类可读的展示名称。
    fn display_name(&self) -> &'static str;

    /// List builtin tools exposed by this provider.
    /// 列出该 provider 暴露的内建工具。
    fn list_tools(&self, ctx: &BuiltinToolContext) -> Vec<Value>;

    /// Execute one builtin tool call.
    /// 执行一次内建工具调用。
    async fn call_tool(
        &self,
        ctx: BuiltinToolContext,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<Value, String>;
}

/// Registry for builtin MCP providers.
/// 内建 MCP provider 注册表。
#[derive(Clone, Default)]
pub struct BuiltinMcpRegistry {
    providers: BTreeMap<String, Arc<dyn BuiltinMcpProvider>>,
}

impl std::fmt::Debug for BuiltinMcpRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuiltinMcpRegistry")
            .field("providers", &self.providers.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spearlet::execution::runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType};
    use std::collections::HashMap;

    #[test]
    fn test_builtin_tool_context_resolves_default_agent_mailbox() {
        let ctx = BuiltinToolContext {
            instance_id: Some("instance-1".to_string()),
            task_id: None,
            execution_id: None,
        };
        assert_eq!(
            ctx.default_agent_mailbox_id().unwrap(),
            "agent/instance-1".to_string()
        );
        assert_eq!(ctx.sender_id().unwrap(), "agent/instance-1".to_string());
    }

    #[test]
    fn test_builtin_registry_always_includes_core_tools() {
        let runtime_config = RuntimeConfig {
            runtime_type: RuntimeType::Process,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: ResourcePoolConfig::default(),
        };
        let registry = BuiltinMcpRegistry::from_runtime_config(&runtime_config);
        assert!(registry.contains_server("core"));
        let tools = registry.present_tools(&BuiltinToolContext {
            instance_id: Some("instance-1".to_string()),
            task_id: None,
            execution_id: None,
        });
        assert!(tools.iter().any(|tool| tool.server_id == "core"));
        assert!(tools
            .iter()
            .any(|tool| tool.tool_name == "mailbox.get_state"));
    }

    #[test]
    fn test_builtin_registry_hides_mailbox_tools_without_agent_identity() {
        let runtime_config = RuntimeConfig {
            runtime_type: RuntimeType::Process,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: ResourcePoolConfig::default(),
        };
        let registry = BuiltinMcpRegistry::from_runtime_config(&runtime_config);
        assert!(registry.contains_server("core"));
        let tools = registry.present_tools(&BuiltinToolContext::default());
        assert!(tools.is_empty());
    }
}

impl BuiltinMcpRegistry {
    /// Construct a new registry from provider instances.
    /// 基于 provider 实例构造一个新注册表。
    pub fn new(providers: Vec<Arc<dyn BuiltinMcpProvider>>) -> Self {
        let providers = providers
            .into_iter()
            .map(|provider| (provider.server_id().to_string(), provider))
            .collect();
        Self { providers }
    }

    /// Build the default builtin registry for one runtime.
    /// 为一个 runtime 构建默认的内建注册表。
    pub fn from_runtime_config(runtime_config: &RuntimeConfig) -> Self {
        let spearlet_config: Option<SpearletConfig> = runtime_config.spearlet_config.clone();
        Self::new(vec![Arc::new(CoreBuiltinProvider::new(
            spearlet_config,
            runtime_config.project_files.clone(),
        ))])
    }

    /// Return whether one server id belongs to builtin MCP.
    /// 判断某个 server id 是否属于内建 MCP。
    pub fn contains_server(&self, server_id: &str) -> bool {
        self.providers.contains_key(server_id)
    }

    /// Discover providers without opening clients or executing tools.
    /// 发现 provider，不创建客户端或执行工具。
    pub fn discovery(&self, ctx: &BuiltinToolContext) -> Vec<Value> {
        self.providers
            .values()
            .map(|provider| {
                let available = !provider.list_tools(ctx).is_empty();
                serde_json::json!({
                    "server_id": provider.server_id(),
                    "display_name": provider.display_name(),
                    "kind": "builtin",
                    "transport": "builtin",
                    "is_available": available,
                    "unavailable_reason": if available { None } else {
                        Some("trusted runtime identity unavailable")
                    },
                })
            })
            .collect()
    }

    /// Present builtin tools in the same format used by external MCP tools.
    /// 以与外部 MCP 工具一致的格式暴露内建工具。
    pub fn present_tools(&self, ctx: &BuiltinToolContext) -> Vec<McpPresentedTool> {
        let mut out = Vec::new();
        for provider in self.providers.values() {
            out.extend(present_openai_mcp_tools(
                provider.server_id(),
                &provider.list_tools(ctx),
            ));
        }
        out
    }

    /// Dispatch one builtin tool target.
    /// 分发一个内建工具目标。
    pub async fn call_tool(
        &self,
        ctx: BuiltinToolContext,
        target: &McpToolTarget,
        arguments_json: &str,
    ) -> Option<Result<Value, String>> {
        let provider = self.providers.get(&target.server_id)?;
        Some(
            provider
                .call_tool(ctx, &target.tool_name, arguments_json)
                .await,
        )
    }
}
