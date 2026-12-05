//! Builtin `core` MCP provider / 内建 `core` MCP provider

use async_trait::async_trait;
use serde_json::Value;

use crate::spearlet::config::SpearletConfig;
use crate::spearlet::mcp::builtin::mailbox::MailboxBuiltinDomain;
use crate::spearlet::mcp::builtin::provider::{BuiltinMcpProvider, BuiltinToolContext};

/// Builtin provider that hosts system-native MCP capabilities.
/// 承载系统原生 MCP 能力的内建 provider。
#[derive(Debug, Clone)]
pub struct CoreBuiltinProvider {
    mailbox: MailboxBuiltinDomain,
}

impl CoreBuiltinProvider {
    /// Create one `core` provider.
    /// 创建一个 `core` provider。
    pub fn new(config: Option<SpearletConfig>) -> Self {
        Self {
            mailbox: MailboxBuiltinDomain::new(config),
        }
    }
}

#[async_trait]
impl BuiltinMcpProvider for CoreBuiltinProvider {
    fn server_id(&self) -> &'static str {
        "core"
    }

    fn display_name(&self) -> &'static str {
        "Core Builtin"
    }

    fn list_tools(&self, ctx: &BuiltinToolContext) -> Vec<Value> {
        self.mailbox.tools(ctx)
    }

    async fn call_tool(
        &self,
        ctx: BuiltinToolContext,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<Value, String> {
        if tool_name.starts_with("mailbox.") {
            return self.mailbox.call_tool(ctx, tool_name, arguments_json).await;
        }
        Err(format!("unknown core builtin tool: {tool_name}"))
    }
}
