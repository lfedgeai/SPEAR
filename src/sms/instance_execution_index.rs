//! One owner commits records and their query indexes together.
//! 唯一所有者将记录及查询索引一起提交。
use crate::proto::sms::{
    Execution, ExecutionSummary, Instance, InstanceStatus, InstanceSummary, LogRef,
};
use crate::sms::is_execution_terminal;
use crate::sms::services::error::SmsError;
use crate::storage::kv::{serialization, AtomicWriteError, KvMutation, KvStore, RangeOptions};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, OwnedMutexGuard};

mod commit;
#[cfg(test)]
mod durability_tests;
mod executions;
mod instances;
mod queries;
#[cfg(test)]
mod rpc_tests;
#[cfg(test)]
mod test_kv;
#[cfg(test)]
mod tests;

const INSTANCE_KEY_PREFIX: &str = "instance:";
const INSTANCE_TOMBSTONE_KEY_PREFIX: &str = "instance_tombstone:";
const EXECUTION_KEY_PREFIX: &str = "execution:";
const IDX_EXECUTIONS_BY_STARTED_PREFIX: &str = "idx:executions:started_at:";
const IDX_TASK_EXECUTIONS_BY_STARTED_PREFIX: &str = "idx:task_executions:";
const IDX_TASK_ACTIVE_INSTANCES_PREFIX: &str = "idx:task_active_instances:";
const IDX_INSTANCE_RECENT_EXECUTIONS_PREFIX: &str = "idx:instance_recent_executions:";
const SYNTHETIC_EXECUTION_INSTANCE_METADATA_KEY: &str = "synthetic_execution_projection";

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
struct StoredLogRef {
    backend: String,
    uri_prefix: String,
    content_type: String,
    compression: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
struct StoredInstanceRecord {
    instance_id: String,
    task_id: String,
    node_uuid: String,
    status: i32,
    created_at_ms: i64,
    updated_at_ms: i64,
    last_seen_ms: i64,
    current_execution_id: String,
    metadata: HashMap<String, String>,
    bootstrapped: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
struct StoredExecutionRecord {
    execution_id: String,
    invocation_id: String,
    task_id: String,
    function_name: String,
    node_uuid: String,
    instance_id: String,
    status: i32,
    started_at_ms: i64,
    completed_at_ms: i64,
    log_ref: Option<StoredLogRef>,
    metadata: HashMap<String, String>,
    updated_at_ms: i64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
struct StoredInstanceSummary {
    instance_id: String,
    node_uuid: String,
    status: i32,
    last_seen_ms: i64,
    current_execution_id: String,
    bootstrapped: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
struct StoredExecutionSummary {
    execution_id: String,
    task_id: String,
    status: i32,
    started_at_ms: i64,
    completed_at_ms: i64,
    function_name: String,
}

/// Stored hot-view payload for one instance's recent execution index.
/// 单个实例 recent execution 热视图的持久化载荷。
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
struct StoredRecentExecutionsView {
    summaries: Vec<StoredExecutionSummary>,
    retention: Option<StoredExecutionRetentionMarker>,
}

/// Retention watermark for the bounded per-instance recent execution view.
/// 有界 per-instance recent execution 视图对应的保留期 watermark。
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
struct StoredExecutionRetentionMarker {
    evicted_before_started_at_ms: i64,
}

/// One paginated instance execution history page backed by the hot recent-executions index.
/// 一页基于热 recent-executions 索引返回的实例 execution 历史结果。
#[derive(Debug, Clone)]
pub struct InstanceExecutionHistoryPage {
    pub executions: Vec<ExecutionSummary>,
    pub next_page_token: String,
    pub retention: ExecutionHistoryRetentionSnapshot,
}

/// Retention visibility metadata for the bounded instance execution history view.
/// 有界实例 execution 历史视图的保留期可见性元数据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutionHistoryRetentionSnapshot {
    pub retention_limited: bool,
    pub evicted_before_started_at_ms: i64,
    pub retention_limit: usize,
}

#[derive(Debug, Clone)]
pub struct InstanceExecutionIndex {
    kv: Arc<dyn KvStore>,
    // Shared by every clone, including readers recovering unknown commits.
    // 所有克隆共享，包括恢复未知提交结果的读取者。
    uncertain: Arc<Mutex<bool>>,
    max_recent_executions_per_instance: usize,
    stale_after_ms: i64,
}

fn reverse_started_at_key(ts_ms: i64) -> String {
    let normalized = ts_ms.max(0) as u64;
    format!("{:020}", u64::MAX - normalized)
}

fn execution_history_index_prefix(task_id: Option<&str>) -> String {
    match task_id {
        Some(task_id) if !task_id.is_empty() => {
            format!("{}{}:", IDX_TASK_EXECUTIONS_BY_STARTED_PREFIX, task_id)
        }
        _ => IDX_EXECUTIONS_BY_STARTED_PREFIX.to_string(),
    }
}

fn execution_history_index_key(task_id: Option<&str>, rec: &StoredExecutionRecord) -> String {
    format!(
        "{}{}:{}",
        execution_history_index_prefix(task_id),
        reverse_started_at_key(rec.started_at_ms),
        rec.execution_id
    )
}

fn index_prefix_end(prefix: &str) -> String {
    format!("{}{}", prefix, '\u{10FFFF}')
}

fn next_index_cursor(last_key: &str) -> String {
    format!("{}{}", last_key, '\0')
}

fn stored_log_ref_from_proto(lr: &LogRef) -> StoredLogRef {
    StoredLogRef {
        backend: lr.backend.clone(),
        uri_prefix: lr.uri_prefix.clone(),
        content_type: lr.content_type.clone(),
        compression: lr.compression.clone(),
    }
}

fn proto_log_ref_from_stored(lr: StoredLogRef) -> LogRef {
    LogRef {
        backend: lr.backend,
        uri_prefix: lr.uri_prefix,
        content_type: lr.content_type,
        compression: lr.compression,
    }
}

fn stored_instance_record_from_proto(inst: &Instance) -> StoredInstanceRecord {
    StoredInstanceRecord {
        instance_id: inst.instance_id.clone(),
        task_id: inst.task_id.clone(),
        node_uuid: inst.node_uuid.clone(),
        status: inst.status,
        created_at_ms: inst.created_at_ms,
        updated_at_ms: inst.updated_at_ms,
        last_seen_ms: inst.last_seen_ms,
        current_execution_id: inst.current_execution_id.clone(),
        metadata: inst.metadata.clone(),
        bootstrapped: inst.bootstrapped,
    }
}

fn proto_instance_from_stored(rec: StoredInstanceRecord) -> Instance {
    Instance {
        instance_id: rec.instance_id,
        task_id: rec.task_id,
        node_uuid: rec.node_uuid,
        status: rec.status,
        created_at_ms: rec.created_at_ms,
        updated_at_ms: rec.updated_at_ms,
        last_seen_ms: rec.last_seen_ms,
        current_execution_id: rec.current_execution_id,
        metadata: rec.metadata,
        bootstrapped: rec.bootstrapped,
    }
}

fn stored_execution_record_from_proto(exe: &Execution) -> StoredExecutionRecord {
    StoredExecutionRecord {
        execution_id: exe.execution_id.clone(),
        invocation_id: exe.invocation_id.clone(),
        task_id: exe.task_id.clone(),
        function_name: exe.function_name.clone(),
        node_uuid: exe.node_uuid.clone(),
        instance_id: exe.instance_id.clone(),
        status: exe.status,
        started_at_ms: exe.started_at_ms,
        completed_at_ms: exe.completed_at_ms,
        log_ref: exe.log_ref.as_ref().map(stored_log_ref_from_proto),
        metadata: exe.metadata.clone(),
        updated_at_ms: exe.updated_at_ms,
    }
}

fn proto_execution_from_stored(rec: StoredExecutionRecord) -> Execution {
    Execution {
        execution_id: rec.execution_id,
        invocation_id: rec.invocation_id,
        task_id: rec.task_id,
        function_name: rec.function_name,
        node_uuid: rec.node_uuid,
        instance_id: rec.instance_id,
        status: rec.status,
        started_at_ms: rec.started_at_ms,
        completed_at_ms: rec.completed_at_ms,
        log_ref: rec.log_ref.map(proto_log_ref_from_stored),
        metadata: rec.metadata,
        updated_at_ms: rec.updated_at_ms,
    }
}

pub(crate) fn is_instance_active_and_fresh(
    status: i32,
    last_seen_ms: i64,
    now_ms: i64,
    stale_after_ms: i64,
) -> bool {
    if last_seen_ms <= 0 {
        return false;
    }
    if now_ms.saturating_sub(last_seen_ms) > stale_after_ms {
        return false;
    }
    crate::sms::is_instance_live(status)
}

fn parse_offset(token: &str) -> usize {
    token.parse::<usize>().unwrap_or(0)
}

fn synthetic_instance_from_execution(exe: &Execution, now_ms: i64) -> Instance {
    let mut metadata = std::collections::HashMap::new();
    metadata.insert(
        SYNTHETIC_EXECUTION_INSTANCE_METADATA_KEY.to_string(),
        "true".to_string(),
    );
    Instance {
        instance_id: exe.instance_id.clone(),
        task_id: exe.task_id.clone(),
        node_uuid: exe.node_uuid.clone(),
        status: InstanceStatus::Running as i32,
        created_at_ms: 0,
        updated_at_ms: now_ms,
        last_seen_ms: now_ms,
        current_execution_id: exe.execution_id.clone(),
        metadata,
        bootstrapped: false,
    }
}

/// Recognize execution-backed projections consistently across read models.
/// 在各读取模型中一致识别执行派生的实例投影。
pub(crate) fn is_synthetic_execution_instance(inst: &Instance) -> bool {
    inst.metadata
        .get(SYNTHETIC_EXECUTION_INSTANCE_METADATA_KEY)
        .map(|value| value == "true")
        .unwrap_or(false)
        || inst.created_at_ms == 0
}

pub fn make_default_log_ref(execution_id: &str) -> LogRef {
    LogRef {
        backend: "sms_log".to_string(),
        uri_prefix: format!("smslog://executions/{}/", execution_id),
        content_type: "text/plain".to_string(),
        compression: "".to_string(),
    }
}
