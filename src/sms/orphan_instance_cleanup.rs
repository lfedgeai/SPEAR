use std::collections::HashSet;
use std::sync::Arc;

use tokio::sync::RwLock;
use tracing::warn;

use crate::proto::sms::{EventOp, Instance, InstanceStatus};
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::services::task_service::TaskService as TaskServiceImpl;
use crate::sms::unified_events::UnifiedEventBus;
use crate::sms::{error::SmsError, error::SmsResult};

fn tombstone_event_from_instance(inst: &Instance, deleted_at_ms: i64) -> Instance {
    Instance {
        instance_id: inst.instance_id.clone(),
        task_id: inst.task_id.clone(),
        node_uuid: inst.node_uuid.clone(),
        status: InstanceStatus::Terminated as i32,
        created_at_ms: inst.created_at_ms,
        updated_at_ms: deleted_at_ms,
        last_seen_ms: deleted_at_ms,
        current_execution_id: String::new(),
        metadata: inst.metadata.clone(),
    }
}

pub(crate) async fn tombstone_orphan_instance(
    idx: &InstanceExecutionIndex,
    unified_events: &UnifiedEventBus,
    inst: &Instance,
    deleted_at_ms: i64,
) -> SmsResult<bool> {
    let (accepted, _) = idx
        .tombstone_instance_record(&inst.instance_id, &inst.task_id, deleted_at_ms)
        .await?;
    if !accepted {
        return Ok(false);
    }
    if let Err(error) = unified_events
        .publish_instance_event(
            &tombstone_event_from_instance(inst, deleted_at_ms),
            EventOp::Delete,
        )
        .await
    {
        warn!(
            error = %error,
            instance_id = %inst.instance_id,
            task_id = %inst.task_id,
            "publish orphan instance delete event failed"
        );
    }
    Ok(true)
}

pub(crate) async fn cleanup_orphan_instances(
    task_service: Arc<RwLock<TaskServiceImpl>>,
    idx: Arc<InstanceExecutionIndex>,
    unified_events: Arc<UnifiedEventBus>,
) -> SmsResult<usize> {
    let instances = idx.list_all_instances().await?;
    if instances.is_empty() {
        return Ok(0);
    }

    let active_task_ids: HashSet<String> = {
        let svc = task_service.read().await;
        svc.list_tasks()
            .await?
            .into_iter()
            .map(|task| task.task_id)
            .collect()
    };

    let mut cleaned = 0usize;
    for inst in instances {
        if active_task_ids.contains(&inst.task_id) {
            continue;
        }
        let deleted_at_ms = inst
            .updated_at_ms
            .max(inst.last_seen_ms)
            .max(chrono::Utc::now().timestamp_millis());
        if tombstone_orphan_instance(&idx, &unified_events, &inst, deleted_at_ms).await? {
            cleaned += 1;
        }
    }
    Ok(cleaned)
}

pub(crate) async fn task_exists(
    task_service: Arc<RwLock<TaskServiceImpl>>,
    task_id: &str,
) -> Result<bool, SmsError> {
    let svc = task_service.read().await;
    Ok(svc.get_task(task_id).await?.is_some())
}

#[cfg(test)]
mod tests {
    use super::cleanup_orphan_instances;
    use crate::proto::sms::{Instance, InstanceStatus, Task, TaskStatus};
    use crate::sms::instance_execution_index::InstanceExecutionIndex;
    use crate::sms::services::task_service::TaskService as TaskServiceImpl;
    use crate::sms::unified_events::UnifiedEventBus;
    use crate::storage::kv::{KvStore, MemoryKvStore};
    use std::collections::HashMap;
    use std::sync::Arc;
    use tokio::sync::RwLock;

    fn make_instance(instance_id: &str, task_id: &str, updated_at_ms: i64) -> Instance {
        Instance {
            instance_id: instance_id.to_string(),
            task_id: task_id.to_string(),
            node_uuid: "node-a".to_string(),
            status: InstanceStatus::Running as i32,
            created_at_ms: updated_at_ms,
            updated_at_ms,
            last_seen_ms: updated_at_ms,
            current_execution_id: String::new(),
            metadata: HashMap::new(),
        }
    }

    fn make_task(task_id: &str) -> Task {
        let mut task = Task::default();
        task.task_id = task_id.to_string();
        task.name = task_id.to_string();
        task.status = TaskStatus::Active as i32;
        task.endpoint = format!("ep-{}", task_id);
        task.version = "v1".to_string();
        task.metadata = HashMap::new();
        task.config = HashMap::new();
        task.desired_replicas = 1;
        task
    }

    #[tokio::test]
    async fn cleanup_orphan_instances_tombstones_missing_task_rows() {
        let task_service = Arc::new(RwLock::new(TaskServiceImpl::new()));
        {
            let mut svc = task_service.write().await;
            svc.register_task(make_task("task-live")).await.unwrap();
        }
        let idx = Arc::new(InstanceExecutionIndex::default());
        let kv: Arc<dyn KvStore> = Arc::new(MemoryKvStore::new());
        let unified_events = Arc::new(UnifiedEventBus::new(kv));

        let live = make_instance("inst-live", "task-live", 100);
        idx.upsert_instance_record(live.clone()).await.unwrap();
        idx.project_instance_views(&live, 100).await.unwrap();
        let orphan = make_instance("inst-orphan", "task-missing", 120);
        idx.upsert_instance_record(orphan.clone()).await.unwrap();
        idx.project_instance_views(&orphan, 120).await.unwrap();

        let cleaned = cleanup_orphan_instances(task_service, idx.clone(), unified_events)
            .await
            .unwrap();
        assert_eq!(cleaned, 1);
        assert!(idx.get_instance("inst-live").await.unwrap().is_some());
        assert!(idx.get_instance("inst-orphan").await.unwrap().is_none());
        let (live, _) = idx
            .list_task_instances("task-live", 200, 10, "")
            .await
            .unwrap();
        assert_eq!(live.len(), 1);
        let (orphan, _) = idx
            .list_task_instances("task-missing", 200, 10, "")
            .await
            .unwrap();
        assert!(orphan.is_empty());
    }
}
