//! Shared task endpoint indexing rules / 共享的 task endpoint 索引规则
//!
//! Projection and durable snapshot storage both need to normalize endpoint names,
//! validate unique ownership, and figure out which stale endpoint mapping should
//! be released on updates.
//! 内存 projection 与持久化快照存储都需要对 endpoint 名称做规范化、
//! 校验唯一归属，并在更新时判断应该释放哪条旧的 endpoint 映射。

use crate::proto::sms::Task;
use crate::sms::error::{SmsError, SmsResult};

const ENDPOINT_MAX_LEN: usize = 64;

/// Planned endpoint mutations for one task write / 单次 task 写入对应的 endpoint 变更计划
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskEndpointMutationPlan {
    /// Canonical endpoint that should be persisted on the task snapshot /
    /// 应写回 task 快照的规范 endpoint
    pub(crate) normalized_endpoint: String,
    /// Previous endpoint mapping that should be released after the write /
    /// 写入后应释放的旧 endpoint 映射
    pub(crate) stale_endpoint_to_remove: Option<String>,
}

/// Normalize one gateway endpoint / 规范化一个 gateway endpoint
pub(crate) fn normalize_gateway_endpoint(v: &str) -> SmsResult<String> {
    let trimmed = v.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > ENDPOINT_MAX_LEN {
        return Err(SmsError::InvalidRequest(format!(
            "endpoint too long: {} (max {})",
            trimmed.len(),
            ENDPOINT_MAX_LEN
        )));
    }
    if !trimmed
        .as_bytes()
        .iter()
        .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
    {
        return Err(SmsError::InvalidRequest(
            "endpoint must match ^[A-Za-z0-9_-]+$".to_string(),
        ));
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// Compute canonical endpoint state for one task upsert / 为一次 task upsert 计算规范 endpoint 状态
pub(crate) fn plan_task_endpoint_mutation(
    previous: Option<&Task>,
    raw_endpoint: &str,
) -> SmsResult<TaskEndpointMutationPlan> {
    let normalized_endpoint = normalize_gateway_endpoint(raw_endpoint)?;
    let stale_endpoint_to_remove = previous
        .map(|task| normalize_gateway_endpoint(&task.endpoint))
        .transpose()?
        .filter(|previous_endpoint| {
            !previous_endpoint.is_empty() && previous_endpoint != &normalized_endpoint
        });
    Ok(TaskEndpointMutationPlan {
        normalized_endpoint,
        stale_endpoint_to_remove,
    })
}

/// Normalize the endpoint currently stored on one task snapshot / 规范化 task 快照上当前存储的 endpoint
pub(crate) fn normalized_task_endpoint(task: &Task) -> SmsResult<Option<String>> {
    let normalized_endpoint = normalize_gateway_endpoint(&task.endpoint)?;
    Ok((!normalized_endpoint.is_empty()).then_some(normalized_endpoint))
}

/// Ensure one endpoint is either free or already owned by the same task /
/// 确保某个 endpoint 要么空闲，要么仍归同一个 task 所有
pub(crate) fn ensure_endpoint_owner(
    normalized_endpoint: &str,
    task_id: &str,
    existing_owner: Option<&str>,
) -> SmsResult<()> {
    if normalized_endpoint.is_empty() {
        return Ok(());
    }
    if let Some(existing_owner) = existing_owner.filter(|existing_owner| *existing_owner != task_id)
    {
        return Err(SmsError::Conflict(format!(
            "endpoint already exists: {} (owned by {})",
            normalized_endpoint, existing_owner
        )));
    }
    Ok(())
}
