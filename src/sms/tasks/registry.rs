//! Task registry implementation / Task registry 实现

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::proto::sms::Task;
use crate::sms::error::SmsResult;
use crate::sms::task_indexing::{
    ensure_endpoint_owner, normalized_task_endpoint, plan_task_endpoint_mutation,
};
use crate::sms::task_lookup::TaskEndpointLookup;

/// In-memory task registry used by hot paths / 热路径使用的内存 task registry
#[derive(Debug, Clone)]
pub(crate) struct TaskRegistry {
    /// In-memory storage for tasks / 任务的内存存储
    tasks: Arc<RwLock<HashMap<String, Task>>>,
    /// endpoint -> task_id index / endpoint -> task_id 索引
    endpoint_index: Arc<RwLock<HashMap<String, String>>>,
}

impl TaskRegistry {
    /// Create a new task registry / 创建新的 task registry
    pub(crate) fn new() -> Self {
        Self {
            tasks: Arc::new(RwLock::new(HashMap::new())),
            endpoint_index: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Register a task / 注册任务
    pub(crate) async fn register_task(&mut self, mut task: Task) -> SmsResult<()> {
        let old_task = {
            let tasks = self.tasks.read().await;
            tasks.get(&task.task_id).cloned()
        };
        let endpoint_plan = plan_task_endpoint_mutation(old_task.as_ref(), &task.endpoint)?;
        task.endpoint = endpoint_plan.normalized_endpoint.clone();

        if !endpoint_plan.normalized_endpoint.is_empty() {
            let mut idx = self.endpoint_index.write().await;
            ensure_endpoint_owner(
                &endpoint_plan.normalized_endpoint,
                &task.task_id,
                idx.get(&endpoint_plan.normalized_endpoint)
                    .map(String::as_str),
            )?;
            if !idx.contains_key(&endpoint_plan.normalized_endpoint) {
                idx.insert(
                    endpoint_plan.normalized_endpoint.clone(),
                    task.task_id.clone(),
                );
            }
            if let Some(stale_endpoint) = endpoint_plan.stale_endpoint_to_remove.as_deref() {
                if idx
                    .get(stale_endpoint)
                    .map(|value| value == &task.task_id)
                    .unwrap_or(false)
                {
                    idx.remove(stale_endpoint);
                }
            }
        }
        let mut tasks = self.tasks.write().await;
        tasks.insert(task.task_id.clone(), task);
        Ok(())
    }

    /// Replace the in-memory task view from persisted snapshots.
    /// 使用持久化快照替换内存中的 task 视图。
    pub(crate) async fn restore_persisted_tasks(&mut self, tasks: Vec<Task>) -> SmsResult<usize> {
        {
            let mut in_memory_tasks = self.tasks.write().await;
            in_memory_tasks.clear();
        }
        {
            let mut endpoint_index = self.endpoint_index.write().await;
            endpoint_index.clear();
        }

        let mut restored = 0usize;
        for task in tasks {
            self.register_task(task).await?;
            restored += 1;
        }
        Ok(restored)
    }

    /// Get a task by ID / 根据ID获取任务
    pub(crate) async fn get_task(&self, task_id: &str) -> SmsResult<Option<Task>> {
        let tasks = self.tasks.read().await;
        Ok(tasks.get(task_id).cloned())
    }

    /// Inspect endpoint reservations in tests; production queries use durable snapshots.
    /// 测试检查端点占用，生产查询使用持久快照。
    #[cfg(test)]
    pub(crate) async fn resolve_routable_task_by_endpoint(
        &self,
        endpoint: &str,
    ) -> SmsResult<Option<Task>> {
        crate::sms::task_lookup::resolve_routable_task_by_endpoint(self, endpoint).await
    }

    /// Inspect speculative records for rollback assertions, only in tests.
    /// 仅供测试检查预提交记录是否已回滚。
    #[cfg(test)]
    pub(super) async fn list_tasks(&self) -> SmsResult<Vec<Task>> {
        Ok(self.tasks.read().await.values().cloned().collect())
    }

    /// Remove a task / 移除任务
    pub(super) async fn remove_task(&mut self, task_id: &str) -> SmsResult<bool> {
        let mut tasks = self.tasks.write().await;
        let removed = tasks.remove(task_id);
        drop(tasks);
        if let Some(task) = removed.as_ref() {
            if let Some(normalized_endpoint) = normalized_task_endpoint(task)? {
                let mut idx = self.endpoint_index.write().await;
                idx.remove(&normalized_endpoint);
            }
        }
        Ok(removed.is_some())
    }
}

impl Default for TaskRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl TaskEndpointLookup for TaskRegistry {
    async fn resolve_task_id_by_normalized_endpoint(
        &self,
        normalized_endpoint: &str,
    ) -> SmsResult<Option<String>> {
        if normalized_endpoint.is_empty() {
            return Ok(None);
        }
        let idx = self.endpoint_index.read().await;
        Ok(idx.get(normalized_endpoint).cloned())
    }

    async fn load_task_by_id(&self, task_id: &str) -> SmsResult<Option<Task>> {
        self.get_task(task_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::TaskStatus;
    use crate::sms::error::SmsError;

    fn make_task(task_id: &str, endpoint: &str) -> Task {
        let mut t = Task::default();
        t.task_id = task_id.to_string();
        t.endpoint = endpoint.to_string();
        t
    }

    #[tokio::test]
    async fn endpoint_is_normalized_and_queryable() {
        let mut svc = TaskRegistry::new();
        svc.register_task(make_task("t1", "Echo_01")).await.unwrap();

        let t = svc
            .resolve_routable_task_by_endpoint("echo_01")
            .await
            .unwrap();
        assert!(t.is_some());
        assert_eq!(t.unwrap().task_id, "t1");

        let t2 = svc
            .resolve_routable_task_by_endpoint("ECHO_01")
            .await
            .unwrap();
        assert!(t2.is_some());
        assert_eq!(t2.unwrap().endpoint, "echo_01");
    }

    #[tokio::test]
    async fn endpoint_conflict_is_rejected() {
        let mut svc = TaskRegistry::new();
        svc.register_task(make_task("t1", "echo")).await.unwrap();
        let err = svc
            .register_task(make_task("t2", "ECHO"))
            .await
            .err()
            .unwrap();
        match err {
            SmsError::Conflict(_) => {}
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[tokio::test]
    async fn remove_task_removes_endpoint_index() {
        let mut svc = TaskRegistry::new();
        svc.register_task(make_task("t1", "echo")).await.unwrap();
        assert!(svc
            .resolve_routable_task_by_endpoint("echo")
            .await
            .unwrap()
            .is_some());

        let removed = svc.remove_task("t1").await.unwrap();
        assert!(removed);
        assert!(svc
            .resolve_routable_task_by_endpoint("echo")
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn deleting_task_is_hidden_from_endpoint_resolution() {
        let mut svc = TaskRegistry::new();
        svc.register_task(make_task("t1", "echo")).await.unwrap();
        let ts = chrono::Utc::now().timestamp();
        // Lifecycle owns transitions; the registry preserves the supplied state.
        // 生命周期用例负责迁移，登记表原样保存传入的状态。
        let mut deleting = make_task("t1", "echo");
        deleting.status = TaskStatus::Deleting as i32;
        deleting.deletion_reason = "delete requested".into();
        deleting.deletion_requested_at = ts;
        svc.register_task(deleting.clone()).await.unwrap();
        assert_eq!(svc.get_task("t1").await.unwrap(), Some(deleting));
        assert!(svc
            .resolve_routable_task_by_endpoint("echo")
            .await
            .unwrap()
            .is_none());
        assert!(svc.get_task("t1").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn deleting_task_reserves_endpoint_until_removed() {
        let mut svc = TaskRegistry::new();
        let task = make_task("t1", "echo");
        svc.register_task(task).await.unwrap();

        let mut deleting = make_task("t1", "echo");
        deleting.status = TaskStatus::Deleting as i32;
        svc.register_task(deleting).await.unwrap();
        assert!(matches!(
            svc.register_task(make_task("t2", "echo")).await,
            Err(SmsError::Conflict(_))
        ));
        let removed = svc.remove_task("t1").await.unwrap();
        assert!(removed);
        assert!(svc.get_task("t1").await.unwrap().is_none());
        svc.register_task(make_task("t2", "echo")).await.unwrap();
    }

    #[tokio::test]
    async fn invalid_endpoint_is_rejected() {
        let mut svc = TaskRegistry::new();
        let err = svc
            .register_task(make_task("t1", "a/b"))
            .await
            .err()
            .unwrap();
        match err {
            SmsError::InvalidRequest(_) => {}
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[tokio::test]
    async fn task_endpoint_name_is_accepted() {
        let mut svc = TaskRegistry::new();
        svc.register_task(make_task("t1", "test")).await.unwrap();
    }

    #[tokio::test]
    async fn endpoint_update_for_same_task_updates_index() {
        let mut svc = TaskRegistry::new();
        svc.register_task(make_task("t1", "echo")).await.unwrap();
        svc.register_task(make_task("t1", "echo2")).await.unwrap();

        assert!(svc
            .resolve_routable_task_by_endpoint("echo")
            .await
            .unwrap()
            .is_none());
        assert!(svc
            .resolve_routable_task_by_endpoint("echo2")
            .await
            .unwrap()
            .is_some());
    }
}
