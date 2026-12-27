//! Apply observations to the current snapshot while holding the authoritative write lock.
//! 持有权威写锁时，将观测字段应用到当前快照。
use super::*;

impl TaskLifecycle {
    pub(crate) async fn observe(
        &self,
        task_id: String,
        observation: TaskObservation,
    ) -> Result<Option<Task>, SmsError> {
        validate_task_id(&task_id)?;
        let application = self.clone();
        self.tasks
            .mutation_tracker
            .spawn(async move {
                let _membership = application.projects.membership.clone().read_owned().await;
                let mut registry = application.tasks.registry.clone().write_owned().await;
                let Some(previous) = application.tasks.task_repository.get_task(&task_id).await?
                else {
                    return Ok(None);
                };
                let mut task = previous.clone();
                match observation {
                    TaskObservation::Status { status, updated_at } => {
                        if task.status != TaskStatus::Deleting as i32 {
                            task.status = status;
                        }
                        task.last_heartbeat = timestamp_or_now(updated_at);
                    }
                    TaskObservation::Result {
                        uri,
                        status,
                        completed_at,
                        metadata,
                    } => {
                        if !uri.is_empty() {
                            task.last_result_uri = uri.clone();
                            if !task.result_uris.contains(&uri) {
                                task.result_uris.push(uri);
                            }
                        }
                        task.last_result_status = status;
                        task.last_completed_at = timestamp_or_now(completed_at);
                        task.last_result_metadata = metadata;
                    }
                }
                application
                    .persist_change(&mut registry, &previous, &task)
                    .await?;
                Ok(Some(task))
            })?
            .await
            .map_err(worker_error)?
    }
}

fn timestamp_or_now(timestamp: i64) -> i64 {
    if timestamp > 0 {
        timestamp
    } else {
        chrono::Utc::now().timestamp()
    }
}
