use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::sms::blob_store::{
    BlobClassification, BlobContent, BlobKind, BlobSource, BlobStore, BlobStoreError,
    PutBlobRequest, SharedBlobStore,
};
use crate::storage::kv::KvError;
use crate::storage::kv::KvStore;

const EXECUTION_ARTIFACT_KEY_PREFIX: &str = "execution_artifacts/";

/// Artifact metadata persisted for one execution-scoped archive entry.
/// 为单个 execution 作用域 archive 条目持久化的产物元数据。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredExecutionArtifact {
    /// Owning execution id. / 所属 execution id。
    pub execution_id: String,
    /// Relative artifact path inside the execution archive. / execution archive 内的相对产物路径。
    pub path: String,
    /// Underlying blob key used by the blob store. / blob store 使用的底层 blob key。
    pub blob_key: String,
    /// MIME type if known. / 如果已知则记录 MIME 类型。
    pub content_type: Option<String>,
    /// Optional content encoding such as gzip. / 可选内容编码，例如 gzip。
    pub content_encoding: Option<String>,
    /// Artifact payload size in bytes. / 产物字节大小。
    pub size_bytes: u64,
    /// Artifact creation timestamp in milliseconds. / 产物创建时间戳（毫秒）。
    pub created_at_ms: u64,
    /// Free-form metadata attached by the producer. / 由生产端附带的自由元数据。
    pub metadata: HashMap<String, String>,
}

/// Artifact payload returned by download APIs.
/// 下载接口返回的产物载荷。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedExecutionArtifact {
    /// Persisted artifact metadata. / 已持久化的产物元数据。
    pub artifact: StoredExecutionArtifact,
    /// Raw artifact body. / 原始产物内容。
    pub body: Vec<u8>,
}

/// One paginated artifact list page.
/// 一页分页 artifact 列表结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionArtifactListPage {
    /// Page items ordered by path. / 按路径排序的当前页项目。
    pub artifacts: Vec<StoredExecutionArtifact>,
    /// Next page token encoded as a numeric offset. / 以数值 offset 编码的下一页 token。
    pub next_page_token: String,
}

/// Aggregate deletion result for one execution's artifact archive.
/// 单个 execution artifact archive 的聚合删除结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteExecutionArtifactsResult {
    /// Number of metadata rows removed from the KV index.
    /// 从 KV 索引中删除的元数据行数量。
    pub deleted_metadata_rows: usize,
    /// Number of blob bodies removed from the blob store.
    /// 从 blob store 中删除的正文数量。
    pub deleted_blobs: usize,
}

/// One artifact row grouped under an execution capture.
/// 挂在某个 execution capture 下面的一条 artifact 记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExecutionCaptureArtifact {
    /// Layer name such as semantic/transport/request/response/error.
    /// layer 名称，例如 semantic/transport/request/response/error。
    pub layer: String,
    /// Relative archive path for this artifact.
    /// 该 artifact 在 archive 中的相对路径。
    pub path: String,
    /// Basename extracted from the artifact path.
    /// 从 artifact 路径提取出的文件名。
    pub file_name: String,
    /// MIME type if known.
    /// 如果已知则记录 MIME 类型。
    pub content_type: Option<String>,
    /// Optional content encoding.
    /// 可选内容编码。
    pub content_encoding: Option<String>,
    /// Size in bytes.
    /// 字节大小。
    pub size_bytes: u64,
    /// Creation timestamp in milliseconds.
    /// 创建时间戳（毫秒）。
    pub created_at_ms: u64,
    /// Producer metadata.
    /// 生产端元数据。
    pub metadata: HashMap<String, String>,
}

/// One grouped capture derived from execution artifacts.
/// 从 execution artifacts 派生出来的一次 capture 记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExecutionCapture {
    /// Owning execution id.
    /// 所属 execution id。
    pub execution_id: String,
    /// Monotonic capture index within the execution.
    /// execution 内部单调递增的 capture 序号。
    pub capture_index: u64,
    /// Capture timestamp in milliseconds.
    /// capture 时间戳（毫秒）。
    pub captured_at_ms: u64,
    /// Capture-level metadata excluding the per-artifact layer key.
    /// capture 级别元数据，不包含每个 artifact 自己的 layer 键。
    pub metadata: HashMap<String, String>,
    /// Artifacts attached to this capture.
    /// 挂在这次 capture 下面的 artifacts。
    pub artifacts: Vec<ExecutionCaptureArtifact>,
}

