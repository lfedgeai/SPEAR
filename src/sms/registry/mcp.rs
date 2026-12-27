use std::time::{SystemTime, UNIX_EPOCH};

use crate::sms::services::error::SmsError;
use tonic::Status;

use crate::proto::sms::{McpRegistryEvent, McpServerRecord, McpTransport};
use crate::sms::registry::state::McpRegistryState;

/// Validate and normalize one MCP registry record before persistence.
/// 在持久化前校验并规范化一条 MCP registry 记录。
fn normalize_mcp_record(mut record: McpServerRecord) -> Result<(String, McpServerRecord), Status> {
    // Builtin ids cannot be shadowed by external transports.
    // 外部传输不得覆盖内建 ID。
    if crate::mcp_catalog::is_builtin(record.server_id.trim()) {
        return Err(Status::invalid_argument("builtin MCP server is read-only"));
    }
    if record.server_id.is_empty() {
        return Err(Status::invalid_argument("server_id is required"));
    }
    let server_id = record.server_id.clone();

    match record.transport {
        x if x == McpTransport::Stdio as i32 => {
            let stdio = record
                .stdio
                .as_ref()
                .ok_or_else(|| Status::invalid_argument("stdio config is required"))?;
            if stdio.command.is_empty() {
                return Err(Status::invalid_argument("stdio.command is required"));
            }
        }
        x if x == McpTransport::StreamableHttp as i32 => {
            let http = record
                .http
                .as_ref()
                .ok_or_else(|| Status::invalid_argument("http config is required"))?;
            if http.url.is_empty() {
                return Err(Status::invalid_argument("http.url is required"));
            }
        }
        _ => {
            return Err(Status::invalid_argument("invalid transport"));
        }
    }

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    record.updated_at_ms = now_ms;
    Ok((server_id, record))
}

/// Persist one MCP record and emit the matching registry event.
/// 持久化一条 MCP 记录并发送对应 registry 事件。
pub async fn upsert_mcp_record(
    state: &McpRegistryState,
    record: McpServerRecord,
) -> Result<u64, Status> {
    let (server_id, record) = normalize_mcp_record(record)?;

    if let Some(repository) = state.repository.as_ref() {
        repository
            .upsert_server(record.clone())
            .await
            .map_err(|e| Status::internal(e.to_string()))?;
    }

    {
        let mut records = state.records.write().await;
        records.insert(server_id.clone(), record);
    }

    let revision = state.bump_revision();
    state
        .push_event(McpRegistryEvent {
            revision,
            upserts: vec![server_id],
            deletes: vec![],
        })
        .await;

    Ok(revision)
}

/// Remove one MCP record and emit the corresponding delete event.
/// 删除一条 MCP 记录并发送对应删除事件。
pub async fn delete_mcp_record(state: &McpRegistryState, server_id: String) -> Result<u64, Status> {
    if crate::mcp_catalog::is_builtin(server_id.trim()) {
        return Err(Status::invalid_argument("builtin MCP server is read-only"));
    }
    if server_id.is_empty() {
        return Err(Status::invalid_argument("server_id is required"));
    }

    if let Some(repository) = state.repository.as_ref() {
        let deleted = repository
            .delete_server(&server_id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;
        if !deleted {
            return Err(Status::not_found("server not found"));
        }
    }

    let existed = {
        let mut records = state.records.write().await;
        records.remove(&server_id).is_some()
    };
    if !existed {
        return Err(Status::not_found("server not found"));
    }

    let revision = state.bump_revision();
    state
        .push_event(McpRegistryEvent {
            revision,
            upserts: vec![],
            deletes: vec![server_id],
        })
        .await;
    Ok(revision)
}

/// Snapshot current MCP registry records with the current revision.
/// 获取当前 MCP registry 记录快照及其 revision。
pub async fn list_mcp_records(state: &McpRegistryState) -> (u64, Vec<McpServerRecord>) {
    let revision = state.current_revision();
    let records = state.records.read().await;
    let servers = records.values().cloned().collect::<Vec<_>>();
    (revision, servers)
}

/// Restore persisted MCP records into the in-memory registry without emitting synthetic watch
/// events. Startup hydration should rebuild the current snapshot first, then let later mutations
/// produce real watch revisions.
/// 将已持久化的 MCP 记录恢复到内存 registry 中，并避免产生伪造的 watch 事件。启动恢复应先重建
/// 当前快照，后续真实变更再继续产生正常的 watch revision。
pub async fn restore_persisted_mcp_records(state: &McpRegistryState) -> Result<usize, SmsError> {
    let Some(repository) = state.repository.as_ref() else {
        return Ok(0);
    };

    let records = repository.list_servers().await?;
    let count = records.len();
    state.replace_records(records).await;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::McpHttpConfig;
    use crate::sms::registry::repository_kv::KvMcpRegistryRepository;
    use crate::storage::MemoryKvStore;
    use std::collections::HashMap;
    use std::sync::Arc;

    fn test_record(server_id: &str) -> McpServerRecord {
        McpServerRecord {
            server_id: server_id.to_string(),
            display_name: "Test".to_string(),
            transport: McpTransport::StreamableHttp as i32,
            stdio: None,
            http: Some(McpHttpConfig {
                url: "https://example.invalid/mcp".to_string(),
                headers: HashMap::new(),
                auth_ref: String::new(),
            }),
            budgets: None,
            updated_at_ms: 0,
        }
    }

    #[tokio::test]
    async fn test_upsert_mcp_record_persists_to_repository() {
        let repository = Arc::new(KvMcpRegistryRepository::new(Arc::new(MemoryKvStore::new())));
        let state = McpRegistryState::new(Some(repository.clone()), 16, 16);

        upsert_mcp_record(&state, test_record("edgedebugger"))
            .await
            .unwrap();

        let stored = repository.list_servers().await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].server_id, "edgedebugger");
        assert!(stored[0].updated_at_ms > 0);
    }

    #[tokio::test]
    async fn test_restore_persisted_mcp_records_rehydrates_registry_snapshot() {
        let repository = Arc::new(KvMcpRegistryRepository::new(Arc::new(MemoryKvStore::new())));
        repository
            .upsert_server(McpServerRecord {
                updated_at_ms: 42,
                ..test_record("edgedebugger")
            })
            .await
            .unwrap();
        let state = McpRegistryState::new(Some(repository), 16, 16);

        let restored = restore_persisted_mcp_records(&state).await.unwrap();
        let (_, records) = list_mcp_records(&state).await;

        assert_eq!(restored, 1);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].server_id, "edgedebugger");
        assert_eq!(records[0].updated_at_ms, 42);
        assert_eq!(state.current_revision(), 0);
    }
}
