use tonic::{Request, Response, Status};
use tracing::warn;

use crate::proto::sms::{
    task_placement_assignment_service_server::TaskPlacementAssignmentService as TaskPlacementAssignmentServiceTrait,
    ListNodeTaskAssignmentsRequest, ListNodeTaskAssignmentsResponse, ListTaskAssignmentsRequest,
    ListTaskAssignmentsResponse, Task,
};
use crate::sms::service::SmsServiceImpl;

impl SmsServiceImpl {
    pub async fn reconcile_task_assignments(&self, task: &Task) -> Result<(), String> {
        self.task_placement().reconcile(task).await
    }

    pub async fn reconcile_all_task_assignments(&self) -> Result<(), String> {
        // Retry forward cleanup even after the authoritative snapshot was removed.
        // 权威快照已删除后，仍重试向前清理。
        for task_id in self
            .task_queries()
            .pending_deletion_cleanup()
            .await
            .map_err(|error| error.to_string())?
        {
            if let Err(error) = self
                .task_lifecycle()
                .complete_deletion(task_id.clone())
                .await
            {
                warn!(%task_id, %error, "Task deletion cleanup retry failed");
            }
        }
        let tasks = self
            .task_queries()
            .snapshots()
            .await
            .map_err(|e| e.to_string())?;
        for task in tasks {
            // Persisted deletion intent survives lost acknowledgements and SMS restarts.
            // 持久化删除意图可在确认丢失或 SMS 重启后继续收尾。
            if task.status == crate::proto::sms::TaskStatus::Deleting as i32 {
                match self
                    .task_lifecycle()
                    .complete_deletion(task.task_id.clone())
                    .await
                {
                    Ok(result) if result.is_complete() => continue,
                    Ok(_) => {}
                    Err(error) => {
                        warn!(task_id = %task.task_id, error = %error, "Task deletion retry failed")
                    }
                }
                self.task_placement()
                    .remove(&task.task_id, chrono::Utc::now().timestamp_millis())
                    .await;
                continue;
            }
            if let Err(error) = self.reconcile_task_assignments(&task).await {
                warn!(task_id = %task.task_id, error = %error, "Task assignment reconcile failed");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[tonic::async_trait]
impl TaskPlacementAssignmentServiceTrait for SmsServiceImpl {
    async fn list_node_task_assignments(
        &self,
        request: Request<ListNodeTaskAssignmentsRequest>,
    ) -> Result<Response<ListNodeTaskAssignmentsResponse>, Status> {
        let node_uuid = request.into_inner().node_uuid;
        if node_uuid.trim().is_empty() {
            return Err(Status::invalid_argument("node_uuid is required"));
        }
        let assignments = self
            .task_assignment_service
            .list_node_assignments(&node_uuid)
            .await;
        Ok(Response::new(ListNodeTaskAssignmentsResponse {
            assignments,
        }))
    }

    async fn list_task_assignments(
        &self,
        request: Request<ListTaskAssignmentsRequest>,
    ) -> Result<Response<ListTaskAssignmentsResponse>, Status> {
        let task_id = request.into_inner().task_id;
        if task_id.trim().is_empty() {
            return Err(Status::invalid_argument("task_id is required"));
        }
        let assignments = self
            .task_assignment_service
            .list_task_assignments(&task_id)
            .await;
        Ok(Response::new(ListTaskAssignmentsResponse { assignments }))
    }
}
