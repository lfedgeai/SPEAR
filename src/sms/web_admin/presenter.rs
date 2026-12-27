use serde_json::{json, Value};

use crate::proto::sms::NodeBackendSnapshot;

/// Render one stable admin snapshot projection for node backend status.
/// 为节点 backend 状态渲染稳定的管理端快照投影视图。
pub(super) fn node_backends_snapshot_json(snapshot: Option<&NodeBackendSnapshot>) -> Value {
    let meta = snapshot.map(|s| {
        json!({
            "revision": s.revision,
            "reported_at_ms": s.reported_at_ms,
        })
    });
    let backends = snapshot
        .map(|s| {
            s.backends
                .iter()
                .filter_map(|b| {
                    b.spec.as_ref().map(|spec| {
                        json!({
                            "name": spec.name,
                            "api_profile": spec.api_profile,
                            "operations": spec.operations,
                            "features": spec.features,
                            "transports": spec.transports,
                            "weight": spec.weight,
                            "priority": spec.priority,
                            "base_url": spec.base_url,
                            "status": b.status,
                            "status_reason": b.status_reason,
                            "provider_name": spec.provider_name,
                            "model": spec.model,
                            "hosting": spec.hosting,
                        })
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "backends": backends,
        "snapshot": meta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{BackendInfo, BackendSpec, BackendStatus, NodeBackendSnapshot};

    #[test]
    fn snapshot_projection_uses_provider_name_and_api_profile_fields() {
        let value = node_backends_snapshot_json(Some(&NodeBackendSnapshot {
            node_uuid: "node-1".to_string(),
            revision: 7,
            reported_at_ms: 11,
            backends: vec![BackendInfo {
                spec: Some(BackendSpec {
                    name: "backend-backend-1".to_string(),
                    api_profile: "chat_http".to_string(),
                    operations: vec!["chat_completions".to_string()],
                    features: vec![],
                    transports: vec!["http".to_string()],
                    weight: 100,
                    priority: 0,
                    base_url: "https://api.example.com/v1".to_string(),
                    provider_name: "openai".to_string(),
                    model: "gpt-4.1".to_string(),
                    hosting: 0,
                    credential_ref: String::new(),
                    origin: 0,
                    deployment_id: String::new(),
                }),
                status: BackendStatus::Available as i32,
                status_reason: "ready".to_string(),
            }],
        }));

        let backend = &value["backends"][0];
        assert_eq!(backend["provider_name"], "openai");
        assert_eq!(backend["api_profile"], "chat_http");
        assert!(backend.get("provider").is_none());
        assert!(backend.get("kind").is_none());
    }
}
