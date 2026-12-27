//! Durable object-consumer repository / 持久化对象消费者仓储

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::proto::sms::{task_executable_reference, Task};
use crate::sms::blob_store::metadata::ObjectMetadataRepository;
use crate::sms::services::error::SmsError;
use crate::sms::task_status_to_public_str;
use crate::storage::kv::KvStore;

/// Consumer kinds currently tracked by the object relationship store.
/// 对象关系存储当前追踪的 consumer 类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectConsumerKind {
    /// A task executable references one object as its runnable payload.
    /// 一个 task executable 把对象作为其可执行载荷来引用。
    TaskExecutable,
    /// Legacy Project grant pending explicit revocation / 等待显式撤销的旧 Project 授权。
    ProjectFile,
}

impl ObjectConsumerKind {
    /// Return the stable storage/API spelling for this consumer kind.
    /// 返回该 consumer kind 稳定的存储/API 拼写。
    fn as_str(self) -> &'static str {
        match self {
            Self::TaskExecutable => "task_executable",
            Self::ProjectFile => "project_file",
        }
    }
}

/// Lifecycle state of one persisted object-consumer relationship.
/// 一条持久化对象消费者关系的生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectConsumerStatus {
    /// The consumer currently blocks safe deletion.
    /// 该消费者当前会阻断安全删除。
    Active,
    /// The relationship existed before but no longer blocks deletion.
    /// 该关系曾存在，但当前不再阻断删除。
    Released,
}

/// Durable object-consumer record used by admin object APIs.
/// 管理端对象 API 使用的持久化对象消费者记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectConsumerRecord {
    pub object_key: String,
    pub kind: ObjectConsumerKind,
    pub consumer_id: String,
    pub consumer_display_name: String,
    pub consumer_status: ObjectConsumerStatus,
    pub task_id: Option<String>,
    pub task_name: Option<String>,
    pub task_status: Option<String>,
    pub endpoint: Option<String>,
    pub execution_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// KV-backed repository that stores authoritative object-consumer relationships.
/// 基于 KV 的仓储，用于存储权威对象消费者关系。
#[derive(Debug, Clone)]
pub struct KvObjectConsumerRepository {
    kv: Arc<dyn KvStore>,
    pub(crate) metadata: Arc<ObjectMetadataRepository>,
    /// Shared by legacy revocation, consumer repair and HTTP deletion / 旧授权撤销、consumer 修复与 HTTP 删除共用。
    pub(crate) lifecycle: Arc<tokio::sync::RwLock<()>>,
}

/// Semantic alias that highlights the repository role instead of its storage detail.
/// 强调仓储职责而非底层存储细节的语义别名。
pub type ObjectConsumerRepository = KvObjectConsumerRepository;

mod persistence;

mod keys {
    pub const OBJECT_PREFIX: &str = "object_consumer:object:";
    pub const TASK_PREFIX: &str = "object_consumer:task:";

    pub fn object_prefix(object_key: &str) -> String {
        let key = format!("{OBJECT_PREFIX}{object_key}:");
        key
    }

    pub fn object_record(object_key: &str, kind: &str, consumer_id: &str) -> String {
        let key = format!("{OBJECT_PREFIX}{object_key}:{kind}:{consumer_id}");
        key
    }

    pub fn task_prefix(task_id: &str) -> String {
        let key = format!("{TASK_PREFIX}{task_id}:");
        key
    }

    pub fn task_index(task_id: &str, object_key: &str, kind: &str, consumer_id: &str) -> String {
        let key = format!("{TASK_PREFIX}{task_id}:{object_key}:{kind}:{consumer_id}");
        key
    }
}

