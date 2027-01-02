//! Deterministic age/admission tests and an actual periodic worker lifecycle.
//! 确定性的寿命/准入测试及真实周期任务生命周期验证。
use super::*;
use crate::proto::sms::fs_identity;
use tonic::Code;

fn staged(
    runtime: &ProjectFilesRuntime,
    owner: Arc<ExecutionFileOwner>,
    id: &str,
    age: Duration,
) -> Arc<LocalWriteSession> {
    let mut admission = runtime.admit(&owner).unwrap();
    admission.created -= age;
    Arc::new(LocalWriteSession::new(
        FsWriteHandle {
            identity: Some(FsIdentity {
                principal: Some(fs_identity::Principal::TaskId("task".into())),
                owner: "owner".into(),
            }),
            project_id: "project".into(),
            write_id: id.into(),
        },
        "endpoint".into(),
        Buffer::new(runtime.budget.clone(), 8),
        admission,
        owner,
    ))
}

#[test]
fn owner_admission_leaves_room_for_independent_executions() {
    let runtime = ProjectFilesRuntime::new(64, 64);
    let owner = runtime.execution("endpoint", "task", "owner").unwrap();
    let same = runtime.execution("endpoint", "task", "owner").unwrap();
    assert!(Arc::ptr_eq(&owner, &same));
    let slots: Vec<_> = (0..OWNER_HANDLES)
        .map(|_| runtime.admit(&owner).unwrap())
        .collect();
    assert_eq!(
        runtime.admit(&same).unwrap_err().code(),
        Code::ResourceExhausted
    );
    let other = runtime.execution("endpoint", "task", "other").unwrap();
    let independent = runtime.admit(&other).unwrap();
    drop(slots);
    assert!(runtime.admit(&owner).is_ok());
    drop(independent);

    // Failed global admission returns the owner permit immediately.
    // 全局准入失败时立即归还 owner 名额。
    let runtime = ProjectFilesRuntime::new(8, 1);
    let a = runtime.execution("endpoint", "task", "a").unwrap();
    let b = runtime.execution("endpoint", "task", "b").unwrap();
    let slot = runtime.admit(&a).unwrap();
    assert!(runtime.admit(&b).is_err());
    drop(slot);
    assert!(runtime.admit(&b).is_ok());
    b.cancel.cancel();
    assert_eq!(runtime.admit(&b).unwrap_err().code(), Code::Cancelled);
}

#[test]
fn sweep_expires_idle_and_absolute_age_without_releasing_live_body_bytes() {
    let runtime = ProjectFilesRuntime::new(16, 4);
    let owner = runtime.execution("endpoint", "task", "owner").unwrap();
    let idle = staged(&runtime, owner.clone(), "idle", Duration::ZERO);
    let aged = staged(&runtime, owner.clone(), "aged", MAX_LIFETIME);
    let active = staged(&runtime, owner.clone(), "active", Duration::ZERO);
    runtime.insert(idle.clone()).unwrap();
    // Absolute age is enforced even before a pending open can register.
    // 即使尚未注册的打开请求，也不能超过绝对寿命。
    assert_eq!(
        runtime.insert(aged).unwrap_err().code(),
        Code::FailedPrecondition
    );
    let aged = staged(
        &runtime,
        owner,
        "aged",
        MAX_LIFETIME - Duration::from_secs(1),
    );
    runtime.insert(aged.clone()).unwrap();
    runtime.insert(active.clone()).unwrap();
    *idle.touched.lock() = Instant::now() - IDLE_LIMIT;
    if let LocalWriteState::Open(buffer) = &mut *idle.state.lock() {
        buffer.write(0, b"data").unwrap();
    }
    let bytes = idle.freeze().unwrap().bytes.clone();
    runtime.sweep(Instant::now() + Duration::from_secs(1));
    assert!(idle.cancel.is_cancelled());
    assert!(aged.cancel.is_cancelled());
    assert!(!active.cancel.is_cancelled());
    assert_eq!(runtime.entries.lock().len(), 1);
    assert_eq!(runtime.used_bytes(), 4);
    assert_eq!(bytes.as_ref(), b"data");
    drop(bytes);
    assert_eq!(runtime.used_bytes(), 0);
    assert_eq!(runtime.slots.available_permits(), 1);
    drop(idle);
    drop(aged);
    assert_eq!(runtime.slots.available_permits(), 3);
}

#[tokio::test]
async fn periodic_sweep_reclaims_without_requests_and_stops_with_runtime() {
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let owner = runtime.execution("endpoint", "task", "owner").unwrap();
    let write = staged(&runtime, owner, "idle", Duration::ZERO);
    runtime.insert(write.clone()).unwrap();
    *write.touched.lock() = Instant::now() - IDLE_LIMIT;
    let worker = runtime
        .start_with_interval(Duration::from_millis(1))
        .unwrap();
    assert!(runtime
        .start_with_interval(Duration::from_millis(1))
        .is_none());
    tokio::time::timeout(Duration::from_secs(2), write.cancel.cancelled())
        .await
        .unwrap();
    assert!(runtime.entries.lock().is_empty());
    let weak = Arc::downgrade(&runtime);
    drop(runtime);
    tokio::time::timeout(Duration::from_secs(2), worker)
        .await
        .unwrap()
        .unwrap();
    assert!(weak.upgrade().is_none());
}

