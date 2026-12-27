//! Gateway capacity and candidate selection / 网关容量与候选节点选择。
use super::*;
use crate::proto::sms::Node;

#[test]
fn unavailable_candidate_nodes_reject_admission() {
    assert!(matches!(
        rank_ready_nodes(&Task::default(), Vec::new(), &HashMap::new()),
        Err(GatewayTriggerAdmissionError::NoReadyNode)
    ));
}

// Spare capacity in the node response must not be copied when ranking it.
// 候选节点响应中多余的预留容量不应在排序时被复制。
#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn candidate_ranking_reuses_the_response_buffer() {
    for (variant, capacity) in [("control", 2), ("stress", 128)] {
        let mut nodes = Vec::with_capacity(capacity);
        nodes.extend(["b", "a"].map(|uuid| Node {
            uuid: uuid.into(),
            ..Default::default()
        }));
        let (demand, sizing, ptr) = (nodes.len(), nodes.capacity(), nodes.as_ptr());
        let task = Task::default();
        let counts = HashMap::new();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(async {
            rank_ready_nodes(&task, nodes, &counts)
        })
        .await;
        let result = result.unwrap();
        assert_eq!(result.as_ptr(), ptr);
        assert_eq!(
            [result[0].uuid.as_str(), result[1].uuid.as_str()],
            ["a", "b"]
        );
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({"id":"allocation-585","variant":variant,"test":"candidate_ranking_reuses_the_response_buffer","demand":demand,"sizing":sizing,"metric":"bytes","observed":observed,"status":"completed"})
        );
        assert_eq!(observed, 0);
    }
}

#[test]
fn admission_failures_keep_their_persisted_class() {
    use GatewayTriggerAdmissionError::*;
    for (error, class) in [
        (
            ExecutionIndex("index".into()),
            GatewayFailureClass::ExecutionIndexError,
        ),
        (
            NodeLookup("node".into()),
            GatewayFailureClass::NodeLookupError,
        ),
        (NoReadyNode, GatewayFailureClass::NoReadyNode),
        (NoIdleInstance, GatewayFailureClass::NoIdleInstance),
        (
            NoBootstrappedIdleInstance,
            GatewayFailureClass::NoBootstrappedIdleInstance,
        ),
    ] {
        assert_eq!(error.failure_class(), class);
    }
}
#[test]
fn spread_strategy_prefers_nodes_with_fewer_task_instances() {
    let task = crate::proto::sms::Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: "task-spread".to_string(),
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        desired_replicas: 2,
        ..Default::default()
    };
    let counts = HashMap::from([
        ("node-a".to_string(), 2usize),
        ("node-b".to_string(), 0usize),
    ]);

    let node_a = ready_node_sort_key(&task, "node-a", &counts);
    let node_b = ready_node_sort_key(&task, "node-b", &counts);
    assert!(node_b < node_a);
}

#[test]
fn prepare_admission_plan_sorts_candidates_using_active_instance_counts() {
    let task = crate::proto::sms::Task {
        project_id: "00000000-0000-4000-8000-000000000001".to_string(),
        task_id: "task-spread".to_string(),
        scheduling_strategy: crate::proto::sms::TaskSchedulingStrategy::Spread as i32,
        desired_replicas: 2,
        ..Default::default()
    };
    let active_counts = HashMap::from([
        ("node-a".to_string(), 2usize),
        ("node-b".to_string(), 0usize),
    ]);
    let nodes = vec![
        Node {
            uuid: "node-a".to_string(),
            ..Default::default()
        },
        Node {
            uuid: "node-b".to_string(),
            ..Default::default()
        },
    ];
    let nodes = rank_ready_nodes(&task, nodes, &active_counts).unwrap();
    assert_eq!(nodes[0].uuid, "node-b");
    assert_eq!(nodes[1].uuid, "node-a");
}

