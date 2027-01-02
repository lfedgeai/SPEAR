//! Lock identity, cancellation and bounded storage contracts.
//! 锁身份、取消以及有界存储契约。
use super::*;

#[tokio::test]
async fn resources_share_reads_exclude_writes_and_reclaim_cancelled_waiters() {
    let coordinator = DomainLocks::default();
    let read = Requests::from([(Resource::Node("file".into()), false)]);
    let write = Requests::from([(Resource::Node("file".into()), true)]);
    let first = coordinator.acquire("project", &read).await;
    let second = coordinator.acquire("project", &read).await;
    let mut waiter = Box::pin(coordinator.acquire("project", &write));
    assert!(futures::poll!(waiter.as_mut()).is_pending());
    let other = coordinator.acquire("other", &write).await;
    drop(waiter);
    let mut successor = Box::pin(coordinator.acquire("project", &write));
    assert!(futures::poll!(successor.as_mut()).is_pending());
    drop(first);
    assert!(futures::poll!(successor.as_mut()).is_pending());
    drop(second);
    drop(successor.await);
    drop(other);
    assert!(coordinator.locks.is_empty());
}

#[tokio::test]
async fn guard_capacity_depends_on_requested_resources_not_unrelated_locks() {
    let mut capacities = Vec::new();
    for (variant, unrelated) in [("control", 16usize), ("stress", 128)] {
        let coordinator = DomainLocks::default();
        let unrelated_requests: Requests = (0..unrelated)
            .map(|index| (Resource::Node(format!("unrelated-{index}")), true))
            .collect();
        let background = coordinator.acquire("project", &unrelated_requests).await;
        let requests = Requests::from([
            (Resource::Policy, false),
            (Resource::Directory(String::new()), false),
            (Resource::Node("target".into()), true),
        ]);
        let demand = requests.len();
        let sizing = unrelated_requests.len();
        let guards = coordinator.acquire("project", &requests).await;
        let observed = guards._leases.capacity();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id": "coordinator-guard-capacity", "variant": variant,
                "test": "guard_capacity_depends_on_requested_resources_not_unrelated_locks",
                "demand": demand, "sizing": sizing, "metric": "capacity",
                "observed": observed, "status": "completed"
            })
        );
        // Vec push grows for actual guards only; no reserve uses map population.
        // Vec push 仅按实际守卫增长，不按 map 条目数量预留。
        assert!(observed >= demand && observed <= demand * 2);
        capacities.push(observed);
        drop(guards);
        drop(background);
        assert!(coordinator.locks.is_empty());
    }
    assert_eq!(capacities[0], capacities[1]);
}

#[tokio::test]
async fn cancelling_partial_acquisition_releases_every_acquired_resource() {
    let coordinator = DomainLocks::default();
    let blocked = Requests::from([(Resource::Content("last".into()), true)]);
    let blocker = coordinator.acquire("project", &blocked).await;
    let requests = Requests::from([
        (Resource::Policy, false),
        (Resource::Node("first".into()), true),
        (Resource::Content("last".into()), true),
    ]);
    let mut pending = Box::pin(coordinator.acquire("project", &requests));
    assert!(futures::poll!(pending.as_mut()).is_pending());
    drop(pending);
    assert_eq!(coordinator.locks.len(), 1);
    drop(blocker);
    assert!(coordinator.locks.is_empty());
}
