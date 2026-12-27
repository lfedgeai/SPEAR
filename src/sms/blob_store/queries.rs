//! Bounded metadata queries, layout validation and interrupted-operation recovery.
//! 有界元数据查询、布局校验及中断操作恢复。
use super::metadata::*;
use super::*;
use futures::TryStreamExt;

impl KvBlobStore {
    pub(super) async fn initialize(&self) -> Result<(), BlobStoreError> {
        self.repo.kv.sync().await.map_err(internal)?;
        match self.repo.value(LAYOUT_KEY).await? {
            Some(marker) if marker == LAYOUT => {}
            Some(_) => {
                return Err(BlobStoreError::Conflict(
                    "Unsupported Objects metadata layout",
                ))
            }
            None => {
                if !self.repo.page("object:", None, false).await?.is_empty() {
                    return Err(BlobStoreError::Conflict(
                        "Existing Objects metadata requires offline migration",
                    ));
                }
                let mut entries = self.content.list("").await.map_err(internal)?;
                while let Some(entry) = entries.try_next().await.map_err(internal)? {
                    if !entry.metadata().is_dir() {
                        return Err(BlobStoreError::Conflict(
                            "Existing Objects content requires offline migration",
                        ));
                    }
                }
                self.repo
                    .apply(&[crate::storage::kv::KvMutation::Put(
                        LAYOUT_KEY.into(),
                        LAYOUT.to_vec(),
                    )])
                    .await?;
            }
        }
        self.validate_layout().await?;
        self.recover_pending().await
    }

    async fn validate_layout(&self) -> Result<(), BlobStoreError> {
        let mut cursor = None;
        loop {
            let page = self.repo.page("object:", cursor.as_deref(), false).await?;
            if page.is_empty() {
                return Ok(());
            }
            cursor = page.last().map(|pair| pair.key.clone());
            for pair in page {
                if pair.key == LAYOUT_KEY {
                    continue;
                }
                if let Some(key) = pair.key.strip_prefix(PREFIX) {
                    let record = decode(key, &pair.value)?;
                    let ready = record.state == State::Ready;
                    let index = self.repo.value(&record.index()).await?;
                    let pending = self.repo.value(&format!("{PENDING}{key}")).await?;
                    let expected = Some(key.as_bytes().to_vec());
                    if (ready && (index != expected || pending.is_some()))
                        || (!ready && (pending != expected || index.is_some()))
                    {
                        return Err(BlobStoreError::Internal);
                    }
                    if ready {
                        let size = self
                            .content
                            .size(&self.content_key(key))
                            .await
                            .map_err(internal)?;
                        if size != record.metadata.size {
                            return Err(BlobStoreError::Internal);
                        }
                    }
                } else if pair.key.starts_with(UPDATED) || pair.key.starts_with(PENDING) {
                    let key = std::str::from_utf8(&pair.value).map_err(internal)?;
                    let record = self.repo.get(key).await?;
                    let expected = if record.state == State::Ready {
                        record.index()
                    } else {
                        format!("{PENDING}{key}")
                    };
                    if pair.key != expected {
                        return Err(BlobStoreError::Internal);
                    }
                } else {
                    return Err(BlobStoreError::Conflict("Unknown Objects metadata key"));
                }
            }
        }
    }

    /// Under the write lock no upload is active; only durable pending records are reclaimed.
    /// 写锁内不存在活动上传；仅回收持久化 pending 记录，不按对象年龄猜测。
    pub(super) async fn recover_pending(&self) -> Result<(), BlobStoreError> {
        loop {
            let page = self.repo.page(PENDING, None, false).await?;
            if page.is_empty() {
                return Ok(());
            }
            for pair in page {
                let key = std::str::from_utf8(&pair.value).map_err(internal)?;
                let record = self.repo.get(key).await?;
                if record.state == State::Ready
                    || pair.key != format!("{PENDING}{key}")
                    || self
                        .consumers
                        .has_active_consumers(key)
                        .await
                        .map_err(internal)?
                    || record.metadata.pinned
                    || record.metadata.ref_count != 0
                {
                    return Err(BlobStoreError::Internal);
                }
                self.content
                    .delete(&self.content_key(key))
                    .await
                    .map_err(internal)?;
                self.repo.remove(&record).await?;
            }
        }
    }

    pub(super) async fn list(
        &self,
        request: &ListBlobsRequest,
    ) -> Result<BlobListPage, BlobStoreError> {
        let limit = request.limit.unwrap_or(100);
        if limit > 1000 {
            return Err(BlobStoreError::Conflict("Object list limit exceeds 1000"));
        }
        let offset = request.offset.unwrap_or(0);
        let mut items = Vec::new();
        let mut total_count = 0usize;
        let mut cursor = None;
        loop {
            let page = self.repo.page(UPDATED, cursor.as_deref(), true).await?;
            if page.is_empty() {
                break;
            }
            cursor = page.last().map(|pair| pair.key.clone());
            let mut summaries = Vec::with_capacity(page.len());
            for pair in page {
                let key = std::str::from_utf8(&pair.value).map_err(internal)?;
                let record = self.repo.get_ready(key).await?;
                if record.index() != pair.key {
                    return Err(BlobStoreError::Internal);
                }
                summaries.push(record.summary());
            }
            filter_blob_summaries(&mut summaries, request);
            for summary in summaries {
                if total_count >= offset && items.len() < limit {
                    items.push(summary);
                }
                total_count = total_count.checked_add(1).ok_or(BlobStoreError::Internal)?;
            }
        }
        Ok(BlobListPage { items, total_count })
    }
}
