#[cfg(feature = "sms-rustfs")]
use crate::sms::blob_store_rustfs::rustfs_blob_store;
use crate::sms::config::{ObjectStorageBackend, SmsConfig};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;
use uuid::Uuid;

pub(crate) mod metadata;
mod queries;
mod store;
pub use store::KvBlobStore;
#[cfg(test)]
mod durability_tests;
#[cfg(test)]
mod test_kv;
#[cfg(test)]
mod tests;

/// Blob store errors shared by every content backend.
/// 所有内容后端共享的 BlobStore 错误定义。
#[derive(Debug, Error)]
pub enum BlobStoreError {
    #[error("blob not found")]
    NotFound,
    #[error("blob lifecycle conflict: {0}")]
    Conflict(&'static str),
    #[error("blob store internal error")]
    Internal,
}

/// Request for storing a new blob.
/// 新 Blob 写入请求。
#[derive(Debug, Clone)]
pub struct PutBlobRequest {
    pub name: Option<String>,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
    pub classification: BlobClassification,
}

/// Logical source of one blob object.
/// 一个 blob 对象的逻辑来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobSource {
    UserUploaded,
    ExecutionArtifact,
}

/// Logical kind of one blob object.
/// 一个 blob 对象的逻辑类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobKind {
    GenericFile,
    ExecutableWasm,
    CaptureArtifact,
}

/// Supported usage filters for blob listings.
/// blob 列表支持的用途过滤语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobUsage {
    TaskExecutable,
}

/// Task executable types that one blob may support as an object-backed artifact.
/// 一个 blob 在 object-backed artifact 场景下可支持的任务可执行类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlobExecutableType {
    Binary,
    Script,
    Container,
    Wasm,
    Process,
}

/// Stable classification metadata stored next to each blob.
/// 与每个 blob 一起持久化的稳定分类元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobClassification {
    pub source: BlobSource,
    pub kind: BlobKind,
    pub task_executable_types: Vec<BlobExecutableType>,
}

/// Content returned by a blob download.
/// Blob 下载返回的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobContent {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

/// Canonical object metadata used by the admin and public object APIs.
/// 管理端与公共对象 API 使用的标准对象元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobMetadata {
    pub key: String,
    pub name: Option<String>,
    pub content_type: Option<String>,
    pub size: u64,
    pub created_at: Option<u64>,
    pub updated_at: Option<u64>,
    pub ref_count: u32,
    pub pinned: bool,
    pub classification: BlobClassification,
}

/// Summary row returned by object listing APIs.
/// 对象列表接口返回的摘要行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobSummary {
    pub key: String,
    pub name: Option<String>,
    pub size: u64,
    pub updated_at: u64,
    pub ref_count: u32,
    pub pinned: bool,
    pub classification: BlobClassification,
}

/// Paginated listing page for object summaries.
/// 对象摘要的分页结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobListPage {
    pub items: Vec<BlobSummary>,
    pub total_count: usize,
}

/// Canonical blob list request shared by object APIs and future callers.
/// 对象 API 与未来调用方共享的标准 blob 列表请求。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListBlobsRequest {
    pub query: Option<String>,
    pub source: Option<BlobSource>,
    pub kind: Option<BlobKind>,
    pub usage: Option<BlobUsage>,
    pub executable_type: Option<BlobExecutableType>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// Health and implementation metadata for the current blob backend.
/// 当前 Blob 后端的健康状态与实现元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobStoreStatus {
    pub backend: String,
    pub healthy: bool,
    pub message: String,
}

/// Shared blob store handle used by gateway state and object APIs.
/// 网关状态与对象 API 共享的 BlobStore 句柄。
pub type SharedBlobStore = Arc<dyn BlobStore>;

