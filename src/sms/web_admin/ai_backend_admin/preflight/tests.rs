//! Admin selection and pagination contracts / 管理端节点选择与分页契约。
use super::{determine_preflight_policy, select_preflight_nodes};

#[test]
fn preflight_selection_is_stable_across_duplicates_and_blanks() {
    let nodes = [" d", "b", " ", "c", "a", "b "].map(str::to_owned);
    for (policy, expected) in [
        (None, vec!["a", "b", "c"]),
        (Some(" BEST_EFFORT "), vec!["a", "b", "c", "d"]),
        (Some("strict_all_nodes"), vec!["a", "b", "c", "d"]),
    ] {
        assert_eq!(
            select_preflight_nodes(&nodes, &determine_preflight_policy(policy, nodes.len())),
            expected
        );
    }
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn admin_backend_page_allocation_depends_on_page_not_total() {
    use crate::{
        proto::sms::{AiBackendRecord, ListAiBackendsResponse},
        sms::ai_admin_api::AdminAiBackendListResponse,
    };
    let mut measurements = Vec::new();
    for (variant, total_count) in [("control", 1), ("stress", 1024)] {
        let page = ListAiBackendsResponse {
            backends: vec![AiBackendRecord {
                backend_id: "one".into(),
                ..Default::default()
            }],
            total_count,
            ..Default::default()
        };
        let demand = page.backends.len();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(async {
            AdminAiBackendListResponse::from(page)
        })
        .await;
        assert_eq!(result.backends.len(), 1);
        assert_eq!(result.backends[0].backend_id, "one");
        assert_eq!(result.total_count, total_count);
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({"id":"allocation-769","variant":variant,"test":"admin_backend_page_allocation_depends_on_page_not_total","demand":demand,"sizing":total_count,"metric":"bytes","observed":observed,"status":"completed"})
        );
        measurements.push(observed);
    }
    assert_eq!(measurements[0], measurements[1]);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn admin_model_view_mapping_ignores_catalog_size() {
    use crate::{
        proto::sms::ListAiModelViewsResponse, sms::ai_admin_api::AdminAiModelViewListResponse,
    };
    let mut measurements = Vec::new();
    for (variant, total_count) in [("control", 1), ("stress", 1024)] {
        let page = ListAiModelViewsResponse {
            views: vec![Default::default()],
            total_count,
        };
        let demand = page.views.len();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(async {
            AdminAiModelViewListResponse::from(page)
        })
        .await;
        assert_eq!(result.views.len(), 1);
        assert_eq!(result.total_count, total_count);
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({"id":"allocation-770","variant":variant,"test":"admin_model_view_mapping_ignores_catalog_size","demand":demand,"sizing":total_count,"metric":"bytes","observed":observed,"status":"completed"})
        );
        measurements.push(observed);
    }
    assert_eq!(measurements[0], measurements[1]);
}