impl KvObjectConsumerRepository {
    /// Create one object-consumer repository from a KV store.
    /// 基于 KV 存储创建一个对象消费者仓储。
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self {
            metadata: Arc::new(ObjectMetadataRepository::new(kv.clone())),
            kv,
            lifecycle: Arc::new(tokio::sync::RwLock::new(())),
        }
    }

    /// Restore protection for persisted legacy bindings; release only after revocation.
    /// 恢复持久化旧绑定的保护，仅在撤权后释放。
    pub(crate) async fn protect_project_files(
        &self,
        project_id: &str,
        files: &[crate::proto::sms::ProjectFileBinding],
    ) -> Result<(), SmsError> {
        let now = chrono::Utc::now().timestamp_millis();
        for file in files {
            self.put_record(&ObjectConsumerRecord {
                object_key: file.object_key.clone(),
                kind: ObjectConsumerKind::ProjectFile,
                consumer_id: file.binding_id.clone(),
                consumer_display_name: file.path.clone(),
                consumer_status: ObjectConsumerStatus::Active,
                project_id: Some(project_id.to_string()),
                task_id: None,
                task_name: None,
                task_status: None,
                endpoint: None,
                execution_id: None,
                created_at_ms: now,
                updated_at_ms: now,
            })
            .await?;
        }
        Ok(())
    }

    /// Reconcile stale protection from interrupted writes; caller holds lifecycle write lock.
    /// 修复中断写入遗留的保护；调用方持有生命周期写锁。
    pub(crate) async fn reconcile_project_files(
        &self,
        desired: &[(String, crate::proto::sms::ProjectFiles)],
    ) -> Result<(), SmsError> {
        for (id, files) in desired {
            self.protect_project_files(id, &files.files).await?;
        }
        let mut cursor = None;
        loop {
            let page = self
                .metadata
                .page(keys::OBJECT_PREFIX, cursor.as_deref(), false)
                .await
                .map_err(storage_error)?;
            if page.is_empty() {
                break;
            }
            cursor = page.last().map(|p| p.key.clone());
            for pair in page {
                let mut record = decode_record(&pair.key, &pair.value)?;
                if record.kind != ObjectConsumerKind::ProjectFile {
                    continue;
                }
                let active = desired.iter().any(|(id, files)| {
                    record.project_id.as_ref() == Some(id)
                        && files.files.iter().any(|file| {
                            file.binding_id == record.consumer_id
                                && file.object_key == record.object_key
                        })
                });
                if !active && record.consumer_status == ObjectConsumerStatus::Active {
                    record.consumer_status = ObjectConsumerStatus::Released;
                    record.updated_at_ms = chrono::Utc::now().timestamp_millis();
                    self.put_record(&record).await?;
                }
            }
        }
        Ok(())
    }

    /// List all active consumer records for one object.
    /// 列出某个对象当前所有活跃消费者记录。
    pub async fn list_active_consumers(
        &self,
        object_key: &str,
    ) -> Result<Vec<ObjectConsumerRecord>, SmsError> {
        let mut records = self
            .list_consumers(object_key)
            .await?
            .into_iter()
            .filter(|record| record.consumer_status == ObjectConsumerStatus::Active)
            .collect::<Vec<_>>();
        records.sort_by(|lhs, rhs| lhs.consumer_id.cmp(&rhs.consumer_id));
        Ok(records)
    }

    /// Synchronize the authoritative object-consumer set for one task snapshot.
    /// 同步一条 task 快照对应的权威对象消费者集合。
    pub async fn sync_task_consumers(&self, task: &Task) -> Result<(), SmsError> {
        let guard = self.lifecycle.clone().write_owned().await;
        let repo = self.clone();
        let task = task.clone();
        tokio::spawn(async move {
            let _guard = guard;
            repo.sync_task_consumers_locked(&task).await
        })
        .await
        .map_err(|e| SmsError::Serialization(e.to_string()))?
    }

    async fn sync_task_consumers_locked(&self, task: &Task) -> Result<(), SmsError> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let desired = desired_task_consumer(task, now_ms);
        if let Some(record) = &desired {
            if self
                .metadata
                .value(crate::sms::blob_store::metadata::LAYOUT_KEY)
                .await
                .map_err(storage_error)?
                .is_some()
            {
                // Missing dependencies remain valid blocked tasks; transitional objects do not.
                // 缺失依赖仍可形成阻塞态任务，但不能引用上传或删除中的对象。
                match self.metadata.get_ready(&record.object_key).await {
                    Ok(_) | Err(crate::sms::blob_store::BlobStoreError::NotFound) => {}
                    Err(error) => return Err(storage_error(error)),
                }
            }
        }
        let existing = self.load_task_records(&task.task_id).await?;
        let desired_key = desired.as_ref().map(record_storage_key);

        // Publish new protection first; interrupted replacement only over-protects.
        // 先发布新引用保护；中断替换只会保守地保留额外保护。
        if let Some(record) = desired {
            self.put_record(&record).await?;
        }
        for (storage_key, mut record) in existing {
            if Some(storage_key.as_str()) == desired_key.as_deref() {
                continue;
            }
            if record.consumer_status == ObjectConsumerStatus::Active {
                record.consumer_status = ObjectConsumerStatus::Released;
                record.updated_at_ms = now_ms;
                self.put_record(&record).await?;
            }
        }

        Ok(())
    }

    /// Release all active object-consumer relationships owned by one task.
    /// 释放某个 task 持有的全部活跃对象消费者关系。
    pub async fn release_task_consumers(&self, task_id: &str) -> Result<(), SmsError> {
        let guard = self.lifecycle.clone().write_owned().await;
        let repo = self.clone();
        let task_id = task_id.to_owned();
        tokio::spawn(async move {
            let _guard = guard;
            repo.release_task_consumers_locked(&task_id).await
        })
        .await
        .map_err(|e| SmsError::Serialization(e.to_string()))?
    }

    async fn release_task_consumers_locked(&self, task_id: &str) -> Result<(), SmsError> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        for (_, mut record) in self.load_task_records(task_id).await? {
            if record.consumer_status == ObjectConsumerStatus::Active {
                record.consumer_status = ObjectConsumerStatus::Released;
                record.updated_at_ms = now_ms;
                self.put_record(&record).await?;
            }
        }
        Ok(())
    }

    /// Delete all consumer history for one task. This is reserved for write-path rollback.
    /// 删除某个 task 的全部消费者历史；该方法仅用于写路径回滚。
    pub async fn delete_task_consumer_records(&self, task_id: &str) -> Result<(), SmsError> {
        let guard = self.lifecycle.clone().write_owned().await;
        let repo = self.clone();
        let task_id = task_id.to_owned();
        tokio::spawn(async move {
            let _guard = guard;
            repo.delete_task_consumer_records_locked(&task_id).await
        })
        .await
        .map_err(|e| SmsError::Serialization(e.to_string()))?
    }

    async fn delete_task_consumer_records_locked(&self, task_id: &str) -> Result<(), SmsError> {
        // Never remove the last protection before snapshot rollback is durable.
        // 快照回滚持久化之前，不能移除最后的引用保护。
        self.kv.sync().await?;
        if self
            .metadata
            .value(&format!("task:snapshot:{task_id}"))
            .await
            .map_err(storage_error)?
            .is_some()
        {
            return Err(SmsError::InvalidRequest(
                "Cannot remove consumer protection for a persisted task".into(),
            ));
        }
        for pair in self.bounded_records(&keys::task_prefix(task_id)).await? {
            let storage_key = String::from_utf8(pair.value)
                .map_err(|e| SmsError::Serialization(e.to_string()))?;
            self.metadata
                .apply(&[
                    crate::storage::kv::KvMutation::Delete(storage_key),
                    crate::storage::kv::KvMutation::Delete(pair.key),
                ])
                .await
                .map_err(storage_error)?;
        }
        Ok(())
    }
}