fn make_instance_summary(
    instance_id: &str,
    node_uuid: &str,
    status: i32,
    last_seen_ms: i64,
    current_execution_id: &str,
    bootstrapped: bool,
) -> InstanceSummary {
    InstanceSummary {
        instance_id: instance_id.to_string(),
        node_uuid: node_uuid.to_string(),
        status,
        last_seen_ms,
        current_execution_id: current_execution_id.to_string(),
        bootstrapped,
    }
}

#[test]
fn count_idle_instances_by_node_only_keeps_routable_idle_and_fresh_instances() {
    let config = crate::sms::config::SmsConfig::default();
    let now_ms = 1_000_000;
    let stale_ms =
        now_ms - crate::sms::query_support::instance_projection_stale_after_ms(&config) - 1;
    let instances = vec![
        make_instance_summary(
            "inst-idle-a",
            "node-a",
            crate::proto::sms::InstanceStatus::Running as i32,
            now_ms,
            "",
            true,
        ),
        make_instance_summary(
            "inst-busy-a",
            "node-a",
            crate::proto::sms::InstanceStatus::Running as i32,
            now_ms,
            "exe-1",
            true,
        ),
        make_instance_summary(
            "inst-idle-b",
            "node-b",
            crate::proto::sms::InstanceStatus::Idle as i32,
            now_ms,
            "",
            false,
        ),
        make_instance_summary(
            "inst-terminating",
            "node-c",
            crate::proto::sms::InstanceStatus::Terminating as i32,
            now_ms,
            "",
            true,
        ),
        make_instance_summary(
            "inst-stale",
            "node-d",
            crate::proto::sms::InstanceStatus::Running as i32,
            stale_ms,
            "",
            true,
        ),
    ];

    let counts = count_idle_instances_by_node(&config, &instances, now_ms);
    assert_eq!(counts.get("node-a"), Some(&1));
    assert_eq!(counts.get("node-b"), Some(&1));
    assert!(!counts.contains_key("node-c"));
    assert!(!counts.contains_key("node-d"));
}

#[test]
fn count_active_instances_by_node_keeps_busy_instances_for_spread_sorting() {
    let config = crate::sms::config::SmsConfig::default();
    let now_ms = 1_000_000;
    let instances = vec![
        make_instance_summary(
            "inst-idle-a",
            "node-a",
            crate::proto::sms::InstanceStatus::Running as i32,
            now_ms,
            "",
            false,
        ),
        make_instance_summary(
            "inst-busy-a",
            "node-a",
            crate::proto::sms::InstanceStatus::Running as i32,
            now_ms,
            "exe-1",
            true,
        ),
        make_instance_summary(
            "inst-idle-b",
            "node-b",
            crate::proto::sms::InstanceStatus::Idle as i32,
            now_ms,
            "",
            true,
        ),
    ];

    let counts = count_active_instances_by_node(&config, &instances, now_ms);
    assert_eq!(counts.get("node-a"), Some(&2));
    assert_eq!(counts.get("node-b"), Some(&1));
}

#[test]
fn count_bootstrapped_idle_instances_only_keeps_bootstrapped_idle_capacity() {
    let config = crate::sms::config::SmsConfig::default();
    let now_ms = 1_000_000;
    let instances = vec![
        make_instance_summary(
            "inst-booted-a",
            "node-a",
            crate::proto::sms::InstanceStatus::Running as i32,
            now_ms,
            "",
            true,
        ),
        make_instance_summary(
            "inst-unbooted-a",
            "node-a",
            crate::proto::sms::InstanceStatus::Running as i32,
            now_ms,
            "",
            false,
        ),
        make_instance_summary(
            "inst-busy-b",
            "node-b",
            crate::proto::sms::InstanceStatus::Running as i32,
            now_ms,
            "exe-1",
            true,
        ),
    ];

    let counts = count_bootstrapped_idle_instances_by_node(&config, &instances, now_ms);
    assert_eq!(counts.get("node-a"), Some(&1));
    assert!(!counts.contains_key("node-b"));
}
