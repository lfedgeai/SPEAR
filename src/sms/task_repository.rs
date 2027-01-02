//! KV-backed Task records, endpoint indexes, and deletion cleanup markers.
//! 基于 KV 的 Task 记录、endpoint 索引与删除清理标记。

use std::sync::Arc;

use async_trait::async_trait;
use prost::Message;

use crate::proto::sms::Task;
use crate::sms::services::error::SmsError;
use crate::sms::task_indexing::{
    ensure_endpoint_owner, normalized_task_endpoint, plan_task_endpoint_mutation,
};
use crate::sms::task_lookup::{
    resolve_routable_task_by_endpoint as resolve_routable_task_by_endpoint_shared,
    resolve_task_by_endpoint as resolve_task_by_endpoint_shared, TaskEndpointLookup,
};
use crate::storage::kv::KvStore;

mod access;
pub(crate) use access::TaskAccessLease;

/// Task repository key helpers / task 仓储键辅助
mod keys {
    /// Prefix for persisted task snapshots / 持久化 task 快照前缀
    pub const TASK_PREFIX: &str = "task:snapshot:";
    /// Prefix for persisted endpoint index / 持久化 endpoint 索引前缀
    pub const ENDPOINT_PREFIX: &str = "task:endpoint:";

    /// Build one task snapshot key / 构建单条 task 快照键
    pub fn task(task_id: &str) -> String {
        format!("{TASK_PREFIX}{task_id}")
    }

    /// Build one endpoint index key / 构建单条 endpoint 索引键
    pub fn endpoint(endpoint: &str) -> String {
        format!("{ENDPOINT_PREFIX}{endpoint}")
    }
}

/// Store the current Task record, not a history of versions, in the shared KV store.
/// 在共享 KV 存储中保存 Task 当前记录，不保存历史版本。
#[derive(Debug, Clone)]
pub struct TaskRepository {
    kv: Arc<dyn KvStore>,
    access: access::TaskAccess,
}

