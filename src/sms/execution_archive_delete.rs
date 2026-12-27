use crate::proto::sms::Execution;
use crate::sms::blob_store::SharedBlobStore;
use crate::sms::execution_artifacts::{
    delete_execution_artifacts, DeleteExecutionArtifactsResult, ExecutionArtifactError,
    ExecutionArtifactIndex,
};
use crate::sms::execution_logs::delete_execution_logs;
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::services::error::SmsError;

/// Result summary for deleting one archived execution.
/// 删除单条归档 execution 后返回的结果摘要。
#[derive(Debug, Clone, PartialEq)]
pub struct DeleteExecutionArchiveResult {
    /// Deleted execution record when it previously existed.
    /// 如果之前存在，则返回被删除的 execution 记录。
    pub deleted_execution: Option<Execution>,
    /// Aggregate artifact deletion result.
    /// artifact 删除的聚合结果。
    pub deleted_artifacts: DeleteExecutionArtifactsResult,
    /// Whether the persisted logs directory existed and was removed.
    /// 持久化日志目录是否存在且已删除。
    pub deleted_logs: bool,
}

/// Errors surfaced by execution archive deletion.
/// execution archive 删除过程可能返回的错误。
#[derive(Debug, thiserror::Error)]
pub enum DeleteExecutionArchiveError {
    /// Missing or invalid input.
    /// 缺失或非法输入。
    #[error("invalid execution_id")]
    InvalidExecutionId,

    /// Archive cleanup only supports terminal executions.
    /// 归档清理仅支持终态 execution。
    #[error("execution must be terminal before archive deletion")]
    ExecutionNotTerminal,

