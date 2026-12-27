//! Snapshot queries and derived readiness, without exposing mutation handles.
//! 持久快照查询与派生就绪状态，不暴露可写句柄。
use std::sync::Arc;

use crate::proto::sms::{Task, TaskOperationalState, TaskResolution, TaskView};
use crate::sms::services::error::SmsError;
use crate::sms::task_operational_state::{
    is_task_bootstrap_blocked, KvTaskOperationalStateRepository, TaskOperationalStateService,
};
use crate::sms::task_repository::TaskRepository;
use crate::sms::task_semantics::is_routable_task;

use super::query_filter::{list_tasks_with_filters_from_snapshots, TaskListQuery};

#[derive(Debug)]
pub(crate) enum TaskQueryError {
    Snapshot(SmsError),
    Snapshots(SmsError),
    Filter(SmsError),
    State(SmsError),
    Endpoint(SmsError),
}

#[derive(Debug)]
pub(crate) struct TaskPage {
    pub(crate) items: Vec<TaskView>,
    pub(crate) total_count: usize,
}

/// Query capabilities share repositories, never return them.
/// 查询能力共享仓储，但不向调用方返回仓储。
#[derive(Clone)]
pub(crate) struct TaskQueries {
    task_repository: Arc<TaskRepository>,
    states: Arc<KvTaskOperationalStateRepository>,
    operational: TaskOperationalStateService,
}

impl TaskQueries {
    pub(super) fn new(
        task_repository: Arc<TaskRepository>,
        states: Arc<KvTaskOperationalStateRepository>,
        operational: TaskOperationalStateService,
    ) -> Self {
        Self {
            task_repository,
            states,
            operational,
        }
    }

    pub(crate) async fn snapshots(&self) -> Result<Vec<Task>, SmsError> {
        self.task_repository.list_tasks().await
    }

    pub(crate) async fn exists(&self, task_id: &str) -> Result<bool, SmsError> {
        crate::sms::orphan_instance_cleanup::task_exists(self.task_repository.clone(), task_id)
            .await
    }

    pub(crate) async fn pending_deletion_cleanup(&self) -> Result<Vec<String>, SmsError> {
        self.task_repository.pending_deletion_cleanup().await
    }

    pub(crate) async fn list(&self, query: &TaskListQuery) -> Result<TaskPage, TaskQueryError> {
        let snapshots = self.snapshots().await.map_err(TaskQueryError::Snapshots)?;
        let page = list_tasks_with_filters_from_snapshots(snapshots, query)
            .map_err(TaskQueryError::Filter)?;
        let mut items = Vec::with_capacity(page.tasks.len());
        for task in page.tasks {
            items.push(self.view(task).await?);
        }
        Ok(TaskPage {
            items,
            total_count: page.total_count,
        })
    }

    pub(crate) async fn get(&self, task_id: &str) -> Result<Option<TaskView>, TaskQueryError> {
        match self
            .task_repository
            .get_task(task_id)
            .await
            .map_err(TaskQueryError::Snapshot)?
        {
            Some(task) => self.view(task).await.map(Some),
            None => Ok(None),
        }
    }

    pub(crate) async fn resolve(
        &self,
        endpoint: &str,
    ) -> Result<Option<TaskResolution>, TaskQueryError> {
        let Some(task) = self
            .task_repository
            .resolve_task_by_endpoint(endpoint)
            .await
            .map_err(TaskQueryError::Endpoint)?
        else {
            return Ok(None);
        };
        // Routing must revalidate dependencies even when a stored state exists.
        // 即使已有持久状态，路由仍必须重新验证依赖。
        let state = self.operational.refresh(&task).await;
        let routable = is_routable_task(&task) && !is_task_bootstrap_blocked(&state);
        Ok(Some(TaskResolution {
            item: Some(TaskView {
                task: Some(task),
                operational_state: Some(state),
            }),
            routable,
        }))
    }

    async fn view(&self, task: Task) -> Result<TaskView, TaskQueryError> {
        let state: TaskOperationalState = match self
            .states
            .get_state(&task.task_id)
            .await
            .map_err(TaskQueryError::State)?
        {
            Some(state) => state,
            None => self.operational.refresh(&task).await,
        };
        Ok(TaskView {
            task: Some(task),
            operational_state: Some(state),
        })
    }
}

#[cfg(test)]
mod tests;
