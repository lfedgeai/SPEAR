//! Shared task endpoint lookup helpers / 共享的 task endpoint 查询辅助
//!
//! Both the in-memory projection and the durable snapshot repository expose the
//! same high-level read semantics: resolve one task by endpoint, optionally with
//! routability filtering.
//! 内存 projection 与持久化 snapshot repository 暴露的是同一套高层读取语义：
//! 按 endpoint 解析 task，并可选施加可路由过滤。

use async_trait::async_trait;

use crate::proto::sms::Task;
use crate::sms::services::error::SmsResult;
use crate::sms::task_indexing::normalize_gateway_endpoint;
use crate::sms::task_semantics::is_routable_task;

/// Endpoint-driven task lookup contract / 基于 endpoint 的 task 查询契约
#[async_trait]
pub(crate) trait TaskEndpointLookup {
    /// Resolve the task id currently owned by one canonical endpoint /
    /// 按规范 endpoint 解析当前拥有该 endpoint 的 task id
    async fn resolve_task_id_by_normalized_endpoint(
        &self,
        normalized_endpoint: &str,
    ) -> SmsResult<Option<String>>;

    /// Load one task by task id / 按 task id 载入 task
    async fn load_task_by_id(&self, task_id: &str) -> SmsResult<Option<Task>>;
}

/// Resolve one task by endpoint without applying routability filtering.
/// 按 endpoint 解析 task，不施加可路由过滤。
pub(crate) async fn resolve_task_by_endpoint<L>(
    lookup: &L,
    endpoint: &str,
) -> SmsResult<Option<Task>>
where
    L: TaskEndpointLookup + Sync,
{
    let normalized_endpoint = normalize_gateway_endpoint(endpoint)?;
    resolve_task_by_normalized_endpoint(lookup, &normalized_endpoint).await
}

/// Resolve one task by endpoint and apply routability filtering.
/// 按 endpoint 解析 task，并施加可路由过滤。
pub(crate) async fn resolve_routable_task_by_endpoint<L>(
    lookup: &L,
    endpoint: &str,
) -> SmsResult<Option<Task>>
where
    L: TaskEndpointLookup + Sync,
{
    Ok(resolve_task_by_endpoint(lookup, endpoint)
        .await?
        .filter(is_routable_task))
}

async fn resolve_task_by_normalized_endpoint<L>(
    lookup: &L,
    normalized_endpoint: &str,
) -> SmsResult<Option<Task>>
where
    L: TaskEndpointLookup + Sync,
{
    let Some(task_id) = lookup
        .resolve_task_id_by_normalized_endpoint(normalized_endpoint)
        .await?
    else {
        return Ok(None);
    };
    lookup.load_task_by_id(&task_id).await
}
