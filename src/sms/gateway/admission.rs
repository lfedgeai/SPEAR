//! Gateway capacity and candidate selection / 网关容量与候选节点选择。
use super::GatewayState;
use crate::proto::sms::{GetNodeRequest, InstanceSummary, Task};
use crate::sms::query_support::{collect_task_instances_bounded, instance_is_active_and_fresh};
use crate::sms::session_trigger_store::{GatewayFailureClass, GatewayTriggerCallKind};
use std::collections::HashMap;
use tonic::Request;
/// Structured admission failures surfaced before a gateway trigger is submitted.
/// 在提交 gateway trigger 之前暴露的结构化 admission 失败类型。
#[derive(Debug)]
pub(crate) enum GatewayTriggerAdmissionError {
    ExecutionIndex(String),
    NodeLookup(String),
    NoIdleInstance,
    NoBootstrappedIdleInstance,
    NoReadyNode,
}

impl GatewayTriggerAdmissionError {
    /// Stable error code exposed to HTTP clients and logs.
    /// 暴露给 HTTP 客户端和日志的稳定错误码。
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::ExecutionIndex(_) => "EXECUTION_INDEX_ERROR",
            Self::NodeLookup(_) => "NODE_LOOKUP_ERROR",
            Self::NoIdleInstance => "NO_IDLE_INSTANCE",
            Self::NoBootstrappedIdleInstance => "NO_BOOTSTRAPPED_IDLE_INSTANCE",
            Self::NoReadyNode => "NO_READY_NODE",
        }
    }

    /// Human-readable message used by HTTP and trigger-store surfaces.
    /// 供 HTTP 和 trigger store 使用的人类可读错误信息。
    pub(crate) fn message(&self) -> String {
        match self {
            Self::ExecutionIndex(message) | Self::NodeLookup(message) => message.clone(),
            Self::NoIdleInstance => "task has no idle instances available".to_string(),
            Self::NoBootstrappedIdleInstance => {
                "task has no bootstrapped idle instances for remote function calls".to_string()
            }
            Self::NoReadyNode => "task has no ready nodes for idle instances".to_string(),
        }
    }

    /// Shared failure class persisted into session/trigger outcomes.
    /// 持久化到 session/trigger outcome 中的共享失败分类。
    pub(super) fn failure_class(&self) -> GatewayFailureClass {
        match self {
            Self::ExecutionIndex(_) => GatewayFailureClass::ExecutionIndexError,
            Self::NodeLookup(_) => GatewayFailureClass::NodeLookupError,
            Self::NoIdleInstance => GatewayFailureClass::NoIdleInstance,
            Self::NoBootstrappedIdleInstance => GatewayFailureClass::NoBootstrappedIdleInstance,
            Self::NoReadyNode => GatewayFailureClass::NoReadyNode,
        }
    }
}
fn count_active_instances_by_node(
    config: &crate::sms::config::SmsConfig,
    instances: &[InstanceSummary],
    now_ms: i64,
) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for inst in instances {
        if !instance_is_active_and_fresh(config, inst.status, inst.last_seen_ms, now_ms) {
            continue;
        }
        *out.entry(inst.node_uuid.clone()).or_insert(0) += 1;
    }
    out
}

fn count_idle_instances_by_node(
    config: &crate::sms::config::SmsConfig,
    instances: &[InstanceSummary],
    now_ms: i64,
) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for inst in instances {
        if !instance_is_active_and_fresh(config, inst.status, inst.last_seen_ms, now_ms) {
            continue;
        }
        if !crate::sms::is_instance_routable(inst.status) || !inst.current_execution_id.is_empty() {
            continue;
        }
        *out.entry(inst.node_uuid.clone()).or_insert(0) += 1;
    }
    out
}

fn instance_is_routable_idle_and_fresh(
    config: &crate::sms::config::SmsConfig,
    instance: &InstanceSummary,
    now_ms: i64,
) -> bool {
    if !instance_is_active_and_fresh(config, instance.status, instance.last_seen_ms, now_ms) {
        return false;
    }
    crate::sms::is_instance_routable(instance.status) && instance.current_execution_id.is_empty()
}

