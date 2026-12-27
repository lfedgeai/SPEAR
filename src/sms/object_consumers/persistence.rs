//! Atomic relationship persistence and bounded lookups / 原子关系持久化与有界查询。
use super::*;

impl KvObjectConsumerRepository {
    pub(super) async fn list_consumers(
        &self,
        object_key: &str,
    ) -> Result<Vec<ObjectConsumerRecord>, SmsError> {
        self.metadata.ready().await.map_err(storage_error)?;
        let mut records = Vec::new();
        for pair in self
            .bounded_records(&keys::object_prefix(object_key))
            .await?
        {
            records.push(decode_record(&pair.key, &pair.value)?);
        }
        Ok(records)
    }

    pub(super) async fn load_task_records(
        &self,
        task_id: &str,
    ) -> Result<Vec<(String, ObjectConsumerRecord)>, SmsError> {
        self.metadata.ready().await.map_err(storage_error)?;
        let mut records = Vec::new();
        for pair in self.bounded_records(&keys::task_prefix(task_id)).await? {
            let storage_key = String::from_utf8(pair.value).map_err(|error| {
                SmsError::Serialization(format!(
                    "invalid object consumer task index '{}': {}",
                    pair.key, error
                ))
            })?;
            let Some(record_bytes) = self.kv.get(&storage_key).await? else {
                return Err(SmsError::Serialization(
                    "Missing indexed object consumer".into(),
                ));
            };
            records.push((
                storage_key.clone(),
                decode_record(&storage_key, &record_bytes)?,
            ));
        }
        Ok(records)
    }

    pub(super) async fn put_record(&self, record: &ObjectConsumerRecord) -> Result<(), SmsError> {
        let key = record_storage_key(record);
        let bytes = serde_json::to_vec(record).map_err(|error| {
            SmsError::Serialization(format!(
                "serialize object consumer record failed: {}",
                error
            ))
        })?;
        if bytes.len() > 8192 {
            return Err(SmsError::InvalidRequest(
                "Object consumer metadata exceeds 8 KiB".into(),
            ));
        }
        let mut batch = vec![crate::storage::kv::KvMutation::Put(key.clone(), bytes)];
        if let Some(task_id) = &record.task_id {
            batch.push(crate::storage::kv::KvMutation::Put(
                keys::task_index(
                    task_id,
                    &record.object_key,
                    record.kind.as_str(),
                    &record.consumer_id,
                ),
                key.into_bytes(),
            ));
        }
        self.metadata.apply(&batch).await.map_err(storage_error)
    }

    /// Legacy all-record responses fail explicitly above their bounded response budget.
    /// 既有全量响应超过有界响应预算时明确报错，不静默截断。
    pub(super) async fn bounded_records(
        &self,
        prefix: &str,
    ) -> Result<Vec<crate::storage::kv::KvPair>, SmsError> {
        let mut records = Vec::new();
        let mut cursor = None;
        loop {
            let page = self
                .metadata
                .page(prefix, cursor.as_deref(), false)
                .await
                .map_err(storage_error)?;
            if page.is_empty() {
                return Ok(records);
            }
            if records.len() + page.len() > 1024 {
                return Err(SmsError::InvalidRequest(
                    "Object consumer response exceeds 1024 records".into(),
                ));
            }
            cursor = page.last().map(|p| p.key.clone());
            records.extend(page);
        }
    }

    /// Deletion needs only existence, not an unbounded consumer response.
    /// 删除仅需判断是否存在引用，无需构造无界消费者响应。
    pub(crate) async fn has_active_consumers(&self, object: &str) -> Result<bool, SmsError> {
        self.kv.sync().await?;
        let mut cursor = None;
        loop {
            let page = self
                .metadata
                .page(&keys::object_prefix(object), cursor.as_deref(), false)
                .await
                .map_err(storage_error)?;
            if page.is_empty() {
                return Ok(false);
            }
            cursor = page.last().map(|pair| pair.key.clone());
            for pair in page {
                let record = decode_record(&pair.key, &pair.value)?;
                if record.consumer_status == ObjectConsumerStatus::Active {
                    return Ok(true);
                }
                // A task snapshot remains authoritative until its deletion is durable.
                // 在删除持久化前，task 快照仍是权威引用，不能被提前释放的关系绕过。
                if let Some(task_id) = record.task_id {
                    if let Some(bytes) = self
                        .metadata
                        .value(&format!("task:snapshot:{task_id}"))
                        .await
                        .map_err(storage_error)?
                    {
                        let task = <Task as prost::Message>::decode(bytes.as_slice())
                            .map_err(|e| SmsError::Serialization(e.to_string()))?;
                        if task_executable_object_key(&task) == Some(object) {
                            return Ok(true);
                        }
                    }
                }
            }
        }
    }
}
