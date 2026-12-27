//! One lifecycle implementation for LocalFS and S3 content.
//! LocalFS 与 S3 内容共用一个生命周期实现。
use super::metadata::{internal, ObjectMetadataRepository, Record, State};
use super::*;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::storage::content::ContentStore;
use futures::TryStreamExt;
use tokio::sync::Semaphore;

#[derive(Clone)]
pub struct KvBlobStore {
    pub(super) content: ContentStore,
    pub(super) consumers: Arc<ObjectConsumerRepository>,
    pub(super) repo: Arc<ObjectMetadataRepository>,
    pub(super) content_prefix: String,
    pub(super) status: BlobStoreStatus,
    pub(super) max_upload_bytes: u64,
    queries: Arc<Semaphore>,
}

impl KvBlobStore {
    pub(crate) async fn open(
        content: ContentStore,
        consumers: Arc<ObjectConsumerRepository>,
        content_prefix: String,
        status: BlobStoreStatus,
        max_upload_bytes: u64,
    ) -> Result<Self, BlobStoreError> {
        let store = Self {
            repo: consumers.metadata.clone(),
            content,
            consumers,
            content_prefix,
            status,
            max_upload_bytes,
            queries: Arc::new(Semaphore::new(16)),
        };
        let _guard = store.consumers.lifecycle.write().await;
        store.initialize().await?;
        drop(_guard);
        Ok(store)
    }

    pub(super) fn content_key(&self, key: &str) -> String {
        format!("{}{key}", self.content_prefix)
    }

    async fn update(
        &self,
        key: &str,
        mutate: fn(&mut BlobMetadata) -> Result<(), BlobStoreError>,
    ) -> Result<BlobMetadata, BlobStoreError> {
        let guard = self.consumers.lifecycle.clone().write_owned().await;
        let store = self.clone();
        let key = key.to_owned();
        // The task owns the lock across native writes even if its caller is cancelled.
        // 即使调用方取消，任务仍跨原生写操作持有锁。
        tokio::spawn(async move {
            let _guard = guard;
            let old = store.repo.get_ready(&key).await?;
            let mut next = old.clone();
            mutate(&mut next.metadata)?;
            next.revision = next
                .revision
                .checked_add(1)
                .ok_or(BlobStoreError::Internal)?;
            next.metadata.updated_at =
                Some(current_epoch_seconds()?.max(old.metadata.updated_at.unwrap()));
            store.repo.save(&next, Some(&old)).await?;
            Ok(next.metadata)
        })
        .await
        .map_err(internal)?
    }
}

#[async_trait]
impl BlobStore for KvBlobStore {
    async fn put_blob(&self, request: PutBlobRequest) -> Result<BlobMetadata, BlobStoreError> {
        if request.bytes.len() as u64 > self.max_upload_bytes {
            return Err(BlobStoreError::Conflict("Object exceeds upload limit"));
        }
        let guard = self.consumers.lifecycle.clone().write_owned().await;
        let store = self.clone();
        tokio::spawn(async move {
            let _guard = guard;
            store.recover_pending().await?;
            let now = current_epoch_seconds()?;
            let mut record = Record {
                schema: 1,
                revision: 1,
                state: State::Uploading,
                metadata: BlobMetadata {
                    key: Uuid::new_v4().to_string(),
                    name: request.name,
                    content_type: request.content_type,
                    size: request.bytes.len() as u64,
                    created_at: Some(now),
                    updated_at: Some(now),
                    ref_count: 0,
                    pinned: false,
                    classification: request.classification,
                },
            };
            store.repo.save(&record, None).await?;
            store
                .content
                .put(
                    &store.content_key(&record.metadata.key),
                    bytes::Bytes::from(request.bytes),
                )
                .await
                .map_err(internal)?;
            let old = record.clone();
            record.state = State::Ready;
            record.revision += 1;
            store.repo.save(&record, Some(&old)).await?;
            Ok(record.metadata)
        })
        .await
        .map_err(internal)?
    }

