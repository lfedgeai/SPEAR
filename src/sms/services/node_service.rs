//! Node service implementation / 节点服务实现

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::proto::sms::Node;
use crate::sms::error::{SmsError, SmsResult};

#[derive(Debug, Clone)]
pub struct NodeOfflineMark {
    pub uuid: String,
    pub last_heartbeat: i64,
    pub age_seconds: i64,
    pub previous_status: String,
    pub node: Node,
}

/// Node service for managing cluster nodes / 管理集群节点的服务
#[derive(Debug, Clone)]
pub struct NodeService {
    /// In-memory storage for nodes / 节点的内存存储
    nodes: Arc<RwLock<HashMap<String, Node>>>,
}

/// Query options for node listing / 节点列表查询选项
#[derive(Debug, Clone, Default)]
pub struct NodeListQuery {
    pub status_filter: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub q: Option<String>,
    pub sort_by: Option<String>,
    pub sort_desc: bool,
}

/// Paged node listing result / 分页节点列表结果
#[derive(Debug, Clone, Default)]
pub struct NodeListPage {
    pub nodes: Vec<Node>,
    pub total_count: usize,
}

impl NodeService {
    /// Create a new node service / 创建新的节点服务
    pub fn new() -> Self {
        Self {
            nodes: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Register a node / 注册节点
    pub async fn register_node(&mut self, node: Node) -> SmsResult<()> {
        let mut nodes = self.nodes.write().await;
        nodes.insert(node.uuid.clone(), node);
        Ok(())
    }

    /// Get a node by UUID / 根据UUID获取节点
    pub async fn get_node(&self, uuid: &str) -> SmsResult<Option<Node>> {
        let nodes = self.nodes.read().await;
        Ok(nodes.get(uuid).cloned())
    }

    /// List all nodes / 列出所有节点
    pub async fn list_nodes(&self) -> SmsResult<Vec<Node>> {
        let nodes = self.nodes.read().await;
        Ok(nodes.values().cloned().collect())
    }

    /// List nodes with filters, sorting, and pagination / 使用过滤、排序与分页列出节点
    pub async fn list_nodes_with_query(&self, query: &NodeListQuery) -> SmsResult<NodeListPage> {
        let nodes = self.nodes.read().await;
        let mut filtered_nodes: Vec<Node> = nodes
            .values()
            .filter(|node| {
                if let Some(status_filter) = query.status_filter.as_deref() {
                    let status_filter = status_filter.trim();
                    if !status_filter.is_empty() && !node.status.eq_ignore_ascii_case(status_filter)
                    {
                        return false;
                    }
                }

                if let Some(search_query) = query.q.as_deref() {
                    if !node_matches_query(node, search_query) {
                        return false;
                    }
                }

                true
            })
            .cloned()
            .collect();

        sort_nodes(
            &mut filtered_nodes,
            query.sort_by.as_deref(),
            query.sort_desc,
        );

        let total_count = filtered_nodes.len();
        let offset = query.offset.unwrap_or(0);
        let limit = query.limit.unwrap_or(total_count.saturating_sub(offset));
        let nodes = if offset >= total_count {
            Vec::new()
        } else {
            filtered_nodes
                .into_iter()
                .skip(offset)
                .take(limit)
                .collect()
        };

        Ok(NodeListPage { nodes, total_count })
    }

    /// Update node heartbeat / 更新节点心跳
    pub async fn update_heartbeat(
        &mut self,
        uuid: &str,
        timestamp: i64,
    ) -> SmsResult<Option<Node>> {
        let mut nodes = self.nodes.write().await;
        if let Some(node) = nodes.get_mut(uuid) {
            node.last_heartbeat = timestamp;
            if node.status.to_ascii_lowercase() != "online" {
                node.status = "online".to_string();
                return Ok(Some(node.clone()));
            }
            Ok(None)
        } else {
            Err(SmsError::NotFound(format!(
                "Node with UUID {} not found",
                uuid
            )))
        }
    }

    pub async fn mark_unhealthy_nodes_offline(
        &mut self,
        timeout_seconds: u64,
    ) -> SmsResult<Vec<NodeOfflineMark>> {
        let mut nodes = self.nodes.write().await;
        let current_time = chrono::Utc::now().timestamp();
        let timeout_threshold = current_time - timeout_seconds as i64;

        let mut updated = Vec::new();
        for (uuid, node) in nodes.iter_mut() {
            if node.last_heartbeat < timeout_threshold {
                let previous_status = node.status.clone();
                if previous_status.to_ascii_lowercase() != "offline" {
                    node.status = "offline".to_string();
                }
                updated.push(NodeOfflineMark {
                    uuid: uuid.clone(),
                    last_heartbeat: node.last_heartbeat,
                    age_seconds: current_time - node.last_heartbeat,
                    previous_status,
                    node: node.clone(),
                });
            }
        }

        Ok(updated)
    }

    /// Update an existing node / 更新现有节点
    pub async fn update_node(&mut self, node: Node) -> SmsResult<()> {
        let mut nodes = self.nodes.write().await;
        if nodes.contains_key(&node.uuid) {
            nodes.insert(node.uuid.clone(), node);
            Ok(())
        } else {
            Err(SmsError::NotFound(format!(
                "Node with UUID {} not found",
                node.uuid
            )))
        }
    }

    /// Remove a node / 移除节点
    pub async fn remove_node(&mut self, uuid: &str) -> SmsResult<()> {
        let mut nodes = self.nodes.write().await;
        if nodes.remove(uuid).is_some() {
            Ok(())
        } else {
            Err(SmsError::NotFound(format!(
                "Node with UUID {} not found",
                uuid
            )))
        }
    }

    /// Get node count / 获取节点数量
    pub async fn node_count(&self) -> SmsResult<usize> {
        let nodes = self.nodes.read().await;
        Ok(nodes.len())
    }

    /// Cleanup unhealthy nodes / 清理不健康的节点
    pub async fn cleanup_unhealthy_nodes(
        &mut self,
        timeout_seconds: u64,
    ) -> SmsResult<Vec<String>> {
        let mut nodes = self.nodes.write().await;
        let current_time = chrono::Utc::now().timestamp();
        let timeout_threshold = current_time - timeout_seconds as i64;

        let mut removed_nodes = Vec::new();
        nodes.retain(|uuid, node| {
            if node.last_heartbeat < timeout_threshold {
                removed_nodes.push(uuid.clone());
                false
            } else {
                true
            }
        });

        Ok(removed_nodes)
    }
}

impl Default for NodeService {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize_search_query(query: &str) -> Option<String> {
    let trimmed = query.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_ascii_lowercase())
}

fn string_matches_query(value: &str, query: &str) -> bool {
    value.to_ascii_lowercase().contains(query)
}

fn node_matches_query(node: &Node, query: &str) -> bool {
    let Some(query) = normalize_search_query(query) else {
        return true;
    };

    string_matches_query(&node.uuid, &query)
        || string_matches_query(&node.ip_address, &query)
        || string_matches_query(&node.status, &query)
        || string_matches_query(&node.port.to_string(), &query)
        || string_matches_query(&node.http_port.to_string(), &query)
        || node.metadata.iter().any(|(key, value)| {
            string_matches_query(key, &query) || string_matches_query(value, &query)
        })
}

fn cmp_lowercase(lhs: &str, rhs: &str) -> Ordering {
    lhs.to_ascii_lowercase()
        .cmp(&rhs.to_ascii_lowercase())
        .then_with(|| lhs.cmp(rhs))
}

fn sort_nodes(nodes: &mut [Node], sort_by: Option<&str>, sort_desc: bool) {
    let normalized_sort = sort_by
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase);

    match normalized_sort.as_deref() {
        Some("ip_address") => nodes.sort_by(|lhs, rhs| {
            cmp_lowercase(&lhs.ip_address, &rhs.ip_address).then_with(|| lhs.uuid.cmp(&rhs.uuid))
        }),
        Some("status") => nodes.sort_by(|lhs, rhs| {
            cmp_lowercase(&lhs.status, &rhs.status).then_with(|| lhs.uuid.cmp(&rhs.uuid))
        }),
        Some("last_heartbeat") => nodes.sort_by(|lhs, rhs| {
            lhs.last_heartbeat
                .cmp(&rhs.last_heartbeat)
                .then_with(|| lhs.uuid.cmp(&rhs.uuid))
        }),
        Some("registered_at") => nodes.sort_by(|lhs, rhs| {
            lhs.registered_at
                .cmp(&rhs.registered_at)
                .then_with(|| lhs.uuid.cmp(&rhs.uuid))
        }),
        _ => nodes.sort_by(|lhs, rhs| lhs.uuid.cmp(&rhs.uuid)),
    }

    if sort_desc {
        nodes.reverse();
    }
}

/// Node status enumeration / 节点状态枚举
#[derive(Debug, Clone, PartialEq)]
pub enum NodeStatus {
    Online,
    Offline,
    Maintenance,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_node(
        uuid: &str,
        ip_address: &str,
        status: &str,
        registered_at: i64,
        metadata: &[(&str, &str)],
    ) -> Node {
        Node {
            uuid: uuid.to_string(),
            ip_address: ip_address.to_string(),
            port: 7000,
            http_port: 7100,
            status: status.to_string(),
            last_heartbeat: registered_at + 10,
            registered_at,
            metadata: metadata
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        }
    }

    #[tokio::test]
    async fn list_nodes_with_query_applies_filters_and_total_count() {
        let mut svc = NodeService::new();
        svc.register_node(make_node(
            "node-1",
            "10.0.0.1",
            "online",
            10,
            &[("rack", "search-a")],
        ))
        .await
        .unwrap();
        svc.register_node(make_node(
            "node-2",
            "10.0.0.2",
            "online",
            30,
            &[("rack", "search-b")],
        ))
        .await
        .unwrap();
        svc.register_node(make_node(
            "node-3",
            "10.0.0.3",
            "offline",
            20,
            &[("rack", "other")],
        ))
        .await
        .unwrap();

        let page = svc
            .list_nodes_with_query(&NodeListQuery {
                status_filter: Some("online".to_string()),
                q: Some("search".to_string()),
                sort_by: Some("registered_at".to_string()),
                sort_desc: true,
                limit: Some(1),
                offset: Some(0),
            })
            .await
            .unwrap();

        assert_eq!(page.total_count, 2);
        assert_eq!(page.nodes.len(), 1);
        assert_eq!(page.nodes[0].uuid, "node-2");
    }
}
