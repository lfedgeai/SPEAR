//! Independent, read-only dashboard sources; failures are not empty datasets.
//! 独立的 Dashboard 只读数据源；失败不等于空数据集。

use crate::proto::sms::{
    GetInstanceOverviewRequest, ListMcpServersRequest, ListNodesRequest, ListProjectsRequest,
    ListTasksRequest, Node,
};
use crate::sms::{blob_store::ListBlobsRequest, gateway::GatewayState};
use axum::Json;
use serde::Serialize;
use serde_json::{json, Value};
use std::{fmt::Display, future::Future, time::Duration};

#[derive(Serialize)]
pub(super) struct Source<T> {
    data: Option<T>,
    error: Option<&'static str>,
}

/// Bound each source separately so one unavailable service does not erase others.
/// 各数据源独立限时，避免单个不可用服务抹掉其他结果。
async fn load<T, E: Display>(future: impl Future<Output = Result<T, E>>) -> Source<T> {
    match tokio::time::timeout(Duration::from_secs(5), future).await {
        Ok(Ok(data)) => Source {
            data: Some(data),
            error: None,
        },
        result => {
            match result {
                Ok(Err(error)) => tracing::warn!(%error, "Dashboard source unavailable"),
                Err(_) => tracing::warn!("Dashboard source timed out"),
                _ => unreachable!(),
            }
            Source {
                data: None,
                error: Some("Temporarily unavailable"),
            }
        }
    }
}

#[derive(Default, Serialize, Debug, PartialEq)]
struct NodeCounts {
    total: usize,
    online: usize,
    offline: usize,
    maintenance: usize,
    unknown: usize,
}

/// Preserve unknown states and maintenance; online also requires a valid heartbeat.
/// 保留未知状态和维护状态；在线同时要求心跳有效。
fn node_counts(nodes: &[Node], now: i64, timeout: u64) -> NodeCounts {
    let mut counts = NodeCounts {
        total: nodes.len(),
        ..Default::default()
    };
    for node in nodes {
        match node.status.to_ascii_lowercase().as_str() {
            "maintenance" => counts.maintenance += 1,
            "offline" => counts.offline += 1,
            "online" | "active" => {
                if node.last_heartbeat <= 0 || node.last_heartbeat > now {
                    counts.unknown += 1;
                } else if now.saturating_sub(node.last_heartbeat) as u64 > timeout {
                    counts.offline += 1;
                } else {
                    counts.online += 1;
                }
            }
            _ => counts.unknown += 1,
        }
    }
    counts
}

pub(super) async fn get_dashboard(state: GatewayState) -> Json<Value> {
    let now = chrono::Utc::now();
    let mut nodes = state.node_client.clone();
    let mut instances = state.execution_index_client.clone();
    let mut projects = state.project_client.clone();
    let mut tasks = state.task_client.clone();
    let mut mcp = state.mcp_registry_client.clone();
    let (nodes, instances, projects, tasks, objects, external_mcp) = tokio::join!(
        load(async {
            let response = nodes
                .list_nodes(ListNodesRequest::default())
                .await?
                .into_inner();
            if response.total_count as usize != response.nodes.len() {
                return Err(tonic::Status::data_loss("incomplete node snapshot"));
            }
            Ok(node_counts(
                &response.nodes,
                now.timestamp(),
                state.config.heartbeat_timeout,
            ))
        }),
        load(async {
            let counts = instances
                .get_instance_overview(GetInstanceOverviewRequest::default())
                .await?
                .into_inner();
            Ok::<_, tonic::Status>(json!({
                "total": counts.total, "healthy": counts.running + counts.idle,
                "running": counts.running, "idle": counts.idle, "stale": counts.stale,
                "terminating": counts.terminating, "unknown": counts.unknown,
                "stale_terminating": counts.stale_terminating,
            }))
        }),
        load(async {
            projects
                .list_projects(ListProjectsRequest {
                    limit: 1,
                    offset: 0,
                })
                .await
                .map(|response| response.into_inner().total_count)
        }),
        load(async {
            tasks
                .list_tasks(ListTasksRequest {
                    limit: 1,
                    ..Default::default()
                })
                .await
                .map(|response| response.into_inner().total_count)
        }),
        load(async {
            state
                .blob_store
                .list_blobs(ListBlobsRequest {
                    limit: Some(1),
                    ..Default::default()
                })
                .await
                .map(|page| page.total_count)
        }),
        load(async {
            mcp.list_mcp_servers(ListMcpServersRequest { since_revision: 0 })
                .await
                .map(|response| {
                    response
                        .into_inner()
                        .servers
                        .iter()
                        .filter(|server| !crate::mcp_catalog::is_builtin(&server.server_id))
                        .count()
                })
        }),
    );
    Json(json!({
        "sampled_at_ms": now.timestamp_millis(),
        "nodes": nodes, "instances": instances, "projects": projects,
        "tasks": tasks, "objects": objects,
        // Builtin metadata is available even if external discovery fails.
        // 即使外部发现失败，内建元数据也仍然可用。
        "mcp": { "builtin": crate::mcp_catalog::BUILTINS.len(), "external": external_mcp },
    }))
}

#[derive(serde::Deserialize)]
pub(super) struct TerminationsQuery {
    stale: bool,
    #[serde(default)]
    after: String,
}

/// Read one page without fetching unrelated dashboard sources. / 独立读取一页，不查询其他总览数据源。
pub(super) async fn terminations(
    mut state: GatewayState,
    axum::extract::Query(q): axum::extract::Query<TerminationsQuery>,
) -> Result<Json<Value>, axum::http::StatusCode> {
    let page = state
        .execution_index_client
        .get_instance_overview(GetInstanceOverviewRequest {
            stale_terminating: Some(q.stale),
            after_instance_id: q.after,
        })
        .await
        .map_err(|_| axum::http::StatusCode::SERVICE_UNAVAILABLE)?
        .into_inner();
    let records: Vec<_> = page
        .records
        .iter()
        .map(|r| json!({"instance_id": r.instance_id, "last_seen_ms": r.last_seen_ms}))
        .collect();
    Ok(Json(
        json!({"records": records, "next": page.next_after_instance_id}),
    ))
}

#[cfg(test)]
mod tests;