fn storage_error(error: crate::sms::blob_store::BlobStoreError) -> SmsError {
    SmsError::Serialization(error.to_string())
}

fn desired_task_consumer(task: &Task, now_ms: i64) -> Option<ObjectConsumerRecord> {
    let object_key = task_executable_object_key(task)?;
    let task_name = (!task.name.trim().is_empty()).then_some(task.name.clone());
    Some(ObjectConsumerRecord {
        object_key: object_key.to_string(),
        kind: ObjectConsumerKind::TaskExecutable,
        consumer_id: task.task_id.clone(),
        consumer_display_name: task_name.clone().unwrap_or_else(|| task.task_id.clone()),
        consumer_status: ObjectConsumerStatus::Active,
        task_id: Some(task.task_id.clone()),
        task_name,
        task_status: Some(task_status_to_public_str(task.status).to_string()),
        endpoint: (!task.endpoint.trim().is_empty()).then_some(task.endpoint.clone()),
        execution_id: None,
        project_id: None,
        created_at_ms: now_ms,
        updated_at_ms: now_ms,
    })
}

fn record_storage_key(record: &ObjectConsumerRecord) -> String {
    keys::object_record(
        &record.object_key,
        record.kind.as_str(),
        &record.consumer_id,
    )
}

fn decode_record(key: &str, bytes: &[u8]) -> Result<ObjectConsumerRecord, SmsError> {
    if bytes.len() > 8192 {
        return Err(SmsError::Serialization(
            "Object consumer metadata exceeds 8 KiB".into(),
        ));
    }
    let record: ObjectConsumerRecord = serde_json::from_slice(bytes).map_err(|error| {
        SmsError::Serialization(format!(
            "failed to decode object consumer record '{}': {}",
            key, error
        ))
    })?;
    if record_storage_key(&record) != key {
        return Err(SmsError::Serialization(
            "Object consumer key does not match record".into(),
        ));
    }
    Ok(record)
}

fn task_executable_object_key(task: &Task) -> Option<&str> {
    match task
        .executable
        .as_ref()?
        .reference
        .as_ref()?
        .target
        .as_ref()?
    {
        task_executable_reference::Target::Object(object) => Some(&object.key),
        task_executable_reference::Target::Uri(_) => None,
    }
}

/// Build one empty in-memory object-consumer repository for test-only gateway fixtures.
/// 为仅测试使用的网关夹具构建一个空的内存对象消费者仓储。
#[cfg(test)]
pub(crate) fn test_object_consumer_repository() -> Arc<ObjectConsumerRepository> {
    Arc::new(ObjectConsumerRepository::new(Arc::new(
        crate::storage::MemoryKvStore::new(),
    )))
}

#[cfg(test)]
mod tests;