/// A cancellation record survives sweeps, rejects I/O and remains identity-scoped.
/// 取消记录在回收扫描后仍保留、拒绝 I/O，并遵守身份隔离。
#[test]
fn pending_abort_survives_sweep_and_holds_bounded_admission() {
    let runtime = ProjectFilesRuntime::new(8, 1);
    let owner = runtime.execution("endpoint", "task", "owner").unwrap();
    let write = staged(&runtime, owner.clone(), "pending", Duration::ZERO);
    let identity = write.handle.identity.clone().unwrap();
    runtime.insert(write.clone()).unwrap();
    if let LocalWriteState::Open(buffer) = &mut *write.state.lock() {
        buffer.write(0, b"data").unwrap();
    }
    let bytes = write.freeze().unwrap().bytes.clone();
    drop(write);
    drop(runtime.cancel(&identity, "endpoint", "pending").unwrap());
    runtime.sweep(Instant::now());
    assert_eq!(
        runtime
            .get(&identity, "endpoint", "pending")
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    assert_eq!(
        runtime.admit(&owner).unwrap_err().code(),
        Code::ResourceExhausted
    );
    assert_eq!(runtime.used_bytes(), 4);
    assert_eq!(bytes.as_ref(), b"data");
    drop(bytes);
    assert_eq!(runtime.used_bytes(), 0);
    for (principal, execution, endpoint) in [
        ("task", "other", "endpoint"),
        ("other", "owner", "endpoint"),
        ("task", "owner", "other"),
    ] {
        let other = FsIdentity {
            principal: Some(fs_identity::Principal::TaskId(principal.into())),
            owner: execution.into(),
        };
        assert_eq!(
            runtime
                .cancel(&other, endpoint, "pending")
                .unwrap_err()
                .code(),
            Code::NotFound
        );
    }
    drop(runtime.cancel(&identity, "endpoint", "pending").unwrap());
    assert_eq!(runtime.entries.lock().len(), 1);
    *runtime.entries.lock()["pending"].touched.lock() = Instant::now() - IDLE_LIMIT;
    runtime.sweep(Instant::now());
    assert!(runtime.entries.lock().is_empty());
    assert_eq!(runtime.slots.available_permits(), 1);
    assert_eq!(owner.slots.available_permits(), 1);
}

/// Retrying cancellation cannot extend absolute lifetime or disguise lazy expiry.
/// 重试取消不能延长绝对寿命，也不能掩盖惰性过期检查。
#[test]
fn pending_abort_absolute_and_lookup_expiry_release_admission() {
    for absolute in [false, true] {
        let runtime = ProjectFilesRuntime::new(8, 1);
        let owner = runtime.execution("endpoint", "task", "owner").unwrap();
        let age = if absolute {
            MAX_LIFETIME - Duration::from_secs(1)
        } else {
            Duration::ZERO
        };
        let write = staged(&runtime, owner.clone(), "pending", age);
        let identity = write.handle.identity.clone().unwrap();
        runtime.insert(write).unwrap();
        drop(runtime.cancel(&identity, "endpoint", "pending").unwrap());
        if absolute {
            runtime.sweep(Instant::now() + Duration::from_secs(1));
        } else {
            *runtime.entries.lock()["pending"].touched.lock() = Instant::now() - IDLE_LIMIT;
            assert_eq!(
                runtime
                    .cancel(&identity, "endpoint", "pending")
                    .unwrap_err()
                    .code(),
                Code::FailedPrecondition
            );
        }
        assert!(runtime.entries.lock().is_empty());
        assert_eq!(runtime.slots.available_permits(), 1);
        assert_eq!(owner.slots.available_permits(), 1);
    }
}

/// Handle quotas are rejection bounds, not owner-map reservation sizes.
/// 句柄配额是拒绝上限，不是 owner 映射的预分配大小。
#[tokio::test]
async fn client_owner_capacity_depends_on_identity_not_handle_quota() {
    use crate::spearlet::{config::SpearletConfig, task_files::TaskFilesClient};
    for (variant, max_handles) in [("control", 1), ("stress", 64)] {
        let config = SpearletConfig::default();
        let runtime = Arc::new(ProjectFilesRuntime::new(8, max_handles));
        let identities = [("task", "owner")];
        let demand = identities.len();
        let sizing = max_handles;
        let clients: Vec<_> = identities
            .into_iter()
            .map(|(task, owner)| {
                TaskFilesClient::new(Some(&config), Some(task), Some(owner), runtime.clone())
                    .unwrap()
            })
            .collect();
        let capacity = runtime.owners.lock().capacity();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-230", "variant":variant,
                "test":format!("client_owner_capacity_depends_on_identity_not_handle_quota/{variant}"),
                "demand":demand, "sizing":sizing, "metric":"capacity",
                "observed":capacity, "status":"completed"
            })
        );
        // HashMap::new followed by one insertion uses its minimum three-entry table.
        // HashMap::new 插入一个元素后使用最小的三元素表。
        assert_eq!(runtime.owners.lock().len(), demand);
        assert!(capacity <= 3);
        drop(clients);
    }
}
