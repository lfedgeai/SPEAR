//! Protocol mapping for Task queries and lifecycle outcomes.
//! Task 查询和生命周期结果的协议映射。
use super::{DeletionCompletion, DeletionOutcome};
use crate::proto::sms::{CompleteTaskDeletionResponse, DeleteTaskResponse};

/// Preserve query protocol errors without making the use case depend on tonic.
/// 保留查询协议错误，同时避免用例依赖 tonic。
pub(crate) fn query_status(error: super::TaskQueryError) -> tonic::Status {
    use super::TaskQueryError;
    use tonic::Status;
    match error {
        TaskQueryError::Snapshot(error) => {
            let inner = Status::internal(format!("Failed to load task snapshot: {error}"));
            Status::internal(format!("Failed to get task: {inner}"))
        }
        TaskQueryError::Snapshots(error) => {
            Status::internal(format!("Failed to list task snapshots: {error}"))
        }
        TaskQueryError::Filter(error) => Status::internal(format!("Failed to list tasks: {error}")),
        TaskQueryError::State(error) => {
            Status::internal(format!("Failed to load task operational state: {error}"))
        }
        TaskQueryError::Endpoint(error) => {
            Status::internal(format!("Failed to resolve endpoint: {error}"))
        }
    }
}

pub(crate) fn completion_response(
    task_id: String,
    outcome: DeletionCompletion,
) -> CompleteTaskDeletionResponse {
    CompleteTaskDeletionResponse {
        success: outcome.is_complete(),
        message: match outcome {
            DeletionCompletion::Deleted => "Task deleted successfully".into(),
            DeletionCompletion::AlreadyDeleted => "Task already deleted".into(),
            DeletionCompletion::Pending(count) => {
                format!("Task deletion pending: {count} active instance(s) still registered")
            }
            DeletionCompletion::NotDeleting => "Task is not being deleted".into(),
        },
        task_id,
    }
}

pub(crate) fn deletion_response(task_id: String, outcome: DeletionOutcome) -> DeleteTaskResponse {
    let (message, task) = match outcome {
        DeletionOutcome::AlreadyDeleted => ("Task already deleted".into(), None),
        DeletionOutcome::Deleted => ("Task deleted successfully".into(), None),
        DeletionOutcome::Pending {
            task,
            repeated,
            completion,
        } => {
            let prefix = if repeated {
                "Task deletion already in progress"
            } else {
                "Task deletion requested"
            };
            let message = match completion {
                Some(outcome) => format!(
                    "{prefix}; {}",
                    completion_response(task_id.clone(), outcome).message
                ),
                None => prefix.into(),
            };
            (message, Some(*task))
        }
    };
    DeleteTaskResponse {
        success: true,
        message,
        task_id,
        task,
    }
}
