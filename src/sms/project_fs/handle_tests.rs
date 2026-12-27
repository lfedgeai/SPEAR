//! Explicit close, quota and snapshot contracts / 显式关闭、配额与快照契约。
use super::{handles::HandleBody, test_support::Fixture};
use crate::storage::kv::MemoryKvStore;
use std::sync::{atomic::Ordering, Arc};
use tonic::Code;

#[tokio::test]
async fn project_fs_close_publishes_once_and_append_counts_existing_bytes() {
    let f = Fixture::new().await;
    let fd = f.fs.open(&f.admin, "/notes", "create", None).await.unwrap();
    f.fs.write(&f.admin, &fd.handle_id, 0, b"a\0b\n")
        .await
        .unwrap();
    assert_eq!(
        f.fs.stat(&f.admin, "/notes").await.unwrap_err().code(),
        Code::NotFound
    );
    assert!(f
        .fs
        .content
        .keys(&f.admin.project)
        .await
        .unwrap()
        .is_empty());
    let published = f.fs.close(&f.admin, &fd.handle_id).await.unwrap();
    assert_eq!(published.size, 4);
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id).await.unwrap(),
        published
    );
    assert_eq!(f.bytes("/notes").await, b"a\0b\n");
    let append =
        f.fs.open(&f.admin, "/notes", "append", Some(1))
            .await
            .unwrap();
    assert_eq!(append.offset, 4);
    assert_eq!(f.fs.handles.budget.used.load(Ordering::Acquire), 4);
    let suffix = b"123456789012";
    assert_eq!(
        f.fs.write(&f.admin, &append.handle_id, 4, suffix)
            .await
            .unwrap(),
        16
    );
    assert_eq!(
        f.fs.write(&f.admin, &append.handle_id, 4, suffix)
            .await
            .unwrap(),
        16
    );
    assert_eq!(
        f.fs.write(&f.admin, &append.handle_id, 16, b"x")
            .await
            .unwrap_err()
            .message(),
        "EFBIG"
    );
    assert_eq!(f.bytes("/notes").await, b"a\0b\n");
    let published = f.fs.close(&f.admin, &append.handle_id).await.unwrap();
    assert_eq!(published.content_revision, 2);
    assert_eq!(
        f.fs.close(&f.admin, &append.handle_id).await.unwrap(),
        published
    );
    assert_eq!(f.bytes("/notes").await, b"a\0b\n123456789012");
    assert_eq!(f.fs.handles.budget.used.load(Ordering::Acquire), 0);
}

#[tokio::test]
async fn project_fs_buffer_allocation_follows_bytes_not_configured_maximum() {
    // Same payload, unrelated quota grows 64x; no eager max-size allocation / 相同数据，配额扩大 64 倍，不得按上限预分配。
    let payload = b"1234567890abcdef";
    for (variant, limit) in [("control", 16), ("stress", 1024)] {
        let f = Fixture::with_kv(Arc::new(MemoryKvStore::new()), limit, 2048).await;
        let fd = f.fs.open(&f.admin, "/bytes", "create", None).await.unwrap();
        f.fs.write(&f.admin, &fd.handle_id, 0, payload)
            .await
            .unwrap();
        let handle = f.fs.handles.get(&f.admin, &fd.handle_id).unwrap();
        let mut state = handle.state.lock().await;
        let HandleBody::Write { buffer, .. } = &mut state.body else {
            panic!("write handle")
        };
        let capacity = buffer.bytes.capacity();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":"project-fs-buffer", "variant":variant,
                "test":"project_fs_buffer_allocation_follows_bytes_not_configured_maximum",
                "demand":payload.len(), "sizing":limit, "metric":"capacity", "observed":capacity, "status":"completed"
            })
        );
        // Vec::try_reserve_exact requests demand, with at most a small allocator size class / 精确预留按需求，允许一个小分配等级的舍入。
        assert!((payload.len()..=32).contains(&capacity));
        let pointer = buffer.bytes.as_ptr();
        let frozen = buffer.freeze();
        assert_eq!(pointer, frozen.as_ptr());
        assert_eq!(frozen.as_ref(), payload);
        drop(state);
        f.fs.abort(&f.admin, &fd.handle_id).await.unwrap();
        assert_eq!(f.fs.handles.budget.used.load(Ordering::Acquire), 0);
    }
}

