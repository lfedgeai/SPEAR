//! Count storage depends on distinct nodes, not preallocated membership size.
//! 计数容器取决于不同节点数，而非成员总量预分配。
use super::*;
use crate::proto::sms::{Instance, InstanceStatus};
use crate::storage::MemoryKvStore;

#[tokio::test]
async fn active_count_capacity_tracks_distinct_nodes_not_instance_count() {
    let mut capacities = Vec::new();
    for (variant, count) in [("control", 1), ("stress", 101)] {
        let index = Arc::new(InstanceExecutionIndex::new(
            Arc::new(MemoryKvStore::new()),
            1000,
            60_000,
        ));
        let now = chrono::Utc::now().timestamp_millis();
        let records: Vec<_> = (0..count)
            .map(|i| Instance {
                instance_id: format!("instance-{i}"),
                task_id: "task".into(),
                node_uuid: "node".into(),
                status: InstanceStatus::Running as i32,
                created_at_ms: now,
                updated_at_ms: now,
                last_seen_ms: now,
                ..Default::default()
            })
            .collect();
        let demand = records
            .iter()
            .map(|r| &r.node_uuid)
            .collect::<std::collections::HashSet<_>>()
            .len();
        let sizing = records.len();
        for record in records {
            index.upsert_instance_record(record).await.unwrap();
        }
        let planner = PlacementPlanner::new(
            Arc::new(RwLock::new(NodeService::new())),
            Arc::new(ResourceService::new()),
            Arc::new(PlacementState::new()),
            index,
            60,
        );
        let counts = planner
            .count_active_instances_by_node("task")
            .await
            .unwrap();
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-639", "variant":variant,
                "test":"active_count_capacity_tracks_distinct_nodes_not_instance_count",
                "demand":demand, "sizing":sizing, "metric":"capacity",
                "observed":counts.capacity(), "status":"completed"
            })
        );
        assert_eq!(counts, HashMap::from([("node".into(), count)]));
        capacities.push(counts.capacity());
    }
    // HashMap::entry inserts one key in both inputs; pagination must not reserve per instance.
    // 两组输入的 HashMap::entry 都只插入一个键，分页不得按实例数量预留计数容量。
    assert_eq!(capacities[0], capacities[1]);
}

#[tokio::test]
async fn assignment_capacity_tracks_selected_nodes_not_replica_count() {
    let nodes = Arc::new(RwLock::new(NodeService::new()));
    nodes
        .write()
        .await
        .register_node(crate::proto::sms::Node {
            uuid: "node".into(),
            status: "online".into(),
            last_heartbeat: chrono::Utc::now().timestamp(),
            ..Default::default()
        })
        .await
        .unwrap();
    let planner = PlacementPlanner::new(
        nodes,
        Arc::new(ResourceService::new()),
        Arc::new(PlacementState::new()),
        Arc::new(InstanceExecutionIndex::new(
            Arc::new(MemoryKvStore::new()),
            1000,
            60_000,
        )),
        60,
    );
    let mut capacities = Vec::new();
    for (variant, replicas) in [("control", 1), ("stress", 101)] {
        let task = Task {
            task_id: "task".into(),
            desired_replicas: replicas,
            scheduling_strategy: TaskSchedulingStrategy::Spread as i32,
            ..Default::default()
        };
        let demand = planner
            .list_scored_placement_candidates()
            .await
            .unwrap()
            .len();
        let sizing = task.desired_replicas;
        let assignments = planner
            .compute_task_assignments(&task, &TaskOperationalState::default())
            .await
            .unwrap();
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-640", "variant":variant,
                "test":"assignment_capacity_tracks_selected_nodes_not_replica_count",
                "demand":demand, "sizing":sizing, "metric":"capacity",
                "observed":assignments.capacity(), "status":"completed"
            })
        );
        assert_eq!(assignments, HashMap::from([("node".into(), replicas)]));
        capacities.push(assignments.capacity());
    }
    // One selected node requires one map entry regardless of replica multiplicity.
    // 无论副本数多少，一个被选节点都只需要一个映射项。
    assert_eq!(capacities[0], capacities[1]);
}
