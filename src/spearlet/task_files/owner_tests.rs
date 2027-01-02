//! Retained execution identities are bounded, isolated and never evicted while live.
//! 保留的执行身份有界、相互隔离，存活期间绝不被驱逐。
use super::*;
use crate::spearlet::{config::SpearletConfig, task_files::TaskFilesClient};
use tonic::Code;

#[tokio::test]
async fn owner_registry_capacity_tracks_identities_not_handle_limit() {
    let mut capacities = Vec::new();
    for (variant, limit) in [("control", 4), ("stress", 4096)] {
        let config = SpearletConfig::default();
        let identities = [("task", "owner")];
        let runtime = Arc::new(ProjectFilesRuntime::new(8, limit));
        let client = TaskFilesClient::new(
            Some(&config),
            Some(identities[0].0),
            Some(identities[0].1),
            runtime.clone(),
        )
        .unwrap();
        let capacity = runtime.owners.lock().capacity();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-215", "variant":variant,
                "test":"owner_registry_capacity_tracks_identities_not_handle_limit",
                "demand":identities.len(), "sizing":limit, "metric":"capacity",
                "observed":capacity, "status":"completed"
            })
        );
        assert_eq!(runtime.owners.lock().len(), identities.len());
        capacities.push(capacity);
        drop(client);
    }
    assert_eq!(capacities[0], capacities[1]);
}

#[test]
fn owners_survive_short_clients_and_expire_only_without_external_references() {
    let runtime = ProjectFilesRuntime::new(8, 2);
    let owner = runtime.execution("endpoint", "task", "owner").unwrap();
    owner.projects.lock().insert("project".into());
    owner.cancel.cancel();
    let weak = Arc::downgrade(&owner);
    drop(owner);
    runtime.sweep(Instant::now());
    let reopened = runtime.execution("endpoint", "task", "owner").unwrap();
    assert!(Arc::ptr_eq(&weak.upgrade().unwrap(), &reopened));
    assert!(reopened.cancel.is_cancelled());
    assert_eq!(
        *reopened.projects.lock(),
        BTreeSet::from(["project".into()])
    );
    assert_eq!(
        runtime.admit(&reopened).unwrap_err().code(),
        Code::Cancelled
    );
    let future = Instant::now() + MAX_LIFETIME;
    runtime.sweep(future);
    assert!(weak.upgrade().is_some());
    drop(reopened);
    runtime.sweep(future);
    assert!(weak.upgrade().is_none());
    assert!(runtime.owners.lock().is_empty());
}

#[test]
fn owner_capacity_never_evicts_retained_fences_and_is_reusable_after_expiry() {
    let runtime = ProjectFilesRuntime::new(8, 2);
    let first = runtime.execution("endpoint", "task", "0").unwrap();
    first.cancel.cancel();
    for index in 1..MAX_OWNERS {
        runtime
            .execution("endpoint", "task", &index.to_string())
            .unwrap()
            .cancel
            .cancel();
    }
    assert_eq!(runtime.owners.lock().len(), MAX_OWNERS);
    assert_eq!(
        runtime
            .execution("endpoint", "task", "new")
            .unwrap_err()
            .code(),
        Code::ResourceExhausted
    );
    let same = runtime.execution("endpoint", "task", "0").unwrap();
    assert!(Arc::ptr_eq(&first, &same));
    assert!(same.cancel.is_cancelled());
    runtime.sweep(Instant::now() + MAX_LIFETIME);
    assert_eq!(runtime.owners.lock().len(), 1);
    let independent = runtime.execution("endpoint", "task", "new").unwrap();
    assert!(!independent.cancel.is_cancelled());
}

#[test]
fn unused_owner_records_do_not_consume_the_retention_window() {
    let runtime = ProjectFilesRuntime::new(8, 2);
    let owner = runtime.execution("endpoint", "task", "unused").unwrap();
    let weak = Arc::downgrade(&owner);
    drop(owner);
    runtime.sweep(Instant::now());
    assert!(weak.upgrade().is_none());
    assert!(runtime.owners.lock().is_empty());
}

#[test]
fn owner_keys_include_endpoint_task_and_execution() {
    let runtime = ProjectFilesRuntime::new(8, 4);
    let first = runtime.execution("endpoint", "task", "owner").unwrap();
    first.cancel.cancel();
    for (endpoint, task, owner) in [
        ("other", "task", "owner"),
        ("endpoint", "other", "owner"),
        ("endpoint", "task", "other"),
    ] {
        let independent = runtime.execution(endpoint, task, owner).unwrap();
        assert!(!independent.cancel.is_cancelled());
        assert!(independent.projects.lock().is_empty());
        assert!(!Arc::ptr_eq(&first, &independent));
    }
}
