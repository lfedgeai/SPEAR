//! Connection ownership and cleanup / 连接归属与清理。
use super::*;
use tokio::sync::mpsc::unbounded_channel;

#[test]
fn dropping_open_session_preserves_normal_and_failed_close_details() {
    use crate::sms::session_trigger_store::{
        GatewayFailureClass, GatewaySessionStatus, SessionTriggerStore,
    };
    let store = SessionTriggerStore::default();
    let task = Task {
        task_id: "task".into(),
        ..Default::default()
    };
    for failed in [false, true] {
        let mut session = OpenSession::new(&store, &task, "endpoint");
        let id = session.id().to_owned();
        assert_eq!(
            store.get_session(&id).unwrap().status,
            GatewaySessionStatus::Open
        );
        if failed {
            session.upstream_unavailable();
        }
        drop(session);
        let closed = store.get_session(&id).unwrap();
        assert_eq!(closed.status, GatewaySessionStatus::Closed);
        assert_eq!(
            closed.failure_class,
            failed.then_some(GatewayFailureClass::UpstreamUnavailable)
        );
        assert_eq!(closed.close_code, if failed { 1013 } else { 0 });
        assert_eq!(
            closed.close_reason,
            if failed { "upstream unavailable" } else { "" }
        );
    }
}

#[tokio::test]
async fn session_upstream_tracks_active_streams_and_health() {
    let registry = ExecutionStreamRegistry::new();
    let (tx, mut rx) = unbounded_channel();
    let mut binding = SessionBinding::reserve(&registry, "one", tx.clone()).unwrap();
    assert!(SessionBinding::reserve(&registry, "one", tx.clone()).is_err());
    let other = SessionBinding::reserve(&registry, "two", tx.clone()).unwrap();
    drop(tx);
    assert!(binding.admit_stream(1, 2));
    assert!(binding.admit_stream(2, 2));
    assert!(binding.admit_stream(1, 2));
    assert!(!binding.admit_stream(3, 2));
    assert!(binding.end_stream(2));
    assert!(binding.admit_stream(3, 2));
    assert_eq!(
        binding.forward(b"").await.unwrap_err(),
        "upstream not ready"
    );
    assert_eq!(
        binding.forward(b"").await.unwrap_err(),
        "session upstream execution is unhealthy"
    );
    let cancel = binding.hub.cancel.clone();
    drop(binding);
    assert!(cancel.is_cancelled());
    assert!(!registry.hubs.contains_key("one"));
    assert!(registry.hubs.contains_key("two"));
    drop(other);
    assert!(rx.recv().await.is_none());
}

#[tokio::test]
async fn cancelled_startup_releases_only_its_reservation() {
    let registry = ExecutionStreamRegistry::new();
    let (tx, mut rx) = unbounded_channel();
    let (ready, started) = tokio::sync::oneshot::channel();
    let worker = tokio::spawn({
        let registry = registry.clone();
        async move {
            let _binding = SessionBinding::reserve(&registry, "pending", tx).unwrap();
            ready.send(()).unwrap();
            std::future::pending::<()>().await;
        }
    });
    started.await.unwrap();
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    assert!(registry.hubs.is_empty());
    assert!(rx.recv().await.is_none());
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn binding_allocation_follows_execution_id_length_not_capacity() {
    let mut bytes = Vec::new();
    for (variant, reserve) in [("control", 8), ("stress", 512)] {
        let registry = ExecutionStreamRegistry::new();
        let mut id = String::with_capacity(reserve);
        id.push_str("reserved");
        let (tx, _rx) = unbounded_channel();
        let (result, observed) = crate::storage::kv::allocation_tests::measure(async {
            SessionBinding::reserve(&registry, &id, tx)
        })
        .await;
        let binding = result.unwrap();
        assert_eq!(binding.execution_id(), "reserved");
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({"id":"allocation-565","variant":variant,"test":"binding_allocation_follows_execution_id_length_not_capacity","demand":id.len(),"sizing":id.capacity(),"metric":"bytes","observed":observed,"status":"completed"})
        );
        bytes.push(observed);
    }
    assert!(bytes[0] > 0);
    assert_eq!(bytes[0], bytes[1]);
}
