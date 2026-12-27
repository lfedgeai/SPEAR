//! Node selection and preflight result aggregation / 节点选择与预检结果聚合。
use super::probe_node::probe_node;
use super::{
    mapping::{ai_backend_proto_from_body, Probe},
    requests::AiBackendPreflightBody,
};
use crate::proto::sms::node_service_client::NodeServiceClient;
use crate::sms::ai_admin_api::{
    AdminAiBackendPreflightNodeResponse, AdminAiBackendPreflightResponse,
};
use crate::sms::web_admin::node_rpc::resolve_node_http_target;
pub(super) async fn execute(
    mut nodes: NodeServiceClient<tonic::transport::Channel>,
    body: AiBackendPreflightBody,
) -> AdminAiBackendPreflightResponse {
    if body.node_uuids.is_empty() {
        return AdminAiBackendPreflightResponse {
            success: false,
            results: Vec::new(),
            message: Some("node_uuids is required".to_string()),
        };
    }

    if let Err(message) = ai_backend_proto_from_body(body.backend.clone(), String::new()) {
        return AdminAiBackendPreflightResponse {
            success: false,
            results: Vec::new(),
            message: Some(message),
        };
    }

    let verification_policy =
        determine_preflight_policy(body.verification_policy.as_deref(), body.node_uuids.len());
    let target_node_uuids = select_preflight_nodes(&body.node_uuids, &verification_policy);
    if target_node_uuids.is_empty() {
        return AdminAiBackendPreflightResponse {
            success: false,
            results: Vec::new(),
            message: Some("no target nodes remain after applying verification policy".to_string()),
        };
    }

    let http_client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            return AdminAiBackendPreflightResponse {
                success: false,
                results: Vec::new(),
                message: Some(error.to_string()),
            }
        }
    };

    let probe = Probe::new(body.backend, body.requested_checks);
    let mut results = Vec::new();
    let mut had_failures = false;
    for node_uuid in &target_node_uuids {
        let target = match resolve_node_http_target(&mut nodes, node_uuid).await {
            Ok(target) => target,
            Err(message) => {
                return AdminAiBackendPreflightResponse {
                    success: false,
                    results,
                    message: Some(format!("{}: {}", node_uuid, message)),
                };
            }
        };

        let node_result = match &probe {
            Ok(probe) => probe_node(&http_client, probe, &target.base_url).await,
            Err(message) => Err(message.clone()),
        };

        let result = match node_result {
            Ok(value) => value,
            Err(message) => {
                return AdminAiBackendPreflightResponse {
                    success: false,
                    results,
                    message: Some(format!("{}: {}", target.node_uuid, message)),
                };
            }
        };
        let success = result.success;
        let message = result.message.clone();
        results.push(AdminAiBackendPreflightNodeResponse {
            node_uuid: target.node_uuid.clone(),
            ..result
        });
        if !success {
            had_failures = true;
            if verification_policy == "best_effort" {
                continue;
            }
            return AdminAiBackendPreflightResponse {
                success: false,
                results,
                message: Some(format!("{}: {}", target.node_uuid, message)),
            };
        }
    }

    AdminAiBackendPreflightResponse {
        success: !had_failures || verification_policy == "best_effort",
        results,
        message: if verification_policy == "best_effort" && had_failures {
            Some(
                "preflight completed with warnings because verification_policy=best_effort"
                    .to_string(),
            )
        } else if verification_policy == "sampled_strict"
            && body.node_uuids.len() > target_node_uuids.len()
        {
            Some(format!(
                "sampled {} of {} nodes before create; full verification continues after placement reconciliation",
                target_node_uuids.len(),
                body.node_uuids.len()
            ))
        } else {
            None
        },
    }
}

fn determine_preflight_policy(policy: Option<&str>, node_count: usize) -> String {
    let normalized = policy
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase());
    match normalized.as_deref() {
        Some("single_node_strict") => "single_node_strict".to_string(),
        Some("sampled_strict") => "sampled_strict".to_string(),
        Some("strict_all_nodes") => "strict_all_nodes".to_string(),
        Some("best_effort") => "best_effort".to_string(),
        _ if node_count <= 1 => "single_node_strict".to_string(),
        _ => "sampled_strict".to_string(),
    }
}

fn select_preflight_nodes(node_uuids: &[String], verification_policy: &str) -> Vec<String> {
    let mut nodes = node_uuids
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    nodes.sort();
    nodes.dedup();
    if verification_policy == "sampled_strict" {
        nodes.truncate(3);
    }
    nodes
}

#[cfg(test)]
mod tests;
