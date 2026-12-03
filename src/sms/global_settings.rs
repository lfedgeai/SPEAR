use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tonic::Status;

use crate::storage::kv::KvStore;

const GLOBAL_EXECUTION_ARCHIVE_SETTINGS_KEY: &str = "settings:global:execution_archive:v1";

/// Persisted global execution archive settings / 持久化的全局 execution archive 设置
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlobalExecutionArchiveSettingsRecord {
    /// Whether execution artifacts should be uploaded by spearlet.
    /// spearlet 是否应上传 execution artifacts。
    pub execution_artifacts_enabled: bool,
    /// Last update timestamp in epoch milliseconds.
    /// 最后更新时间戳（毫秒）。
    pub updated_at_ms: i64,
}

impl Default for GlobalExecutionArchiveSettingsRecord {
    fn default() -> Self {
        Self {
            execution_artifacts_enabled: true,
            updated_at_ms: 0,
        }
    }
}

/// Global settings state backed by the admin KV store / 基于管理 KV 存储的全局设置状态
#[derive(Debug)]
pub struct GlobalSettingsState {
    kv: Arc<dyn KvStore>,
}

impl GlobalSettingsState {
    /// Create a new global settings state / 创建新的全局设置状态
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self { kv }
    }

    /// Load the current execution archive settings / 读取当前 execution archive 设置
    pub async fn get_execution_archive_settings(
        &self,
    ) -> Result<GlobalExecutionArchiveSettingsRecord, Status> {
        let Some(bytes) = self
            .kv
            .get(&GLOBAL_EXECUTION_ARCHIVE_SETTINGS_KEY.to_string())
            .await
            .map_err(map_kv_error)?
        else {
            return Ok(GlobalExecutionArchiveSettingsRecord::default());
        };
        serde_json::from_slice(&bytes).map_err(|error| {
            Status::internal(format!(
                "deserialize execution archive settings failed: {error}"
            ))
        })
    }

    /// Update the current execution archive settings / 更新当前 execution archive 设置
    pub async fn update_execution_archive_settings(
        &self,
        execution_artifacts_enabled: bool,
    ) -> Result<GlobalExecutionArchiveSettingsRecord, Status> {
        let mut record = self.get_execution_archive_settings().await?;
        record.execution_artifacts_enabled = execution_artifacts_enabled;
        record.updated_at_ms = chrono::Utc::now().timestamp_millis();
        self.persist_execution_archive_settings(&record).await?;
        Ok(record)
    }

    /// Persist execution archive settings atomically to KV / 原子写入 execution archive 设置到 KV
    async fn persist_execution_archive_settings(
        &self,
        record: &GlobalExecutionArchiveSettingsRecord,
    ) -> Result<(), Status> {
        let bytes = serde_json::to_vec(record).map_err(|error| {
            Status::internal(format!(
                "serialize execution archive settings failed: {error}"
            ))
        })?;
        self.kv
            .put(&GLOBAL_EXECUTION_ARCHIVE_SETTINGS_KEY.to_string(), &bytes)
            .await
            .map_err(map_kv_error)
    }
}

fn map_kv_error(error: crate::sms::services::error::SmsError) -> Status {
    Status::internal(format!("global settings KV operation failed: {error}"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::storage::kv::{create_kv_store_from_config, KvStoreConfig};

    async fn state() -> GlobalSettingsState {
        let kv = create_kv_store_from_config(&KvStoreConfig::memory())
            .await
            .expect("create memory kv");
        GlobalSettingsState::new(Arc::from(kv))
    }

    #[tokio::test]
    async fn defaults_execution_archive_settings_to_enabled() {
        let state = state().await;
        let record = state
            .get_execution_archive_settings()
            .await
            .expect("read defaults");
        assert!(record.execution_artifacts_enabled);
        assert_eq!(record.updated_at_ms, 0);
    }

    #[tokio::test]
    async fn update_execution_archive_settings_persists_value() {
        let state = state().await;
        let updated = state
            .update_execution_archive_settings(false)
            .await
            .expect("update settings");
        assert!(!updated.execution_artifacts_enabled);
        assert!(updated.updated_at_ms > 0);

        let reloaded = state
            .get_execution_archive_settings()
            .await
            .expect("reload settings");
        assert_eq!(updated, reloaded);
    }
}