/// Read model returned to the admin/API layer for one execution.
/// 返回给管理端/API 的单个 execution capture 读模型。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExecutionCaptureManifest {
    /// Owning execution id.
    /// 所属 execution id。
    pub execution_id: String,
    /// Next capture index that would be allocated.
    /// 下一个将被分配的 capture 序号。
    pub next_capture_index: u64,
    /// All grouped captures ordered by capture index.
    /// 按 capture 序号排序后的全部 capture。
    pub captures: Vec<ExecutionCapture>,
}

/// Sanitized artifact write request accepted by the storage layer.
/// 存储层接受的规范化 artifact 写入请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PutExecutionArtifactInput {
    /// Owning execution id. / 所属 execution id。
    pub execution_id: String,
    /// Relative artifact path. / 相对 artifact 路径。
    pub path: String,
    /// MIME type if known. / 如果已知则记录 MIME 类型。
    pub content_type: Option<String>,
    /// Optional content encoding. / 可选内容编码。
    pub content_encoding: Option<String>,
    /// Producer metadata. / 生产端元数据。
    pub metadata: HashMap<String, String>,
    /// Artifact bytes. / 产物字节内容。
    pub body: Vec<u8>,
}

/// Execution artifact metadata index backed by KV storage.
/// 基于 KV 存储的 execution artifact 元数据索引。
#[derive(Debug)]
pub struct ExecutionArtifactIndex {
    kv: Arc<dyn KvStore>,
}

/// Artifact storage errors shared by gRPC and HTTP entrypoints.
/// gRPC 与 HTTP 入口共享的 artifact 存储错误。
#[derive(Debug, thiserror::Error)]
pub enum ExecutionArtifactError {
    /// Invalid execution id. / 非法 execution id。
    #[error("invalid execution_id")]
    InvalidExecutionId,

    /// Invalid artifact path. / 非法 artifact 路径。
    #[error("invalid artifact path")]
    InvalidPath,

    /// Invalid page token. / 非法分页 token。
    #[error("invalid page token")]
    InvalidPageToken,

    /// Metadata entry exists but is corrupted. / 元数据存在但内容损坏。
    #[error("corrupted artifact metadata")]
    CorruptedMetadata,