/// Common operations required by SMS object handlers.
/// SMS 对象处理器依赖的通用存储操作。
#[async_trait]
pub trait BlobStore: Send + Sync {
    async fn put_blob(&self, request: PutBlobRequest) -> Result<BlobMetadata, BlobStoreError>;
    async fn get_blob(&self, key: &str) -> Result<BlobContent, BlobStoreError>;
    /// Read only the requested bytes; never download then slice / 仅读取请求范围，不整份下载后切片
    async fn get_blob_range(
        &self,
        key: &str,
        offset: u64,
        length: u32,
    ) -> Result<Vec<u8>, BlobStoreError>;
    async fn get_blob_metadata(&self, key: &str) -> Result<BlobMetadata, BlobStoreError>;
    async fn delete_blob(&self, key: &str) -> Result<(), BlobStoreError>;
    async fn list_blobs(&self, request: ListBlobsRequest) -> Result<BlobListPage, BlobStoreError>;
    async fn retain_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError>;
    async fn release_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError>;
    async fn pin_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError>;
    async fn unpin_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError>;
    async fn status(&self) -> Result<BlobStoreStatus, BlobStoreError>;
}

fn blob_matches_usage(classification: &BlobClassification, usage: BlobUsage) -> bool {
    match usage {
        BlobUsage::TaskExecutable => !classification.task_executable_types.is_empty(),
    }
}

/// Apply query and classification filters after one backend has enumerated blob summaries.
/// 在后端枚举出 blob 摘要之后，统一应用查询与分类过滤规则。
pub fn filter_blob_summaries(items: &mut Vec<BlobSummary>, request: &ListBlobsRequest) {
    if let Some(query) = request
        .query
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let needle = query.to_lowercase();
        items.retain(|item| {
            item.key.to_lowercase().contains(&needle)
                || item
                    .name
                    .as_ref()
                    .map(|name| name.to_lowercase().contains(&needle))
                    .unwrap_or(false)
        });
    }

    if let Some(source) = request.source {
        items.retain(|item| item.classification.source == source);
    }
    if let Some(kind) = request.kind {
        items.retain(|item| item.classification.kind == kind);
    }
    if let Some(usage) = request.usage {
        items.retain(|item| blob_matches_usage(&item.classification, usage));
    }
    if let Some(executable_type) = request.executable_type {
        items.retain(|item| {
            item.classification
                .task_executable_types
                .contains(&executable_type)
        });
    }
}

/// Build one store using the existing business KV and consumer coordinator.
/// 使用现有业务 KV 与消费者协调器创建唯一存储实例。
pub async fn build_blob_store(
    config: &SmsConfig,
    consumers: Arc<crate::sms::object_consumers::ObjectConsumerRepository>,
) -> anyhow::Result<SharedBlobStore> {
    match config.object_storage.backend {
        ObjectStorageBackend::LocalFs => {
            let content = crate::storage::content::ContentStore::local(
                &config.object_storage.local_fs.root_dir,
            )
            .await?;
            Ok(Arc::new(
                KvBlobStore::open(
                    content,
                    consumers,
                    String::new(),
                    BlobStoreStatus {
                        backend: "local-fs-blobstore".into(),
                        healthy: true,
                        message: "OpenDAL LocalFS content with authoritative KV metadata".into(),
                    },
                    config.max_upload_bytes,
                )
                .await?,
            ))
        }
        ObjectStorageBackend::Rustfs => {
            #[cfg(feature = "sms-rustfs")]
            {
                rustfs_blob_store(
                    &config.object_storage.rustfs,
                    consumers,
                    config.max_upload_bytes,
                )
                .await
            }
            #[cfg(not(feature = "sms-rustfs"))]
            anyhow::bail!("RustFS support is disabled; enable the sms-rustfs feature")
        }
    }
}

/// Explicit dependency injection also keeps local fixtures on the production implementation.
/// 显式依赖注入使本地测试也使用生产实现。
pub async fn local_fs_blob_store(
    root_dir: impl Into<String>,
    consumers: Arc<crate::sms::object_consumers::ObjectConsumerRepository>,
) -> anyhow::Result<SharedBlobStore> {
    let mut config = SmsConfig::default();
    config.object_storage.backend = ObjectStorageBackend::LocalFs;
    config.object_storage.local_fs.root_dir = root_dir.into();
    build_blob_store(&config, consumers).await
}

fn current_epoch_seconds() -> Result<u64, BlobStoreError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(metadata::internal)
        .map(|duration| duration.as_secs())
}
