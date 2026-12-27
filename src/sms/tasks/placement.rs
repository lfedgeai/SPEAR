//! Derived placement state and best-effort node notifications.
//! 派生分配状态与尽力发送的节点通知。
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::warn;

use crate::proto::sms::Task;
use crate::proto::spearlet::{
    instance_service_client::InstanceServiceClient, ReconcileTaskAssignmentsNowRequest,
};
use crate::sms::placement::planner::PlacementPlanner;
use crate::sms::services::{
    node_service::NodeService,
    task_assignment_service::{AssignmentReplaceResult, TaskAssignmentService},
};
use crate::sms::task_operational_state::TaskOperationalStateService;

/// Registration and periodic reconciliation share one implementation.
/// 注册与周期对账共享同一份实现。
#[derive(Clone)]
pub(crate) struct TaskPlacement {
    planner: PlacementPlanner,
    operational_state: TaskOperationalStateService,
    assignments: Arc<TaskAssignmentService>,
    nodes: Arc<RwLock<NodeService>>,
}

impl TaskPlacement {
    pub(crate) fn new(
        planner: PlacementPlanner,
        operational_state: TaskOperationalStateService,
        assignments: Arc<TaskAssignmentService>,
        nodes: Arc<RwLock<NodeService>>,
    ) -> Self {
        Self {
            planner,
            operational_state,
            assignments,
            nodes,
        }
    }

    pub(crate) async fn reconcile(&self, task: &Task) -> Result<(), String> {
        // Validate once, including tasks that currently desire zero replicas.
        // 每轮只校验一次，包括当前目标副本数为零的任务。
        let state = self.operational_state.refresh(task).await;
        let desired = self.planner.compute_task_assignments(task, &state).await?;
        self.replace(
            &task.task_id,
            desired,
            chrono::Utc::now().timestamp_millis(),
        )
        .await;
        Ok(())
    }

    pub(crate) async fn replace(&self, task_id: &str, desired: HashMap<String, u32>, now: i64) {
        let result = self
            .assignments
            .replace_task_assignments(task_id, desired, now)
            .await;
        self.notify(task_id, affected_nodes(&result)).await;
    }

    pub(crate) async fn remove(&self, task_id: &str, now: i64) {
        let result = self.assignments.remove_task_assignments(task_id, now).await;
        self.notify(task_id, affected_nodes(&result)).await;
    }

    async fn notify(&self, task_id: &str, nodes: HashSet<String>) {
        for node_uuid in nodes {
            let node_service = self.nodes.read().await.clone();
            let Some(node) = node_service.get_node(&node_uuid).await.ok().flatten() else {
                continue;
            };
            let task_id = task_id.to_string();
            tokio::spawn(async move {
                let url = format!("http://{}:{}", node.ip_address, node.port);
                let channel = match tonic::transport::Channel::from_shared(url) {
                    Ok(endpoint) => endpoint
                        .connect_timeout(Duration::from_secs(3))
                        .connect_lazy(),
                    Err(error) => {
                        warn!(error = %error, node_uuid = %node.uuid,
                            "Invalid spearlet url for task assignment fast path");
                        return;
                    }
                };
                let mut client = InstanceServiceClient::new(channel);
                // The authoritative assignment is committed before this bounded hint.
                // 权威分配先提交，再发送有超时上限的提示。
                match tokio::time::timeout(
                    Duration::from_secs(5),
                    client.reconcile_task_assignments_now(ReconcileTaskAssignmentsNowRequest {
                        task_id,
                    }),
                )
                .await
                {
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => warn!(error = %error, node_uuid = %node.uuid,
                        "Task assignment fast path reconcile RPC failed"),
                    Err(_) => warn!(node_uuid = %node.uuid,
                        "Task assignment fast path reconcile RPC timed out"),
                }
            });
        }
    }
}

/// Notify new and removed placements once per node.
/// 新增与移除的分配均通知，每个节点仅一次。
pub(crate) fn affected_nodes(result: &AssignmentReplaceResult) -> HashSet<String> {
    result
        .upserts
        .iter()
        .chain(result.deletes.iter())
        .map(|assignment| assignment.node_uuid.clone())
        .collect()
}