    /// Metadata backend returned an internal error. / 元数据后端返回内部错误。
    #[error("artifact metadata backend error: {0}")]
    Metadata(#[from] KvError),

    /// Blob backend returned an internal error. / blob 后端返回内部错误。
    #[error("artifact blob backend error: {0}")]
    Blob(#[from] BlobStoreError),

    /// Serialization failed while persisting metadata. / 持久化元数据时序列化失败。
    #[error("artifact serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

impl ExecutionArtifactIndex {
    /// Create a metadata index on top of one KV store.
    /// 基于一个 KV store 创建元数据索引。
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self { kv }
    }

    async fn put(&self, artifact: &StoredExecutionArtifact) -> Result<(), ExecutionArtifactError> {
        let key = artifact_metadata_key(&artifact.execution_id, &artifact.path)?;
        let value = serde_json::to_vec(artifact)?;
        self.kv.put(&key, &value).await?;
        Ok(())
    }

    /// Read one artifact metadata row by execution id and path.
    /// 根据 execution id 与 path 读取单条 artifact 元数据。
    pub async fn get(
        &self,
        execution_id: &str,
        path: &str,
    ) -> Result<Option<StoredExecutionArtifact>, ExecutionArtifactError> {
        let key = artifact_metadata_key(execution_id, path)?;
        let Some(value) = self.kv.get(&key).await? else {
            return Ok(None);
        };
        let artifact = serde_json::from_slice(&value)
            .map_err(|_| ExecutionArtifactError::CorruptedMetadata)?;
        Ok(Some(artifact))
    }

    /// List artifact metadata rows for one execution with an optional path prefix.
    /// 列出单个 execution 下的 artifact 元数据，并可选按路径前缀过滤。
    pub async fn list(
        &self,
        execution_id: &str,
        prefix: Option<&str>,
        limit: usize,
        page_token: Option<&str>,
    ) -> Result<ExecutionArtifactListPage, ExecutionArtifactError> {
        let execution_id = sanitize_execution_id(execution_id)?;
        let prefix = prefix
            .map(sanitize_artifact_prefix)
            .transpose()?
            .unwrap_or_default();
        let execution_prefix_key = execution_prefix(execution_id);
        let prefix_key = if prefix.is_empty() {
            execution_prefix_key.clone()
        } else {
            format!("{}{prefix}", execution_prefix_key)
        };
        let mut rows = self.kv.scan_prefix(&prefix_key).await?;
        rows.sort_by(|a, b| a.key.cmp(&b.key));
        let mut artifacts = Vec::with_capacity(rows.len());
        for row in rows {
            let artifact = serde_json::from_slice::<StoredExecutionArtifact>(&row.value)
                .map_err(|_| ExecutionArtifactError::CorruptedMetadata)?;
            artifacts.push(artifact);
        }
        let offset = parse_page_token(page_token)?;
        let limit = limit.max(1).min(1000);
        let page = artifacts
            .into_iter()
            .skip(offset)
            .take(limit)
            .collect::<Vec<_>>();
        let next_page_token = if page.len() == limit {
            (offset + page.len()).to_string()
        } else {
            String::new()
        };
        Ok(ExecutionArtifactListPage {
            artifacts: page,
            next_page_token,
        })
    }
}

/// Put one execution artifact into blob storage and persist its metadata index row.
/// 将一个 execution artifact 写入 blob 存储并持久化对应元数据索引。
pub async fn put_execution_artifact(
    index: &ExecutionArtifactIndex,
    blob_store: &dyn BlobStore,
    input: PutExecutionArtifactInput,
) -> Result<StoredExecutionArtifact, ExecutionArtifactError> {
    let execution_id = sanitize_execution_id(&input.execution_id)?.to_string();
    let path = sanitize_artifact_path(&input.path)?;
    let previous = index.get(&execution_id, &path).await?;
    let stored_blob = blob_store
        .put_blob(PutBlobRequest {
            name: Some(last_path_segment(&path).to_string()),
            content_type: input.content_type.clone(),
            bytes: input.body,
            classification: BlobClassification {
                source: BlobSource::ExecutionArtifact,
                kind: BlobKind::CaptureArtifact,
                task_executable_types: Vec::new(),
            },
        })
        .await?;
    let artifact = StoredExecutionArtifact {
        execution_id: execution_id.clone(),
        path: path.clone(),
        blob_key: stored_blob.key.clone(),
        content_type: normalize_optional_string(input.content_type),
        content_encoding: normalize_optional_string(input.content_encoding),
        size_bytes: stored_blob.size,
        created_at_ms: stored_blob.created_at.unwrap_or_else(now_ms),
        metadata: input.metadata,
    };
    index.put(&artifact).await?;
    if let Some(previous) = previous {
        if previous.blob_key != artifact.blob_key {
            let _ = blob_store.delete_blob(&previous.blob_key).await;
        }
    }
    Ok(artifact)
}

/// Download one execution artifact by first resolving metadata and then fetching blob content.
/// 先解析元数据，再下载 blob 内容，以获取一个 execution artifact。
pub async fn download_execution_artifact(
    index: &ExecutionArtifactIndex,
    blob_store: &dyn BlobStore,
    execution_id: &str,
    path: &str,
) -> Result<Option<DownloadedExecutionArtifact>, ExecutionArtifactError> {
    let Some(artifact) = index.get(execution_id, path).await? else {
        return Ok(None);
    };
    let BlobContent { bytes, .. } = blob_store.get_blob(&artifact.blob_key).await?;
    Ok(Some(DownloadedExecutionArtifact {
        artifact,
        body: bytes,
    }))
}

/// Convenience helper for callers that own an `Arc<dyn BlobStore>`.
/// 提供给持有 `Arc<dyn BlobStore>` 的调用方使用的便捷封装。
pub async fn download_execution_artifact_from_shared_store(
    index: &ExecutionArtifactIndex,
    blob_store: &SharedBlobStore,
    execution_id: &str,
    path: &str,
) -> Result<Option<DownloadedExecutionArtifact>, ExecutionArtifactError> {
    download_execution_artifact(index, blob_store.as_ref(), execution_id, path).await
}

/// Delete all artifact metadata rows and blob bodies for one execution.
/// 删除某个 execution 下的全部 artifact 元数据行和 blob 正文。
pub async fn delete_execution_artifacts(
    index: &ExecutionArtifactIndex,
    blob_store: &dyn BlobStore,
    execution_id: &str,
) -> Result<DeleteExecutionArtifactsResult, ExecutionArtifactError> {
    let execution_id = sanitize_execution_id(execution_id)?.to_string();
    let mut deleted_metadata_rows = 0usize;
    let mut deleted_blobs = 0usize;
    let rows = index
        .kv
        .scan_prefix(&execution_prefix(&execution_id))
        .await?;
    for row in rows {
        let artifact = serde_json::from_slice::<StoredExecutionArtifact>(&row.value)
            .map_err(|_| ExecutionArtifactError::CorruptedMetadata)?;
        match blob_store.delete_blob(&artifact.blob_key).await {
            Ok(()) => {
                deleted_blobs += 1;
            }
            Err(BlobStoreError::NotFound) => {}
            Err(error) => return Err(ExecutionArtifactError::Blob(error)),
        }
        index.kv.delete(&row.key).await?;
        deleted_metadata_rows += 1;
    }
    Ok(DeleteExecutionArtifactsResult {
        deleted_metadata_rows,
        deleted_blobs,
    })
}

/// Build one authoritative capture manifest directly from persisted artifact metadata rows.
/// 直接根据已持久化的 artifact 元数据行构建一份权威 capture manifest。
pub async fn list_execution_capture_manifest(
    index: &ExecutionArtifactIndex,
    execution_id: &str,
) -> Result<ExecutionCaptureManifest, ExecutionArtifactError> {
    let execution_id = sanitize_execution_id(execution_id)?.to_string();
    let prefix_key = format!("{}backend_calls/capture-", execution_prefix(&execution_id));
    let mut rows = index.kv.scan_prefix(&prefix_key).await?;
    rows.sort_by(|left, right| left.key.cmp(&right.key));
    let mut artifacts = Vec::with_capacity(rows.len());
    for row in rows {
        let artifact = serde_json::from_slice::<StoredExecutionArtifact>(&row.value)
            .map_err(|_| ExecutionArtifactError::CorruptedMetadata)?;
        artifacts.push(artifact);
    }
    Ok(build_execution_capture_manifest(&execution_id, artifacts))
}

/// Build a grouped capture manifest from already loaded artifacts.
/// 根据已经加载好的 artifacts 构建分组后的 capture manifest。
pub fn build_execution_capture_manifest(
    execution_id: &str,
    artifacts: Vec<StoredExecutionArtifact>,
) -> ExecutionCaptureManifest {
    let mut grouped = std::collections::BTreeMap::<u64, ExecutionCapture>::new();
    for artifact in artifacts {
        let Some((capture_index, path_after_capture)) = parse_capture_path(&artifact.path) else {
            continue;
        };
        let entry = grouped
            .entry(capture_index)
            .or_insert_with(|| ExecutionCapture {
                execution_id: execution_id.to_string(),
                capture_index,
                captured_at_ms: artifact
                    .metadata
                    .get("captured_at_ms")
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(artifact.created_at_ms),
                metadata: capture_metadata_from_artifact(&artifact),
                artifacts: Vec::new(),
            });
        let artifact_captured_at_ms = artifact
            .metadata
            .get("captured_at_ms")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(artifact.created_at_ms);
        if entry.captured_at_ms == 0 || artifact_captured_at_ms < entry.captured_at_ms {
            entry.captured_at_ms = artifact_captured_at_ms;
        }
        if entry.metadata.is_empty() {
            entry.metadata = capture_metadata_from_artifact(&artifact);
        }
        let capture_artifact = ExecutionCaptureArtifact {
            layer: artifact_layer(&artifact, path_after_capture),
            file_name: last_path_segment(&artifact.path).to_string(),
            path: artifact.path.clone(),
            content_type: artifact.content_type.clone(),
            content_encoding: artifact.content_encoding.clone(),
            size_bytes: artifact.size_bytes,
            created_at_ms: artifact.created_at_ms,
            metadata: artifact.metadata.clone(),
        };
        if let Some(existing) = entry
            .artifacts
            .iter_mut()
            .find(|existing| existing.path == capture_artifact.path)
        {
            *existing = capture_artifact;
        } else {
            entry.artifacts.push(capture_artifact);
        }
        entry.artifacts.sort_by(|left, right| {
            capture_layer_sort_key(&left.layer)
                .cmp(&capture_layer_sort_key(&right.layer))
                .then_with(|| left.path.cmp(&right.path))
        });
    }
    let next_capture_index = grouped
        .keys()
        .next_back()
        .map(|value| value.saturating_add(1))
        .unwrap_or(1);
    let manifest = ExecutionCaptureManifest {
        execution_id: execution_id.to_string(),
        next_capture_index,
        captures: grouped.into_values().collect(),
    };
    manifest
}

fn execution_prefix(execution_id: &str) -> String {
    format!("{}{}/", EXECUTION_ARTIFACT_KEY_PREFIX, execution_id)
}

fn parse_capture_path(path: &str) -> Option<(u64, &str)> {
    let path = path.trim_matches('/');
    let suffix = path.strip_prefix("backend_calls/capture-")?;
    let (capture_index, remainder) = suffix.split_once('/')?;
    let capture_index = capture_index.parse::<u64>().ok()?;
    Some((capture_index, remainder))
}

fn capture_metadata_from_artifact(artifact: &StoredExecutionArtifact) -> HashMap<String, String> {
    artifact
        .metadata
        .iter()
        .filter_map(|(key, value)| {
            if key == "layer" {
                None
            } else {
                Some((key.clone(), value.clone()))
            }
        })
        .collect()
}

fn artifact_layer(artifact: &StoredExecutionArtifact, path_after_capture: &str) -> String {
    artifact
        .metadata
        .get("layer")
        .cloned()
        .or_else(|| {
            let file_name = last_path_segment(path_after_capture);
            file_name.split('.').next().map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| "artifact".to_string())
}

fn capture_layer_sort_key(layer: &str) -> (u8, &str) {
    let rank = match layer {
        "semantic" => 0,
        "transport" => 1,
        "request" => 2,
        "response" => 3,
        "error" => 4,
        _ => 10,
    };
    (rank, layer)
}

fn artifact_metadata_key(execution_id: &str, path: &str) -> Result<String, ExecutionArtifactError> {
    let execution_id = sanitize_execution_id(execution_id)?;
    let path = sanitize_artifact_path(path)?;
    Ok(format!("{}{}", execution_prefix(execution_id), path))
}

fn sanitize_execution_id(id: &str) -> Result<&str, ExecutionArtifactError> {
    let id = id.trim();
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(ExecutionArtifactError::InvalidExecutionId);
    }
    Ok(id)
}

fn sanitize_artifact_prefix(prefix: &str) -> Result<String, ExecutionArtifactError> {
    let prefix = prefix.trim().trim_matches('/');
    if prefix.is_empty() {
        return Ok(String::new());
    }
    sanitize_artifact_path(prefix)
}

fn sanitize_artifact_path(path: &str) -> Result<String, ExecutionArtifactError> {
    let path = path.trim().trim_matches('/');
    if path.is_empty() || path.contains('\\') {
        return Err(ExecutionArtifactError::InvalidPath);
    }
    let mut normalized = Vec::new();
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(ExecutionArtifactError::InvalidPath);
        }
        normalized.push(segment);
    }
    Ok(normalized.join("/"))
}

