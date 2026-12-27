//! Domain serialization and durable publication / 领域串行化与持久提交。
use super::*;

impl InstanceExecutionIndex {
    pub fn new(kv: Arc<dyn KvStore>, recent_limit: usize, stale_after_ms: i64) -> Self {
        Self {
            kv,
            uncertain: Arc::new(Mutex::new(false)),
            max_recent_executions_per_instance: recent_limit.max(1),
            stale_after_ms: stale_after_ms.max(1),
        }
    }

    pub fn stale_after_ms(&self) -> i64 {
        self.stale_after_ms
    }

    /// Hold the same guard across reads, batch construction and native IO.
    /// 读取、批次构建和原生 IO 始终持有同一守卫。
    pub(super) async fn ready(&self) -> Result<OwnedMutexGuard<bool>, SmsError> {
        let mut guard = self.uncertain.clone().lock_owned().await;
        if *guard {
            self.kv.sync().await?;
            *guard = false;
        }
        Ok(guard)
    }

    pub(super) async fn publish(
        &self,
        mutations: Vec<KvMutation>,
        mut guard: OwnedMutexGuard<bool>,
    ) -> Result<(), SmsError> {
        let kv = self.kv.clone();
        tokio::spawn(async move {
            // Cancellation of the caller must not unlock an in-flight native write.
            // 调用者取消不能解锁仍在执行的原生写入。
            *guard = true;
            match kv.apply_atomic(&mutations).await {
                Ok(()) => {
                    *guard = false;
                    Ok(())
                }
                Err(AtomicWriteError::Rejected(error)) => {
                    *guard = false;
                    Err(SmsError::Database(error))
                }
                Err(AtomicWriteError::Unknown(error)) => Err(SmsError::ServiceUnavailable(error)),
            }
        })
        .await
        .map_err(|error| SmsError::ServiceUnavailable(error.to_string()))?
    }

    pub(super) async fn load<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>, SmsError> {
        self.kv
            .get(&key.to_owned())
            .await?
            .map(|bytes| serialization::deserialize(&bytes))
            .transpose()
            .map_err(SmsError::from)
    }

    pub(super) async fn load_vec<T: serde::de::DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Vec<T>, SmsError> {
        Ok(self.load(key).await?.unwrap_or_default())
    }

    pub(super) async fn load_instance(&self, id: &str) -> Result<Option<Instance>, SmsError> {
        Ok(self
            .load::<StoredInstanceRecord>(&format!("{INSTANCE_KEY_PREFIX}{id}"))
            .await?
            .map(proto_instance_from_stored))
    }

    pub(super) async fn load_execution(&self, id: &str) -> Result<Option<Execution>, SmsError> {
        Ok(self
            .load::<StoredExecutionRecord>(&format!("{EXECUTION_KEY_PREFIX}{id}"))
            .await?
            .map(proto_execution_from_stored))
    }

    pub(super) async fn load_recent_executions_view(
        &self,
        id: &str,
    ) -> Result<StoredRecentExecutionsView, SmsError> {
        Ok(self
            .load(&format!("{IDX_INSTANCE_RECENT_EXECUTIONS_PREFIX}{id}"))
            .await?
            .unwrap_or_default())
    }

    pub(super) async fn instance_tombstone_ms(&self, id: &str) -> Result<Option<i64>, SmsError> {
        self.kv
            .get(&format!("{INSTANCE_TOMBSTONE_KEY_PREFIX}{id}"))
            .await?
            .map(|bytes| {
                let text =
                    String::from_utf8(bytes).map_err(|e| SmsError::Serialization(e.to_string()))?;
                text.parse()
                    .map_err(|e: std::num::ParseIntError| SmsError::Serialization(e.to_string()))
            })
            .transpose()
    }
}

pub(super) fn put<T: serde::Serialize>(
    batch: &mut Vec<KvMutation>,
    key: String,
    value: &T,
) -> Result<(), SmsError> {
    batch.push(KvMutation::Put(key, serialization::serialize(value)?));
    Ok(())
}

impl Default for InstanceExecutionIndex {
    fn default() -> Self {
        Self::new(
            Arc::new(crate::storage::kv::MemoryKvStore::new()),
            1000,
            120_000,
        )
    }
}