#[tokio::test]
async fn project_fs_aggregate_quota_and_failed_writes_are_atomic() {
    let f = Fixture::new().await;
    let a = f.fs.open(&f.admin, "/a", "create", None).await.unwrap();
    let b = f.fs.open(&f.admin, "/b", "create", None).await.unwrap();
    let (a_result, b_result) = tokio::join!(
        f.fs.write(&f.admin, &a.handle_id, 0, b"1234567890123456"),
        f.fs.write(&f.admin, &b.handle_id, 0, b"1234567890123456")
    );
    assert_eq!(
        usize::from(a_result.is_ok()) + usize::from(b_result.is_ok()),
        1
    );
    let rejected = if a_result.is_err() { &a } else { &b };
    let accepted = if a_result.is_ok() { &a } else { &b };
    assert_eq!(
        a_result.err().or(b_result.err()).unwrap().code(),
        Code::ResourceExhausted
    );
    assert_eq!(
        f.fs.write(&f.admin, &rejected.handle_id, 0, b"abcdefgh")
            .await
            .unwrap(),
        8
    );
    assert_eq!(f.fs.handles.budget.used.load(Ordering::Acquire), 24);
    assert_eq!(
        f.fs.write(&f.admin, &rejected.handle_id, u64::MAX, b"x")
            .await
            .unwrap_err()
            .message(),
        "EFBIG"
    );
    assert_eq!(
        f.fs.write(&f.admin, &rejected.handle_id, 1, b"changed")
            .await
            .unwrap_err()
            .code(),
        Code::Aborted
    );
    f.fs.abort(&f.admin, &accepted.handle_id).await.unwrap();
    assert_eq!(f.fs.handles.budget.used.load(Ordering::Acquire), 8);
    f.fs.close(&f.admin, &rejected.handle_id).await.unwrap();
    assert_eq!(f.bytes(&rejected.entry.path).await, b"abcdefgh");
    assert_eq!(f.fs.handles.budget.used.load(Ordering::Acquire), 0);
}

#[tokio::test]
async fn project_fs_concurrent_close_conflicts_and_read_snapshot_survives_gc() {
    let f = Fixture::new().await;
    f.create("/notes", b"old\n").await;
    let read = f.fs.open(&f.admin, "/notes", "read", None).await.unwrap();
    let first =
        f.fs.open(&f.admin, "/notes", "replace", Some(1))
            .await
            .unwrap();
    let second =
        f.fs.open(&f.admin, "/notes", "append", Some(1))
            .await
            .unwrap();
    f.fs.write(&f.admin, &first.handle_id, 0, b"new\n")
        .await
        .unwrap();
    f.fs.write(&f.admin, &second.handle_id, 4, b"tail\n")
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        f.fs.close(&f.admin, &first.handle_id),
        f.fs.close(&f.admin, &second.handle_id)
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(a.err().or(b.err()).unwrap().code(), Code::Aborted);
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 0);
    assert_eq!(
        f.fs.read(&f.admin, &read.handle_id, 0, 99)
            .await
            .unwrap()
            .as_ref(),
        b"old\n"
    );
    assert_eq!(
        f.fs.read(&f.admin, &read.handle_id, u64::MAX, 1)
            .await
            .unwrap()
            .as_ref(),
        b""
    );
    f.abort_owner(&f.admin).await;
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 2);
    assert_eq!(f.fs.content.keys(&f.admin.project).await.unwrap().len(), 1);
}

#[tokio::test]
async fn project_fs_expiry_and_owner_cleanup_never_publish() {
    let f = Fixture::new().await;
    let fd =
        f.fs.open(&f.admin, "/abandoned", "create", None)
            .await
            .unwrap();
    f.fs.write(&f.admin, &fd.handle_id, 0, b"secret")
        .await
        .unwrap();
    let mut forged = f.admin.clone();
    forged.owner = "another-execution".into();
    assert_eq!(
        f.fs.close(&forged, &fd.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    let handle = f.fs.handles.get(&f.admin, &fd.handle_id).unwrap();
    handle.state.lock().await.expires = tokio::time::Instant::now();
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    f.fs.expire_handles().await;
    assert_eq!(f.fs.handles.budget.used.load(Ordering::Acquire), 0);
    assert!(f.fs.handles.all().is_empty());
    assert!(f
        .fs
        .content
        .keys(&f.admin.project)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        f.fs.stat(&f.admin, "/abandoned").await.unwrap_err().code(),
        Code::NotFound
    );
    let fd =
        f.fs.open(&f.admin, "/cancel", "create", None)
            .await
            .unwrap();
    let (abort, close) = tokio::join!(biased; f.fs.abort(&f.admin, &fd.handle_id), f.fs.close(&f.admin, &fd.handle_id));
    abort.unwrap();
    assert_eq!(close.unwrap_err().code(), Code::NotFound);
    f.fs.ensure_empty(&f.admin.project).await.unwrap();
}

#[tokio::test]
async fn project_fs_handle_count_and_close_retention_are_bounded() {
    let f = Fixture::new().await;
    for index in 0..f.config.max_handles {
        f.fs.open(&f.admin, &format!("/f{index}"), "create", None)
            .await
            .unwrap();
    }
    assert_eq!(
        f.fs.open(&f.admin, "/extra", "create", None)
            .await
            .unwrap_err()
            .code(),
        Code::ResourceExhausted
    );
    f.abort_owner(&f.admin).await;
    let fd = f.fs.open(&f.admin, "/empty", "create", None).await.unwrap();
    let info = f.fs.close(&f.admin, &fd.handle_id).await.unwrap();
    assert_eq!(info.size, 0);
    let handle = f.fs.handles.get(&f.admin, &fd.handle_id).unwrap();
    handle.state.lock().await.expires = tokio::time::Instant::now();
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    f.fs.expire_handles().await;
    assert!(f.fs.handles.all().is_empty());
    assert_eq!(f.bytes("/empty").await, b"");
}
