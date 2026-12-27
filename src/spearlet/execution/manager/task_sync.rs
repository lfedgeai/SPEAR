//! Reconcile local SMS-owned tasks from authoritative state, never event history.
//! 根据权威状态对账本地 SMS 任务，不依赖事件历史。

use super::*;
use crate::proto::sms::{task_service_client::TaskServiceClient, GetTaskRequest, TaskStatus};
use crate::spearlet::execution::artifact::InvocationType;

impl TaskExecutionManager {
    /// Check each local SMS task independently so one failure cannot block another deletion.
    /// 独立检查每个本地 SMS 任务，单个失败不阻断其他任务的删除。
    pub async fn reconcile_local_task_states(&self) -> ExecutionResult<()> {
        let mut first_error = None;
        for task in self.list_tasks() {
            if task.spec.invocation_type != InvocationType::ExistingTask {
                continue;
            }
            if let Err(error) = self.reconcile_local_task_state(task.id()).await {
                warn!(task_id = %task.id(), error = %error, "Task state reconciliation failed");
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// A failed read is not deletion; only a valid missing/deleting snapshot authorizes cleanup.
    /// 读取失败不等于删除；只有合法的缺失或删除中快照才允许清理。
    pub async fn reconcile_local_task_state(&self, task_id: &str) -> ExecutionResult<()> {
        let _sync = self.assignment_sync_lock.lock().await;
        let Some(task) = self.get_task_by_id(task_id) else {
            return Ok(());
        };
        if task.spec.invocation_type != InvocationType::ExistingTask {
            return Ok(());
        }
        let channel = self
            .sms_channel
            .clone()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "sms_grpc_addr is empty".into(),
            })?;
        let mut client = TaskServiceClient::new(channel);
        let response = timeout(
            Duration::from_secs(5),
            client.get_task(GetTaskRequest {
                task_id: task_id.into(),
            }),
        )
        .await
        .map_err(|_| ExecutionError::RuntimeError {
            message: "get_task timed out".into(),
        })?
        .map_err(|error| ExecutionError::RuntimeError {
            message: error.to_string(),
        })?
        .into_inner();

        let deleting = if response.found {
            let snapshot = response.item.and_then(|item| item.task).ok_or_else(|| {
                ExecutionError::InvalidRequest {
                    message: "invalid task state snapshot".into(),
                }
            })?;
            if snapshot.task_id != task_id
                || TaskStatus::try_from(snapshot.status)
                    .ok()
                    .filter(|s| *s != TaskStatus::Unknown)
                    .is_none()
            {
                return Err(ExecutionError::InvalidRequest {
                    message: "invalid task state snapshot".into(),
                });
            }
            snapshot.status == TaskStatus::Deleting as i32
        } else {
            if response.item.is_some() {
                return Err(ExecutionError::InvalidRequest {
                    message: "invalid task state snapshot".into(),
                });
            }
            true
        };
        if deleting {
            self.delete_task_runtime(task_id, Some("task state reconciliation".into()))
                .await?;
        }
        Ok(())
    }
}
