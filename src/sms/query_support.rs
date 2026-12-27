use std::collections::HashSet;

use crate::proto::sms::{
    execution_index_service_client::ExecutionIndexServiceClient,
    task_service_client::TaskServiceClient, GetTaskRequest, GetTaskResponse, InstanceSummary,
    ListTaskInstancesRequest,
};
use crate::sms::config::SmsConfig;

pub(crate) fn instance_projection_stale_after_ms(config: &SmsConfig) -> i64 {
    (config.heartbeat_timeout as i64)
        .saturating_mul(2_000)
        .max(1)
}

pub(crate) fn instance_is_active_and_fresh(
    config: &SmsConfig,
    status: i32,
    last_seen_ms: i64,
    now_ms: i64,
) -> bool {
    crate::sms::instance_execution_index::is_instance_active_and_fresh(
        status,
        last_seen_ms,
        now_ms,
        instance_projection_stale_after_ms(config),
    )
}

/// Check whether a `GetTask` read model actually carries a task snapshot.
/// 检查 `GetTask` 读模型里是否真的携带了 task 快照。
fn get_task_response_contains_task(resp: GetTaskResponse) -> bool {
    resp.found && resp.item.and_then(|item| item.task).is_some()
}

// Several admin/runtime paths need a complete scan across the task instance pages.
// Keep the pagination loop and token-progress guard in one place so callers focus on
// filtering/aggregation rather than reimplementing the scan loop.
// 多个管理面/运行时路径需要完整扫描 task 实例分页；这里统一维护翻页循环和 token 前进保护，
// 避免调用方重复实现并静默漏读数据。
pub(crate) async fn collect_task_instances_bounded(
    client: &mut ExecutionIndexServiceClient<tonic::transport::Channel>,
    task_id: &str,
    page_size: i32,
) -> Result<Vec<InstanceSummary>, tonic::Status> {
    let mut page_token = String::new();
    let mut out = Vec::new();
    let mut seen_page_tokens = HashSet::new();

    loop {
        let resp = client
            .list_task_instances(tonic::Request::new(ListTaskInstancesRequest {
                task_id: task_id.to_string(),
                limit: page_size,
                page_token: page_token.clone(),
            }))
            .await?
            .into_inner();

        out.extend(resp.instances);
        if resp.next_page_token.is_empty() {
            break;
        }
        if !seen_page_tokens.insert(resp.next_page_token.clone()) {
            return Err(tonic::Status::internal(format!(
                "non-progressing task instance pagination for task {}",
                task_id
            )));
        }
        page_token = resp.next_page_token;
    }

    Ok(out)
}

/// Guard task-scoped instance queries with a task lookup so orphaned instance-index rows do not
/// leak into task-centric admin/runtime views after the task metadata is already gone.
/// 先校验 task 是否仍存在，再执行 task 维度的实例查询，避免 task 元数据已删除时 orphan
/// instance 索引继续泄漏到 task 视角的管理面/运行时视图中。
pub(crate) async fn collect_existing_task_instances_bounded(
    task_client: &mut TaskServiceClient<tonic::transport::Channel>,
    instance_client: &mut ExecutionIndexServiceClient<tonic::transport::Channel>,
    task_id: &str,
    page_size: i32,
) -> Result<Vec<InstanceSummary>, tonic::Status> {
    let resp = task_client
        .get_task(tonic::Request::new(GetTaskRequest {
            task_id: task_id.to_string(),
        }))
        .await?
        .into_inner();
    if !get_task_response_contains_task(resp) {
        return Ok(Vec::new());
    }
    collect_task_instances_bounded(instance_client, task_id, page_size).await
}

/// One-page task instance query with a task-existence guard, used by paginated admin APIs so
/// orphan instance rows do not masquerade as current task replicas.
/// 带 task 存在性保护的单页 task 实例查询，供分页管理接口使用，避免 orphan instance 被误展示
/// 为当前 task 的副本。
pub(crate) async fn list_task_instances_page_if_task_exists(
    task_client: &mut TaskServiceClient<tonic::transport::Channel>,
    instance_client: &mut ExecutionIndexServiceClient<tonic::transport::Channel>,
    task_id: &str,
    limit: i32,
    page_token: &str,
) -> Result<(Vec<InstanceSummary>, String), tonic::Status> {
    let resp = task_client
        .get_task(tonic::Request::new(GetTaskRequest {
            task_id: task_id.to_string(),
        }))
        .await?
        .into_inner();
    if !get_task_response_contains_task(resp) {
        return Ok((Vec::new(), String::new()));
    }

    let resp = instance_client
        .list_task_instances(tonic::Request::new(ListTaskInstancesRequest {
            task_id: task_id.to_string(),
            limit,
            page_token: page_token.to_string(),
        }))
        .await?
        .into_inner();
    Ok((resp.instances, resp.next_page_token))
}
