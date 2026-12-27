//! Authoritative Objects records and ordered indexes in the shared business KV.
//! 共享业务 KV 中的权威 Objects 记录与有序索引。
use super::*;
use crate::storage::kv::{AtomicWriteError, KvMutation, KvPair, KvStore};
use tokio::sync::Mutex;

pub(crate) const PREFIX: &str = "object:meta:";
pub(crate) const UPDATED: &str = "object:by_updated:";
pub(crate) const PENDING: &str = "object:pending:";
pub(crate) const LAYOUT_KEY: &str = "object:layout";
pub(crate) const LAYOUT: &[u8] = b"kv-v1";
pub(crate) const PAGE_SIZE: usize = 128;
const MAX_RECORD_BYTES: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Uploading,
    Ready,
    Deleting,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    pub schema: u32,
    pub revision: u64,
    pub state: State,
    pub metadata: BlobMetadata,
}

impl Record {
    pub fn index(&self) -> String {
        format!(
            "{UPDATED}{:020}:{}",
            self.metadata.updated_at.unwrap_or(0),
            self.metadata.key
        )
    }

    pub fn summary(&self) -> BlobSummary {
        BlobSummary {
            key: self.metadata.key.clone(),
            name: self.metadata.name.clone(),
            size: self.metadata.size,
            updated_at: self.metadata.updated_at.unwrap_or(0),
            ref_count: self.metadata.ref_count,
            pinned: self.metadata.pinned,
            classification: self.metadata.classification.clone(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ObjectMetadataRepository {
    pub kv: Arc<dyn KvStore>,
    uncertain: Mutex<bool>,
}

impl ObjectMetadataRepository {
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self {
            kv,
            uncertain: Mutex::new(false),
        }
    }

    /// All Objects repositories share this recovery barrier, including consumers.
    /// 所有 Objects 仓储共享此恢复屏障，包括消费者关系仓储。
    pub async fn ready(&self) -> Result<(), BlobStoreError> {
        let mut uncertain = self.uncertain.lock().await;
        if *uncertain {
            self.kv.sync().await.map_err(internal)?;
            *uncertain = false;
        }
        Ok(())
    }

    pub async fn value(&self, key: &str) -> Result<Option<Vec<u8>>, BlobStoreError> {
        self.ready().await?;
        self.kv.get(&key.to_owned()).await.map_err(internal)
    }

    pub async fn page(
        &self,
        prefix: &str,
        after: Option<&str>,
        reverse: bool,
    ) -> Result<Vec<KvPair>, BlobStoreError> {
        self.ready().await?;
        self.kv
            .scan_prefix_page(prefix, after, PAGE_SIZE, reverse)
            .await
            .map_err(internal)
    }

    pub async fn get(&self, key: &str) -> Result<Record, BlobStoreError> {
        validate_id(key)?;
        let bytes = self
            .value(&format!("{PREFIX}{key}"))
            .await?
            .ok_or(BlobStoreError::NotFound)?;
        decode(key, &bytes)
    }

    pub async fn get_ready(&self, key: &str) -> Result<Record, BlobStoreError> {
        let record = self.get(key).await?;
        if record.state != State::Ready {
            return Err(BlobStoreError::Conflict("Object is not ready"));
        }
        Ok(record)
    }

    /// Caller owns the domain write guard until the native commit finishes.
    /// 调用者持有领域写锁，直到原生提交完成。
    pub async fn apply(&self, mutations: &[KvMutation]) -> Result<(), BlobStoreError> {
        let mut uncertain = self.uncertain.lock().await;
        if *uncertain {
            self.kv.sync().await.map_err(internal)?;
        }
        *uncertain = true;
        match self.kv.apply_atomic(mutations).await {
            Ok(()) => {
                *uncertain = false;
                Ok(())
            }
            Err(AtomicWriteError::Rejected(error)) => {
                *uncertain = false;
                Err(internal(error))
            }
            Err(AtomicWriteError::Unknown(error)) => Err(internal(error)),
        }
    }

    pub async fn save(
        &self,
        record: &Record,
        previous: Option<&Record>,
    ) -> Result<(), BlobStoreError> {
        validate(record)?;
        let bytes = serde_json::to_vec(record).map_err(internal)?;
        if bytes.len() > MAX_RECORD_BYTES {
            return Err(BlobStoreError::Conflict("Object metadata exceeds 8 KiB"));
        }
        let mut batch = Vec::with_capacity(4);
        if let Some(old) = previous.filter(|r| r.state == State::Ready) {
            batch.push(KvMutation::Delete(old.index()));
        }
        batch.push(KvMutation::Put(
            format!("{PREFIX}{}", record.metadata.key),
            bytes,
        ));
        if record.state == State::Ready {
            batch.push(KvMutation::Delete(format!(
                "{PENDING}{}",
                record.metadata.key
            )));
            batch.push(KvMutation::Put(
                record.index(),
                record.metadata.key.as_bytes().to_vec(),
            ));
        } else {
            batch.push(KvMutation::Put(
                format!("{PENDING}{}", record.metadata.key),
                record.metadata.key.as_bytes().to_vec(),
            ));
        }
        self.apply(&batch).await
    }

    pub async fn remove(&self, record: &Record) -> Result<(), BlobStoreError> {
        self.apply(&[
            KvMutation::Delete(format!("{PREFIX}{}", record.metadata.key)),
            KvMutation::Delete(record.index()),
            KvMutation::Delete(format!("{PENDING}{}", record.metadata.key)),
        ])
        .await
    }
}

pub(crate) fn validate_id(key: &str) -> Result<(), BlobStoreError> {
    if !Uuid::parse_str(key).is_ok_and(|id| id.to_string() == key) {
        return Err(BlobStoreError::NotFound);
    }
    Ok(())
}

pub(crate) fn decode(key: &str, bytes: &[u8]) -> Result<Record, BlobStoreError> {
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(BlobStoreError::Internal);
    }
    let record: Record = serde_json::from_slice(bytes).map_err(internal)?;
    validate(&record)?;
    if record.metadata.key != key {
        return Err(BlobStoreError::Internal);
    }
    Ok(record)
}

fn validate(record: &Record) -> Result<(), BlobStoreError> {
    validate_id(&record.metadata.key)?;
    if record.schema != 1
        || record.revision == 0
        || record.metadata.created_at.is_none()
        || record.metadata.updated_at < record.metadata.created_at
        || record
            .metadata
            .name
            .as_ref()
            .is_some_and(|s| s.len() > 1024)
        || record
            .metadata
            .content_type
            .as_ref()
            .is_some_and(|s| s.len() > 256)
        || record.metadata.classification.task_executable_types.len() > 5
    {
        return Err(BlobStoreError::Internal);
    }
    Ok(())
}

pub(crate) fn internal(error: impl std::fmt::Display) -> BlobStoreError {
    tracing::error!(error = %error, "Object storage operation failed");
    BlobStoreError::Internal
}