fn count_bootstrapped_idle_instances_by_node(
    config: &crate::sms::config::SmsConfig,
    instances: &[InstanceSummary],
    now_ms: i64,
) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for inst in instances {
        if !instance_is_routable_idle_and_fresh(config, inst, now_ms) {
            continue;
        }
        if !inst.bootstrapped {
            continue;
        }
        *out.entry(inst.node_uuid.clone()).or_insert(0) += 1;
    }
    out
}

/// Prepare the admission plan for a gateway trigger. This explicitly separates “task has idle
/// capacity” from “task has a reachable ready node behind that idle capacity”.
/// 为 gateway trigger 准备 admission plan。该逻辑显式区分“task 仍有 idle 容量”和
/// “这些 idle 容量背后是否存在可达的 ready node”。
pub(crate) async fn prepare_gateway_trigger_admission(
    state: &GatewayState,
    task: &Task,
    call_kind: GatewayTriggerCallKind,
) -> Result<Vec<crate::proto::sms::Node>, GatewayTriggerAdmissionError> {
    let task_id = task.task_id.as_str();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let instances =
        collect_task_instances_bounded(&mut state.execution_index_client.clone(), task_id, 100)
            .await
            .map_err(|e| {
                GatewayTriggerAdmissionError::ExecutionIndex(format!("execution_index error: {e}"))
            })?;
    let active_instance_counts = count_active_instances_by_node(&state.config, &instances, now_ms);
    let idle_instance_counts = count_idle_instances_by_node(&state.config, &instances, now_ms);
    if idle_instance_counts.is_empty() {
        return Err(GatewayTriggerAdmissionError::NoIdleInstance);
    }

    let eligible_idle_counts = if call_kind.requires_bootstrapped_instance() {
        let bootstrapped_counts =
            count_bootstrapped_idle_instances_by_node(&state.config, &instances, now_ms);
        if bootstrapped_counts.is_empty() {
            return Err(GatewayTriggerAdmissionError::NoBootstrappedIdleInstance);
        }
        bootstrapped_counts
    } else {
        idle_instance_counts
    };

    let idle_node_uuids: Vec<String> = eligible_idle_counts.keys().cloned().collect();
    let candidate_nodes = list_ready_nodes_for_task(state, &idle_node_uuids)
        .await
        .map_err(GatewayTriggerAdmissionError::NodeLookup)?;
    rank_ready_nodes(task, candidate_nodes, &active_instance_counts)
}

fn rank_ready_nodes(
    task: &Task,
    mut candidate_nodes: Vec<crate::proto::sms::Node>,
    active_instance_counts: &HashMap<String, usize>,
) -> Result<Vec<crate::proto::sms::Node>, GatewayTriggerAdmissionError> {
    if candidate_nodes.is_empty() {
        return Err(GatewayTriggerAdmissionError::NoReadyNode);
    }
    candidate_nodes.sort_by(|a, b| {
        ready_node_sort_key(task, &a.uuid, active_instance_counts).cmp(&ready_node_sort_key(
            task,
            &b.uuid,
            active_instance_counts,
        ))
    });
    Ok(candidate_nodes)
}

fn ready_node_sort_key<'a>(
    task: &crate::proto::sms::Task,
    node_uuid: &'a str,
    instance_counts: &HashMap<String, usize>,
) -> (bool, usize, &'a str) {
    let existing = *instance_counts.get(node_uuid).unwrap_or(&0);
    let saturated =
        if task.scheduling_strategy == crate::proto::sms::TaskSchedulingStrategy::Spread as i32 {
            existing >= task.desired_replicas.max(1) as usize
        } else {
            false
        };
    (saturated, existing, node_uuid)
}

async fn list_ready_nodes_for_task(
    state: &GatewayState,
    node_uuids: &[String],
) -> Result<Vec<crate::proto::sms::Node>, String> {
    let mut node_client = state.node_client.clone();
    let mut nodes = Vec::new();
    for node_uuid in node_uuids {
        let resp = node_client
            .get_node(Request::new(GetNodeRequest {
                uuid: node_uuid.clone(),
            }))
            .await
            .map_err(|e| format!("node_service error: {e}"))?
            .into_inner();
        if resp.found {
            if let Some(node) = resp.node {
                nodes.push(node);
            }
        }
    }
    Ok(nodes)
}

#[cfg(test)]
mod tests;
