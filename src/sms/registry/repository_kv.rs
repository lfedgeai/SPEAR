//! KV-backed MCP registry repository / 基于 KV 的 MCP registry 仓储实现

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

use crate::proto::sms::{McpBudgets, McpHttpConfig, McpServerRecord, McpStdioConfig};
use crate::sms::services::error::SmsError;
use crate::storage::kv::{serialization, KvStore};

/// Key namespace helpers for MCP registry persistence / MCP registry 持久化键空间辅助
mod keys {
    /// Primary record prefix for MCP servers / MCP server 主记录前缀
    pub const MCP_SERVER_PREFIX: &str = "mcp:server:";

    /// Build one MCP server primary key / 构建单个 MCP server 主键
    pub fn mcp_server(server_id: &str) -> String {
        format!("{MCP_SERVER_PREFIX}{server_id}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMcpStdioConfig {
    command: String,
    args: Vec<String>,
    env: HashMap<String, String>,
    cwd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMcpHttpConfig {
    url: String,
    headers: HashMap<String, String>,
    auth_ref: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMcpBudgets {
    tool_timeout_ms: u64,
    max_concurrency: u64,
    max_tool_output_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredMcpServerRecord {
    server_id: String,
    display_name: String,
    transport: i32,
    stdio: Option<StoredMcpStdioConfig>,
    http: Option<StoredMcpHttpConfig>,
    budgets: Option<StoredMcpBudgets>,
    updated_at_ms: u64,
}

impl From<McpStdioConfig> for StoredMcpStdioConfig {
    fn from(value: McpStdioConfig) -> Self {
        Self {
            command: value.command,
            args: value.args,
            env: value.env,
            cwd: value.cwd,
        }
    }
}

impl From<StoredMcpStdioConfig> for McpStdioConfig {
    fn from(value: StoredMcpStdioConfig) -> Self {
        Self {
            command: value.command,
            args: value.args,
            env: value.env,
            cwd: value.cwd,
        }
    }
}

impl From<McpHttpConfig> for StoredMcpHttpConfig {
    fn from(value: McpHttpConfig) -> Self {
        Self {
            url: value.url,
            headers: value.headers,
            auth_ref: value.auth_ref,
        }
    }
}

impl From<StoredMcpHttpConfig> for McpHttpConfig {
    fn from(value: StoredMcpHttpConfig) -> Self {
        Self {
            url: value.url,
            headers: value.headers,
            auth_ref: value.auth_ref,
        }
    }
}

impl From<McpBudgets> for StoredMcpBudgets {
    fn from(value: McpBudgets) -> Self {
        Self {
            tool_timeout_ms: value.tool_timeout_ms,
            max_concurrency: value.max_concurrency,
            max_tool_output_bytes: value.max_tool_output_bytes,
        }
    }
}

impl From<StoredMcpBudgets> for McpBudgets {
    fn from(value: StoredMcpBudgets) -> Self {
        Self {
            tool_timeout_ms: value.tool_timeout_ms,
            max_concurrency: value.max_concurrency,
            max_tool_output_bytes: value.max_tool_output_bytes,
        }
    }
}

impl From<McpServerRecord> for StoredMcpServerRecord {
    fn from(value: McpServerRecord) -> Self {
        Self {
            server_id: value.server_id,
            display_name: value.display_name,
            transport: value.transport,
            stdio: value.stdio.map(Into::into),
            http: value.http.map(Into::into),
            budgets: value.budgets.map(Into::into),
            updated_at_ms: value.updated_at_ms,
        }
    }
}

impl From<StoredMcpServerRecord> for McpServerRecord {
    fn from(value: StoredMcpServerRecord) -> Self {
        Self {
            server_id: value.server_id,
            display_name: value.display_name,
            transport: value.transport,
            stdio: value.stdio.map(Into::into),
            http: value.http.map(Into::into),
            budgets: value.budgets.map(Into::into),
            updated_at_ms: value.updated_at_ms,
        }
    }
}

/// KV-backed repository for MCP server records / MCP server 记录的 KV 仓储实现
#[derive(Debug, Clone)]
pub struct KvMcpRegistryRepository {
    kv: Arc<dyn KvStore>,
}

impl KvMcpRegistryRepository {
    /// Create a repository from a KV store / 基于 KV 存储创建仓储
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self { kv }
    }

    /// Persist one MCP server record / 持久化一条 MCP server 记录
    pub async fn upsert_server(
        &self,
        record: McpServerRecord,
    ) -> Result<McpServerRecord, SmsError> {
        let stored = StoredMcpServerRecord::from(record.clone());
        let bytes = serialization::serialize(&stored)?;
        self.kv
            .put(&keys::mcp_server(&record.server_id), &bytes)
            .await?;
        Ok(record)
    }

    /// Delete one MCP server record / 删除一条 MCP server 记录
    pub async fn delete_server(&self, server_id: &str) -> Result<bool, SmsError> {
        self.kv
            .delete(&keys::mcp_server(server_id))
            .await
            .map_err(SmsError::from)
    }

    /// List all persisted MCP servers / 列出所有已持久化的 MCP server
    pub async fn list_servers(&self) -> Result<Vec<McpServerRecord>, SmsError> {
        let pairs = self.kv.scan_prefix(keys::MCP_SERVER_PREFIX).await?;
        let mut records: Vec<McpServerRecord> = Vec::with_capacity(pairs.len());
        for pair in pairs {
            let stored: StoredMcpServerRecord = serialization::deserialize(&pair.value)?;
            records.push(stored.into());
        }
        records.sort_by(|a, b| a.server_id.cmp(&b.server_id));
        Ok(records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{McpBudgets, McpTransport};
    use crate::storage::MemoryKvStore;

    fn test_record(server_id: &str) -> McpServerRecord {
        McpServerRecord {
            server_id: server_id.to_string(),
            display_name: "Test".to_string(),
            transport: McpTransport::StreamableHttp as i32,
            stdio: None,
            http: Some(McpHttpConfig {
                url: "https://example.invalid/mcp".to_string(),
                headers: HashMap::from([("x-test".to_string(), "1".to_string())]),
                auth_ref: "cred".to_string(),
            }),
            budgets: Some(McpBudgets {
                tool_timeout_ms: 30_000,
                max_concurrency: 8,
                max_tool_output_bytes: 65_536,
            }),
            updated_at_ms: 123,
        }
    }

    #[tokio::test]
    async fn test_kv_mcp_registry_repository_round_trips_records() {
        let repo = KvMcpRegistryRepository::new(Arc::new(MemoryKvStore::new()));
        let record = test_record("edgedebugger");

        repo.upsert_server(record.clone()).await.unwrap();

        let stored = repo.list_servers().await.unwrap();
        assert_eq!(stored, vec![record]);
    }

    #[tokio::test]
    async fn test_kv_mcp_registry_repository_deletes_records() {
        let repo = KvMcpRegistryRepository::new(Arc::new(MemoryKvStore::new()));
        repo.upsert_server(test_record("edgedebugger"))
            .await
            .unwrap();

        assert!(repo.delete_server("edgedebugger").await.unwrap());
        assert!(repo.list_servers().await.unwrap().is_empty());
    }
}