    async fn get_blob(&self, key: &str) -> Result<BlobContent, BlobStoreError> {
        let _permit = self.queries.acquire().await.map_err(internal)?;
        let _guard = self.consumers.lifecycle.read().await;
        let record = self.repo.get_ready(key).await?;
        if record.metadata.size > self.max_upload_bytes {
            return Err(BlobStoreError::Conflict("Object exceeds download limit"));
        }
        let bytes = self
            .content
            .read_all(&self.content_key(key), record.metadata.size)
            .await
            .map_err(internal)?;
        Ok(BlobContent {
            bytes,
            content_type: record.metadata.content_type,
        })
    }

    async fn get_blob_range(
        &self,
        key: &str,
        offset: u64,
        length: u32,
    ) -> Result<Vec<u8>, BlobStoreError> {
        let _permit = self.queries.acquire().await.map_err(internal)?;
        let _guard = self.consumers.lifecycle.read().await;
        let record = self.repo.get_ready(key).await?;
        let length = record
            .metadata
            .size
            .saturating_sub(offset)
            .min(length as u64);
        if length == 0 {
            return Ok(Vec::new());
        }
        self.content
            .read(&self.content_key(key), offset, length)
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(internal)
    }

    async fn get_blob_metadata(&self, key: &str) -> Result<BlobMetadata, BlobStoreError> {
        let _guard = self.consumers.lifecycle.read().await;
        Ok(self.repo.get_ready(key).await?.metadata)
    }

    async fn list_blobs(&self, request: ListBlobsRequest) -> Result<BlobListPage, BlobStoreError> {
        let _permit = self.queries.acquire().await.map_err(internal)?;
        let _guard = self.consumers.lifecycle.read().await;
        self.list(&request).await
    }

    async fn delete_blob(&self, key: &str) -> Result<(), BlobStoreError> {
        let guard = self.consumers.lifecycle.clone().write_owned().await;
        let store = self.clone();
        let key = key.to_owned();
        tokio::spawn(async move {
            let _guard = guard;
            let old = store.repo.get(&key).await?;
            if old.metadata.pinned {
                return Err(BlobStoreError::Conflict("Pinned objects cannot be deleted"));
            }
            if old.metadata.ref_count > 0 {
                return Err(BlobStoreError::Conflict(
                    "Referenced objects cannot be deleted",
                ));
            }
            if store
                .consumers
                .has_active_consumers(&key)
                .await
                .map_err(internal)?
            {
                return Err(BlobStoreError::Conflict(
                    "Objects with active consumers cannot be deleted",
                ));
            }
            if old.state == State::Uploading {
                return Err(BlobStoreError::Conflict("Object is not ready"));
            }
            let mut next = old.clone();
            next.state = State::Deleting;
            next.revision = next
                .revision
                .checked_add(1)
                .ok_or(BlobStoreError::Internal)?;
            store.repo.save(&next, Some(&old)).await?;
            store
                .content
                .delete(&store.content_key(&key))
                .await
                .map_err(internal)?;
            store.repo.remove(&next).await
        })
        .await
        .map_err(internal)?
    }

    async fn retain_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError> {
        self.update(key, |meta| {
            meta.ref_count = meta
                .ref_count
                .checked_add(1)
                .ok_or(BlobStoreError::Conflict(
                    "Object reference count limit exceeded",
                ))?;
            Ok(())
        })
        .await
    }

    async fn release_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError> {
        self.update(key, |meta| {
            meta.ref_count = meta
                .ref_count
                .checked_sub(1)
                .ok_or(BlobStoreError::Conflict(
                    "Object reference count is already zero",
                ))?;
            Ok(())
        })
        .await
    }

    async fn pin_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError> {
        self.update(key, |meta| {
            meta.pinned = true;
            Ok(())
        })
        .await
    }

    async fn unpin_blob(&self, key: &str) -> Result<BlobMetadata, BlobStoreError> {
        self.update(key, |meta| {
            meta.pinned = false;
            Ok(())
        })
        .await
    }

    async fn status(&self) -> Result<BlobStoreStatus, BlobStoreError> {
        self.repo.ready().await?;
        // Lazy listing must be polled to actually check remote connectivity.
        // 惰性枚举必须读取首项，才能真正检查远端连接。
        let mut listing = self.content.list("").await.map_err(internal)?;
        let _ = listing.try_next().await.map_err(internal)?;
        Ok(self.status.clone())
    }
}
