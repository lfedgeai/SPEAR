//! Explicit close, quota and snapshot contracts / 显式关闭、配额与快照契约。
//! Read contracts run by default; writer contracts require the direct-upload lane.
//! 读取契约默认运行；写入契约要求启用直传测试通道。
use super::test_support::Fixture;
#[cfg(feature = "sms-rustfs")]
use crate::storage::kv::MemoryKvStore;
#[cfg(feature = "sms-rustfs")]
use std::sync::Arc;
#[cfg(feature = "sms-rustfs")]
use tonic::Code;

#[tokio::test]
async fn project_fs_read_close_never_allocates_file_bytes_or_publishes() {
    let f = Fixture::new().await;
    let original = f.create("/read", b"snapshot").await;
    let reader =
        f.fs.sms
            .open(&f.admin, "/read", "read", None)
            .await
            .unwrap();
    assert_eq!(
        f.fs.sms
            .close_read(&f.admin, &reader.handle_id)
            .await
            .unwrap(),
        original
    );
    assert_eq!(
        f.fs.sms
            .close_read(&f.admin, &reader.handle_id)
            .await
            .unwrap(),
        original
    );
    assert_eq!(f.fs.runtime.used_bytes(), 0);
    assert_eq!(f.fs.stat(&f.admin, "/read").await.unwrap(), original);
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"read-close-snapshot", "status":"not_applicable",
            "source":"src/sms/project_fs/reads.rs:ProjectFileSystem::close_read",
            "reason":"The publishing close and its Buffer::freeze/content.put allocation path were deleted. CloseRead clones only the pre-existing bounded FileInfo snapshot, independent of file size or configured capacity."
        })
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-43", "status":"not_applicable",
            "source":"src/sms/project_fs/handles.rs:HandleRegistry::new; HandleBody",
            "reason":"SMS Buffer, Budget and Write variant are deleted. The unchanged empty HashMap grows only for admitted read snapshots; neither content size nor write capacity sizes this registry."
        })
    );
}

#[cfg(feature = "sms-rustfs")]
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
    assert_eq!(f.fs.runtime.used_bytes(), 4);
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
    assert_eq!(f.fs.runtime.used_bytes(), 0);
}

#[cfg(feature = "sms-rustfs")]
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
        let (capacity, same_allocation, frozen) = f.fs.runtime.freeze_observation(&fd.handle_id);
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
        assert!(same_allocation);
        assert_eq!(frozen.as_ref(), payload);
        drop(frozen);
        f.fs.abort(&f.admin, &fd.handle_id).await.unwrap();
        assert_eq!(f.fs.runtime.used_bytes(), 0);
    }
}

#[cfg(feature = "sms-rustfs")]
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
    assert_eq!(f.fs.runtime.used_bytes(), 24);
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
    assert_eq!(f.fs.runtime.used_bytes(), 8);
    f.fs.close(&f.admin, &rejected.handle_id).await.unwrap();
    assert_eq!(f.bytes(&rejected.entry.path).await, b"abcdefgh");
    assert_eq!(f.fs.runtime.used_bytes(), 0);
}

#[cfg(feature = "sms-rustfs")]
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
    // Terminal conflict releases the losing upload; the read still pins its base.
    // 终态冲突释放失败上传，读句柄仍固定基础内容。
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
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
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
    assert_eq!(f.fs.content.keys(&f.admin.project).await.unwrap().len(), 1);
}

#[cfg(feature = "sms-rustfs")]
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
        f.fs.close(&forged, &fd.handle_id).await.unwrap_err().code(),
        Code::NotFound
    );
    f.fs.runtime.expire_for_test(&fd.handle_id);
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    f.fs.expire_handles().await;
    f.abort_owner(&f.admin).await;
    assert_eq!(f.fs.runtime.used_bytes(), 0);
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
    assert_eq!(
        f.fs.open(&f.admin, "/cancel", "create", None)
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    // Owner cleanup ends that execution; independent work must use a fresh identity.
    // owner 清理结束该执行，独立工作必须使用新的执行身份。
    let mut next = f.admin.clone();
    next.owner = "next-execution".into();
    let fd = f.fs.open(&next, "/cancel", "create", None).await.unwrap();
    let (abort, close) =
        tokio::join!(biased; f.fs.abort(&next, &fd.handle_id), f.fs.close(&next, &fd.handle_id));
    abort.unwrap();
    // Abort stops I/O before the RPC confirms; only confirmation removes the record.
    // Abort 在 RPC 确认前先停止 I/O；只有确认后才移除本地记录。
    assert_eq!(close.unwrap_err().code(), Code::Cancelled);
    assert_eq!(
        f.fs.close(&next, &fd.handle_id).await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        f.fs.write_status(&next, &fd.handle_id).await.unwrap().state,
        super::write_session::WriteState::Aborted
    );
    f.fs.ensure_empty(&f.admin.project).await.unwrap();
}

#[cfg(feature = "sms-rustfs")]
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
    assert_eq!(
        f.fs.open(&f.admin, "/empty", "create", None)
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    // Released handle capacity belongs to a new execution, not a revived cancelled owner.
    // 释放的句柄容量供新执行使用，不复活已取消的 owner。
    let mut next = f.admin.clone();
    next.owner = "next-execution".into();
    let fd = f.fs.open(&next, "/empty", "create", None).await.unwrap();
    let info = f.fs.close(&next, &fd.handle_id).await.unwrap();
    assert_eq!(info.size, 0);
    // Read snapshots retain their result independently of durable write history.
    // 读快照结果保留独立于持久写历史。
    let reader = f.fs.open(&next, "/empty", "read", None).await.unwrap();
    f.fs.close(&next, &reader.handle_id).await.unwrap();
    let handle = f.fs.handles.get(&next, &reader.handle_id).unwrap();
    handle.state.lock().await.expires = tokio::time::Instant::now();
    assert_eq!(
        f.fs.close(&next, &reader.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    f.fs.expire_handles().await;
    assert!(f.fs.handles.all().is_empty());
    assert_eq!(f.bytes("/empty").await, b"");
}