    /// Execution index backend returned an error.
    /// execution 索引后端返回错误。
    #[error("execution index error: {0}")]
    Index(#[from] SmsError),

    /// Artifact metadata/blob cleanup returned an error.
    /// artifact 元数据或 blob 清理返回错误。
    #[error("execution artifact error: {0}")]
    Artifact(#[from] ExecutionArtifactError),

    /// Log storage cleanup returned an error.
    /// 日志存储清理返回错误。
    #[error("execution log cleanup error: {0}")]
    LogIo(String),
}

/// Delete one archived execution together with logs, artifacts, and indexes.
/// 删除单条归档 execution 及其日志、artifact 和索引。
pub async fn delete_execution_archive(
    execution_index: &InstanceExecutionIndex,
    execution_artifact_index: &ExecutionArtifactIndex,
    blob_store: &SharedBlobStore,
    execution_id: &str,
) -> Result<DeleteExecutionArchiveResult, DeleteExecutionArchiveError> {
    let execution_id = execution_id.trim();
    if execution_id.is_empty() {
        return Err(DeleteExecutionArchiveError::InvalidExecutionId);
    }
    let Some(existing) = execution_index.get_execution(execution_id).await? else {
        return Ok(DeleteExecutionArchiveResult {
            deleted_execution: None,
            deleted_artifacts: DeleteExecutionArtifactsResult {
                deleted_metadata_rows: 0,
                deleted_blobs: 0,
            },
            deleted_logs: false,
        });
    };
    if !crate::sms::is_execution_terminal(existing.status) {
        return Err(DeleteExecutionArchiveError::ExecutionNotTerminal);
    }
    let deleted_artifacts =
        delete_execution_artifacts(execution_artifact_index, blob_store.as_ref(), execution_id)
            .await?;
    let deleted_logs = delete_execution_logs(execution_id)
        .await
        .map_err(|error| DeleteExecutionArchiveError::LogIo(error.to_string()))?;
    let deleted_execution = execution_index
        .delete_execution_record(execution_id)
        .await?;
    Ok(DeleteExecutionArchiveResult {
        deleted_execution,
        deleted_artifacts,
        deleted_logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{ExecutionStatus, LogRef};
    use crate::sms::blob_store::{local_fs_blob_store, BlobStoreError};
    use crate::storage::kv::{create_kv_store_from_config, KvStoreConfig};
    use std::collections::HashMap;
    use std::sync::Arc;
    use tempfile::tempdir;

    fn test_execution(execution_id: &str, status: i32) -> Execution {
        Execution {
            execution_id: execution_id.to_string(),
            invocation_id: "inv-1".to_string(),
            task_id: "task-1".to_string(),
            function_name: "main".to_string(),
            node_uuid: "node-1".to_string(),
            instance_id: "instance-1".to_string(),
            status,
            started_at_ms: 100,
            completed_at_ms: if crate::sms::is_execution_terminal(status) {
                200
            } else {
                0
            },
            log_ref: Some(LogRef {
                backend: "sms".to_string(),
                uri_prefix: format!("smslog://executions/{execution_id}/"),
                content_type: "text/plain".to_string(),
                compression: String::new(),
            }),
            metadata: HashMap::new(),
            updated_at_ms: 200,
        }
    }

    async fn test_execution_index() -> InstanceExecutionIndex {
        let kv = create_kv_store_from_config(&KvStoreConfig::memory())
            .await
            .expect("memory kv");
        InstanceExecutionIndex::new(Arc::from(kv), 100, 100)
    }

    async fn test_artifact_index() -> ExecutionArtifactIndex {
        let kv = create_kv_store_from_config(&KvStoreConfig::memory())
            .await
            .expect("memory kv");
        ExecutionArtifactIndex::new(Arc::from(kv))
    }

    #[tokio::test]
    async fn delete_execution_archive_rejects_non_terminal_execution() {
        let execution_index = test_execution_index().await;
        let artifact_index = test_artifact_index().await;
        let blob_root = tempdir().expect("tempdir");
        let blob_store = local_fs_blob_store(
            blob_root.path().display().to_string(),
            std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
            )),
        )
        .await
        .expect("initialize test Objects store");
        execution_index
            .upsert_execution_record(test_execution(
                "exec-running",
                ExecutionStatus::Running as i32,
            ))
            .await
            .expect("store execution");

        let error = delete_execution_archive(
            &execution_index,
            &artifact_index,
            &blob_store,
            "exec-running",
        )
        .await
        .expect_err("running execution should be rejected");
        assert!(matches!(
            error,
            DeleteExecutionArchiveError::ExecutionNotTerminal
        ));
    }

    #[tokio::test]
    async fn delete_execution_archive_removes_execution_record_and_artifacts() {
        let execution_index = test_execution_index().await;
        let artifact_index = test_artifact_index().await;
        let blob_root = tempdir().expect("tempdir");
        let blob_store = local_fs_blob_store(
            blob_root.path().display().to_string(),
            std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
            )),
        )
        .await
        .expect("initialize test Objects store");
        execution_index
            .upsert_execution_record(test_execution(
                "exec-delete",
                ExecutionStatus::Completed as i32,
            ))
            .await
            .expect("store execution");
        let stored = crate::sms::execution_artifacts::put_execution_artifact(
            &artifact_index,
            blob_store.as_ref(),
            crate::sms::execution_artifacts::PutExecutionArtifactInput {
                execution_id: "exec-delete".to_string(),
                path: "backend_calls/capture-1/semantic.json".to_string(),
                content_type: Some("application/json".to_string()),
                content_encoding: None,
                metadata: HashMap::new(),
                body: br#"{"ok":true}"#.to_vec(),
            },
        )
        .await
        .expect("store artifact");

        let result = delete_execution_archive(
            &execution_index,
            &artifact_index,
            &blob_store,
            "exec-delete",
        )
        .await
        .expect("delete archive");
        assert_eq!(
            result
                .deleted_execution
                .as_ref()
                .map(|execution| execution.execution_id.as_str()),
            Some("exec-delete")
        );
        assert_eq!(result.deleted_artifacts.deleted_metadata_rows, 1);
        assert_eq!(result.deleted_artifacts.deleted_blobs, 1);
        assert!(!result.deleted_logs);
        assert!(execution_index
            .get_execution("exec-delete")
            .await
            .expect("load execution")
            .is_none());
        assert!(artifact_index
            .get("exec-delete", "backend_calls/capture-1/semantic.json")
            .await
            .expect("load artifact")
            .is_none());
        assert!(matches!(
            blob_store.get_blob(&stored.blob_key).await,
            Err(BlobStoreError::NotFound)
        ));
    }
}
