//! Internal execution stream helpers / 内部 execution 流辅助函数
//!
//! This module resolves the internal spearlet WebSocket address for an execution so
//! the endpoint gateway can proxy a user-facing session to the selected runtime.
//! / 本模块负责解析某个 execution 对应的 spearlet 内部 WebSocket 地址，供
//! endpoint gateway 将用户侧 session 代理到选中的运行实例。

use tonic::Request;

use crate::proto::sms::{GetExecutionRequest, GetNodeRequest};
use crate::sms::gateway::GatewayState;

pub(crate) async fn resolve_spearlet_ws_url(
    state: &GatewayState,
    execution_id: &str,
) -> Result<String, String> {
    let mut idx_client = state.execution_index_client.clone();
    let resp = idx_client
        .get_execution(Request::new(GetExecutionRequest {
            execution_id: execution_id.to_string(),
        }))
        .await
        .map_err(|e| format!("execution_index error: {e}"))?
        .into_inner();
    if !resp.found {
        return Err("execution not found".to_string());
    }
    let node_uuid = resp
        .execution
        .as_ref()
        .map(|e| e.node_uuid.clone())
        .unwrap_or_default();
    if node_uuid.is_empty() {
        return Err("execution missing node_uuid".to_string());
    }

    let mut node_client = state.node_client.clone();
    let node = node_client
        .get_node(Request::new(GetNodeRequest { uuid: node_uuid }))
        .await
        .map_err(|e| format!("node_service error: {e}"))?
        .into_inner();
    if !node.found {
        return Err("node not found".to_string());
    }
    let Some(n) = node.node else {
        return Err("node missing".to_string());
    };
    let node_uuid = n.uuid.clone();
    let ip = n.ip_address;
    if ip
        .parse::<std::net::IpAddr>()
        .map(|ip| ip.is_unspecified())
        .unwrap_or(true)
    {
        return Err(format!(
            "node has invalid ip_address (node_uuid={node_uuid}): {ip}"
        ));
    }
    let http_port = if n.http_port > 0 {
        n.http_port as u16
    } else {
        n.metadata
            .get("http_port")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8081)
    };
    Ok(format!(
        "ws://{}:{}/api/v1/executions/{}/streams/ws",
        ip, http_port, execution_id
    ))
}