impl TaskRepository {
    /// Create a repository from a KV store / 基于 KV 存储创建仓储
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self {
            kv,
            access: access::TaskAccess::default(),
        }
    }

    /// Hold across authorization and publication, never across content upload.
    /// 跨授权检查与发布持有，但不跨内容上传持有。
    pub(crate) async fn access_lease(&self, task_id: &str) -> TaskAccessLease {
        self.access.read(task_id).await
    }

    /// Insert or replace the current Task record / 插入或替换 Task 当前记录
    pub async fn upsert_task(&self, task: &Task) -> Result<(), SmsError> {
        let repository = self.clone();
        let task = task.clone();
        // Native KV work must retain the exclusive lease after caller cancellation.
        // 调用者取消后，原生 KV 工作仍必须持有排他租约。
        tokio::spawn(async move {
            let _lease = repository.access.write(&task.task_id).await;
            repository.upsert_inner(&task).await
        })
        .await
        .map_err(|_| SmsError::ServiceUnavailable("Task snapshot worker failed".into()))?
    }

    async fn upsert_inner(&self, task: &Task) -> Result<(), SmsError> {
        let previous = self.get_task(&task.task_id).await?;
        // Snapshot updates may not move tasks between projects / 快照更新不得迁移项目归属
        if previous
            .as_ref()
            .is_some_and(|old| old.project_id != task.project_id)
        {
            return Err(SmsError::InvalidRequest(
                "Task project_id is immutable".to_string(),
            ));
        }
        let endpoint_plan = plan_task_endpoint_mutation(previous.as_ref(), &task.endpoint)?;
        ensure_endpoint_owner(
            &endpoint_plan.normalized_endpoint,
            &task.task_id,
            self.resolve_endpoint_task_id(&endpoint_plan.normalized_endpoint)
                .await?
                .as_deref(),
        )?;

        let mut canonical_task = task.clone();
        canonical_task.endpoint = endpoint_plan.normalized_endpoint.clone();
        let bytes = canonical_task.encode_to_vec();
        self.kv.put(&keys::task(&task.task_id), &bytes).await?;

        if let Some(stale_endpoint) = endpoint_plan.stale_endpoint_to_remove.as_deref() {
            let _ = self.kv.delete(&keys::endpoint(stale_endpoint)).await?;
        }
        if !endpoint_plan.normalized_endpoint.is_empty() {
            let task_id_bytes = task.task_id.clone().into_bytes();
            self.kv
                .put(
                    &keys::endpoint(&endpoint_plan.normalized_endpoint),
                    &task_id_bytes,
                )
                .await?;
        }
        Ok(())
    }

    /// Delete one task snapshot / 删除一条 task 快照
    pub async fn delete_task(&self, task_id: &str) -> Result<bool, SmsError> {
        self.delete_guarded(task_id, false).await
    }

    async fn delete_inner(&self, task_id: &str) -> Result<bool, SmsError> {
        if let Some(task) = self.get_task(task_id).await? {
            if let Some(normalized_endpoint) = normalized_task_endpoint(&task)? {
                let _ = self
                    .kv
                    .delete(&keys::endpoint(&normalized_endpoint))
                    .await?;
            }
        }
        self.kv
            .delete(&keys::task(task_id))
            .await
            .map_err(SmsError::from)
    }

    /// Fence snapshot removal before releasing durable object protection.
    /// 释放持久对象保护之前，确保持久化快照删除。
    pub(crate) async fn delete_task_durable(&self, task_id: &str) -> Result<bool, SmsError> {
        self.delete_guarded(task_id, true).await
    }

    async fn delete_guarded(&self, task_id: &str, durable: bool) -> Result<bool, SmsError> {
        let repository = self.clone();
        let task_id = task_id.to_owned();
        tokio::spawn(async move {
            let _lease = repository.access.write(&task_id).await;
            if durable {
                // Retain retry intent even when the snapshot itself is already gone.
                // 即使快照已消失，也保留后续清理的重试意图。
                repository
                    .kv
                    .put(&format!("task:deletion_cleanup:{task_id}"), &Vec::new())
                    .await?;
            }
            let deleted = repository.delete_inner(&task_id).await?;
            if durable {
                repository.kv.sync().await?;
            }
            Ok(deleted)
        })
        .await
        .map_err(|_| SmsError::ServiceUnavailable("Task deletion worker failed".into()))?
    }

    /// Enumerate unfinished cleanup, including tasks whose snapshots are gone.
    /// 列举未完成清理，包括快照已经消失的任务。
    pub(crate) async fn pending_deletion_cleanup(&self) -> Result<Vec<String>, SmsError> {
        const PREFIX: &str = "task:deletion_cleanup:";
        Ok(self
            .kv
            .keys_with_prefix(PREFIX)
            .await?
            .into_iter()
            .map(|key| key[PREFIX.len()..].to_owned())
            .collect())
    }

    /// A cleanup marker reserves the ID until all dependent state is released.
    /// 清理标记保留任务 ID，直至所有依赖状态释放。
    pub(crate) async fn cleanup_pending(&self, task_id: &str) -> Result<bool, SmsError> {
        Ok(self
            .kv
            .get(&format!("task:deletion_cleanup:{task_id}"))
            .await?
            .is_some())
    }

    /// Retire retry intent only after all cleanup succeeds.
    /// 所有清理成功后才移除重试意图。
    pub(crate) async fn finish_deletion_cleanup(&self, task_id: &str) -> Result<(), SmsError> {
        self.kv
            .delete(&format!("task:deletion_cleanup:{task_id}"))
            .await?;
        self.kv.sync().await.map_err(SmsError::from)
    }

    /// Load one persisted task snapshot / 载入单条已持久化的 task 快照
    pub async fn get_task(&self, task_id: &str) -> Result<Option<Task>, SmsError> {
        let Some(bytes) = self.kv.get(&keys::task(task_id)).await? else {
            return Ok(None);
        };
        Ok(Some(decode_task_snapshot(&keys::task(task_id), &bytes)?))
    }

    /// Check whether one task snapshot exists / 检查 task 快照是否存在
    pub async fn task_exists(&self, task_id: &str) -> Result<bool, SmsError> {
        Ok(self.get_task(task_id).await?.is_some())
    }

    /// Resolve one routable task by endpoint from durable storage.
    /// 从持久化存储中按 endpoint 解析一个可路由 task。
    pub async fn resolve_routable_task_by_endpoint(
        &self,
        endpoint: &str,
    ) -> Result<Option<Task>, SmsError> {
        resolve_routable_task_by_endpoint_shared(self, endpoint).await
    }

    /// Resolve one persisted task by endpoint without applying lifecycle routability filtering.
    /// 从持久化存储中按 endpoint 解析一条 task，不额外施加 lifecycle 可路由过滤。
    pub async fn resolve_task_by_endpoint(&self, endpoint: &str) -> Result<Option<Task>, SmsError> {
        resolve_task_by_endpoint_shared(self, endpoint).await
    }

    /// Load all persisted task snapshots / 载入所有已持久化的 task 快照
    pub async fn list_tasks(&self) -> Result<Vec<Task>, SmsError> {
        let mut tasks = Vec::new();
        for pair in self.kv.scan_prefix(keys::TASK_PREFIX).await? {
            let task = decode_task_snapshot(&pair.key, &pair.value)?;
            tasks.push(task);
        }
        tasks.sort_by(|lhs, rhs| lhs.task_id.cmp(&rhs.task_id));
        Ok(tasks)
    }

    async fn resolve_endpoint_task_id(&self, endpoint: &str) -> Result<Option<String>, SmsError> {
        if endpoint.is_empty() {
            return Ok(None);
        }
        let Some(bytes) = self.kv.get(&keys::endpoint(endpoint)).await? else {
            return Ok(None);
        };
        String::from_utf8(bytes).map(Some).map_err(|error| {
            SmsError::Serialization(format!("invalid task endpoint index: {}", error))
        })
    }
}

#[async_trait]
impl TaskEndpointLookup for TaskRepository {
    async fn resolve_task_id_by_normalized_endpoint(
        &self,
        normalized_endpoint: &str,
    ) -> Result<Option<String>, SmsError> {
        self.resolve_endpoint_task_id(normalized_endpoint).await
    }

    async fn load_task_by_id(&self, task_id: &str) -> Result<Option<Task>, SmsError> {
        self.get_task(task_id).await
    }
}

fn decode_task_snapshot(key: &str, bytes: &[u8]) -> Result<Task, SmsError> {
    Task::decode(bytes).map_err(|error| {
        SmsError::Serialization(format!(
            "failed to decode persisted task snapshot '{}': {}",
            key, error
        ))
    })
}

#[cfg(test)]
mod tests;
