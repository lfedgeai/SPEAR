//! Independent immutable content keys; user paths never reach storage / 独立不可变内容键，用户路径不进入存储。
use super::config::ContentStorage;
use crate::storage::content::{ContentStore as SharedContentStore, S3ContentConfig};
use bytes::Bytes;
use futures::TryStreamExt;
use tonic::Status;

pub(crate) struct ContentStore {
    store: SharedContentStore,
    #[cfg(test)]
    pub(super) read_pause: Option<std::sync::Arc<ReadPause>>,
}

/// Per-store fault injection pauses the actual read future, never the pin implementation.
/// 每个存储实例的故障注入暂停实际读取 future，不替换 pin 实现。
#[cfg(test)]
#[derive(Default)]
pub(super) struct ReadPause {
    pub enabled: std::sync::atomic::AtomicBool,
    pub entered: tokio::sync::Notify,
    pub resume: tokio::sync::Notify,
}

impl ContentStore {
    /// Missing metadata never authorizes adoption or reclamation of existing bytes.
    /// 元数据缺失不代表可以接管或回收已有字节。
    pub(crate) async fn ensure_empty(&self) -> Result<(), Status> {
        let mut entries = self.objects().await?;
        while let Some(entry) = entries.try_next().await.map_err(storage_error)? {
            if !entry.metadata().is_dir() {
                return Err(Status::failed_precondition(
                    "Existing ProjectFS content requires offline migration",
                ));
            }
        }
        Ok(())
    }

    pub(crate) async fn new(config: &ContentStorage) -> Result<Self, Status> {
        match config {
            ContentStorage::Local { root } => Ok(Self {
                store: SharedContentStore::local(root)
                    .await
                    .map_err(storage_error)?,
                #[cfg(test)]
                read_pause: None,
            }),
            ContentStorage::S3 {
                bucket,
                prefix,
                region,
                endpoint,
                allow_http,
            } => Ok(Self {
                store: SharedContentStore::s3(S3ContentConfig {
                    bucket,
                    prefix,
                    region,
                    endpoint: endpoint.as_deref(),
                    allow_http: *allow_http,
                })
                .map_err(storage_error)?,
                #[cfg(test)]
                read_pause: None,
            }),
        }
    }

    fn path(&self, project: &str, content: &str) -> String {
        format!("{project}/content/{content}")
    }

    pub(crate) async fn put(
        &self,
        project: &str,
        content: &str,
        bytes: Bytes,
    ) -> Result<(), Status> {
        self.store
            .put(&self.path(project, content), bytes)
            .await
            .map_err(storage_error)
    }

    pub(crate) async fn read(
        &self,
        project: &str,
        content: &str,
        offset: u64,
        length: u64,
    ) -> Result<Bytes, Status> {
        if length == 0 {
            return Ok(Bytes::new());
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| Status::out_of_range("Read range overflow"))?;
        #[cfg(test)]
        if let Some(pause) = &self.read_pause {
            if pause
                .enabled
                .swap(false, std::sync::atomic::Ordering::AcqRel)
            {
                pause.entered.notify_one();
                pause.resume.notified().await;
            }
        }
        self.store
            .read(&self.path(project, content), offset, end - offset)
            .await
            .map_err(storage_error)
    }

    pub(crate) async fn delete(&self, project: &str, content: &str) -> Result<(), Status> {
        match self.store.delete(&self.path(project, content)).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == opendal::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(storage_error(error)),
        }
    }

    /// Enumerate only the dedicated Project namespace for reclamation / 回收只枚举独立 Project 命名空间。
    #[cfg(test)]
    pub(crate) async fn keys(&self, project: &str) -> Result<Vec<String>, Status> {
        let prefix = self.path(project, "");
        let mut entries = self.store.list(&prefix).await.map_err(storage_error)?;
        let mut keys = Vec::new();
        while let Some(entry) = entries.try_next().await.map_err(storage_error)? {
            if entry.metadata().is_file() {
                keys.push(entry.name().to_string());
            }
        }
        Ok(keys)
    }

    /// Stream deleted projects too, without collecting project IDs or object keys.
    /// 同时流式枚举已删除项目，不收集项目 ID 或对象键。
    pub(crate) async fn objects(&self) -> Result<opendal::Lister, Status> {
        self.store.list("").await.map_err(storage_error)
    }
}

pub(super) fn storage_error(error: opendal::Error) -> Status {
    tracing::warn!(%error, "Project filesystem content operation failed");
    match error.kind() {
        opendal::ErrorKind::NotFound => Status::not_found("File content unavailable"),
        _ => Status::unavailable("Project filesystem content storage unavailable"),
    }
}