fn parse_page_token(page_token: Option<&str>) -> Result<usize, ExecutionArtifactError> {
    let Some(page_token) = page_token.map(str::trim).filter(|token| !token.is_empty()) else {
        return Ok(0);
    };
    page_token
        .parse::<usize>()
        .map_err(|_| ExecutionArtifactError::InvalidPageToken)
}

fn normalize_optional_string(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn last_path_segment(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sms::blob_store::local_fs_blob_store;
    use crate::storage::kv::{create_kv_store_from_config, KvStoreConfig};
    use tempfile::tempdir;

    async fn test_index() -> ExecutionArtifactIndex {
        let kv = create_kv_store_from_config(&KvStoreConfig::memory())
            .await
            .expect("memory kv");
        ExecutionArtifactIndex::new(Arc::from(kv))
    }

    #[tokio::test]
    async fn put_and_download_execution_artifact_round_trips_bytes() {
        let index = test_index().await;
        let temp = tempdir().expect("tempdir");
        let store = local_fs_blob_store(
            temp.path().display().to_string(),
            std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
            )),
        )
        .await
        .expect("initialize test Objects store");

        let stored = put_execution_artifact(
            &index,
            store.as_ref(),
            PutExecutionArtifactInput {
                execution_id: "exec-1".to_string(),
                path: "backend_calls/capture-1/semantic.json".to_string(),
                content_type: Some("application/json".to_string()),
                content_encoding: None,
                metadata: HashMap::from([("layer".to_string(), "semantic".to_string())]),
                body: br#"{"ok":true}"#.to_vec(),
            },
        )
        .await
        .expect("put artifact");

        assert_eq!(stored.execution_id, "exec-1");
        assert_eq!(stored.path, "backend_calls/capture-1/semantic.json");
        assert_eq!(stored.content_type.as_deref(), Some("application/json"));
        let blob_meta = store
            .get_blob_metadata(&stored.blob_key)
            .await
            .expect("blob metadata should exist");
        assert_eq!(
            blob_meta.classification.source,
            BlobSource::ExecutionArtifact
        );
        assert_eq!(blob_meta.classification.kind, BlobKind::CaptureArtifact);
        assert!(blob_meta.classification.task_executable_types.is_empty());

        let downloaded =
            download_execution_artifact_from_shared_store(&index, &store, "exec-1", &stored.path)
                .await
                .expect("download artifact")
                .expect("artifact should exist");
        assert_eq!(downloaded.artifact.path, stored.path);
        assert_eq!(downloaded.body, br#"{"ok":true}"#.to_vec());
    }

    #[tokio::test]
    async fn list_execution_artifacts_respects_prefix_and_page_token() {
        let index = test_index().await;
        let temp = tempdir().expect("tempdir");
        let store = local_fs_blob_store(
            temp.path().display().to_string(),
            std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
            )),
        )
        .await
        .expect("initialize test Objects store");
        for idx in 0..3 {
            let path = format!("backend_calls/capture-{idx}/semantic.json");
            let _ = put_execution_artifact(
                &index,
                store.as_ref(),
                PutExecutionArtifactInput {
                    execution_id: "exec-2".to_string(),
                    path,
                    content_type: Some("application/json".to_string()),
                    content_encoding: None,
                    metadata: HashMap::new(),
                    body: format!("{{\"idx\":{idx}}}").into_bytes(),
                },
            )
            .await
            .expect("put artifact");
        }

        let first = index
            .list("exec-2", Some("backend_calls"), 2, None)
            .await
            .expect("first page");
        assert_eq!(first.artifacts.len(), 2);
        assert_eq!(first.next_page_token, "2");

        let second = index
            .list(
                "exec-2",
                Some("backend_calls"),
                2,
                Some(&first.next_page_token),
            )
            .await
            .expect("second page");
        assert_eq!(second.artifacts.len(), 1);
        assert!(second.next_page_token.is_empty());
    }

    #[test]
    fn sanitize_artifact_path_rejects_path_traversal() {
        assert!(sanitize_artifact_path("../secret").is_err());
        assert!(sanitize_artifact_path("backend_calls//capture").is_err());
        assert_eq!(
            sanitize_artifact_path("/backend_calls/capture-1/semantic.json/").unwrap(),
            "backend_calls/capture-1/semantic.json"
        );
    }

    #[tokio::test]
    async fn list_execution_capture_manifest_groups_capture_layers_from_artifact_index() {
        let index = test_index().await;
        let temp = tempdir().expect("tempdir");
        let store = local_fs_blob_store(
            temp.path().display().to_string(),
            std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
            )),
        )
        .await
        .expect("initialize test Objects store");
        let _ = put_execution_artifact(
            &index,
            store.as_ref(),
            PutExecutionArtifactInput {
                execution_id: "exec-3".to_string(),
                path: "backend_calls/capture-1/transport.json".to_string(),
                content_type: Some("application/json".to_string()),
                content_encoding: None,
                metadata: HashMap::from([
                    ("layer".to_string(), "transport".to_string()),
                    ("mode".to_string(), "single".to_string()),
                    ("captured_at_ms".to_string(), "321".to_string()),
                ]),
                body: br#"{"status":200}"#.to_vec(),
            },
        )
        .await
        .expect("put transport artifact");
        let _ = put_execution_artifact(
            &index,
            store.as_ref(),
            PutExecutionArtifactInput {
                execution_id: "exec-3".to_string(),
                path: "backend_calls/capture-1/semantic.json".to_string(),
                content_type: Some("application/json".to_string()),
                content_encoding: None,
                metadata: HashMap::from([
                    ("layer".to_string(), "semantic".to_string()),
                    ("mode".to_string(), "single".to_string()),
                    ("captured_at_ms".to_string(), "321".to_string()),
                ]),
                body: br#"{"ok":true}"#.to_vec(),
            },
        )
        .await
        .expect("put semantic artifact");
        let _ = put_execution_artifact(
            &index,
            store.as_ref(),
            PutExecutionArtifactInput {
                execution_id: "exec-3".to_string(),
                path: "backend_calls/capture-2/error.json".to_string(),
                content_type: Some("application/json".to_string()),
                content_encoding: None,
                metadata: HashMap::from([
                    ("layer".to_string(), "error".to_string()),
                    ("mode".to_string(), "tool_loop".to_string()),
                    ("captured_at_ms".to_string(), "654".to_string()),
                ]),
                body: br#"{"message":"boom"}"#.to_vec(),
            },
        )
        .await
        .expect("put error artifact");

        let manifest = list_execution_capture_manifest(&index, "exec-3")
            .await
            .expect("capture manifest");
        assert_eq!(manifest.execution_id, "exec-3");
        assert_eq!(manifest.next_capture_index, 3);
        assert_eq!(manifest.captures.len(), 2);
        assert_eq!(manifest.captures[0].capture_index, 1);
        assert_eq!(manifest.captures[0].metadata["mode"], "single");
        assert_eq!(manifest.captures[0].artifacts[0].layer, "semantic");
        assert_eq!(manifest.captures[0].artifacts[1].layer, "transport");
        assert_eq!(manifest.captures[1].capture_index, 2);
        assert_eq!(manifest.captures[1].artifacts[0].layer, "error");
    }

    #[tokio::test]
    async fn delete_execution_artifacts_removes_metadata_and_blob_content() {
        let index = test_index().await;
        let temp = tempdir().expect("tempdir");
        let store = local_fs_blob_store(
            temp.path().display().to_string(),
            std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
            )),
        )
        .await
        .expect("initialize test Objects store");
        let stored = put_execution_artifact(
            &index,
            store.as_ref(),
            PutExecutionArtifactInput {
                execution_id: "exec-delete".to_string(),
                path: "backend_calls/capture-1/semantic.json".to_string(),
                content_type: Some("application/json".to_string()),
                content_encoding: None,
                metadata: HashMap::new(),
                body: br#"{"ok":true}"#.to_vec(),
            },
        )
        .await
        .expect("put artifact");

        let deleted = delete_execution_artifacts(&index, store.as_ref(), "exec-delete")
            .await
            .expect("delete artifacts");
        assert_eq!(deleted.deleted_metadata_rows, 1);
        assert_eq!(deleted.deleted_blobs, 1);
        assert!(index
            .get("exec-delete", "backend_calls/capture-1/semantic.json")
            .await
            .expect("read metadata")
            .is_none());
        assert!(matches!(
            store.get_blob(&stored.blob_key).await,
            Err(BlobStoreError::NotFound)
        ));
    }
}
