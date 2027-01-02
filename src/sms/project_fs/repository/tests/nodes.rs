//! Indexed metadata contracts over real KV and domain entry points.
//! 使用真实 KV 与领域入口验证索引元数据契约。
use super::{test_kv::ObservedKv, *};
use crate::sms::project_fs::domain_locks::Resource;
use crate::sms::project_fs::test_support::Fixture;
use std::sync::atomic::Ordering;
use tonic::Code;

#[tokio::test]
async fn indexed_pages_and_point_reads_do_not_scale_with_unrelated_nodes() {
    let mut capacities = Vec::new();
    for (variant, count) in [("control", 16usize), ("stress", 512)] {
        let kv = Arc::new(ObservedKv::default());
        let f = Fixture::with_kv(kv.clone(), 16, 24).await;
        for index in 0..count {
            f.fs.mkdir(&f.admin, &format!("/f{index:04}"))
                .await
                .unwrap();
        }
        kv.node_reads.store(0, Ordering::Relaxed);
        kv.max_page.store(0, Ordering::Relaxed);
        let limit = 4;
        let page = f.fs.list(&f.admin, "/", "", limit).await.unwrap();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":"project-fs-directory-page", "variant":variant,
                "test":"indexed_pages_and_point_reads_do_not_scale_with_unrelated_nodes",
                "demand":limit, "sizing":count, "metric":"capacity",
                "observed":page.entries.capacity(), "status":"completed"
            })
        );
        assert_eq!(
            page.entries
                .iter()
                .map(|n| n.path.as_str())
                .collect::<Vec<_>>(),
            ["/f0000", "/f0001", "/f0002", "/f0003"]
        );
        assert_eq!(page.next_name, "f0003");
        assert!(page.entries.capacity() <= 2 * limit);
        assert_eq!(kv.node_reads.load(Ordering::Relaxed), limit + 1);
        assert_eq!(kv.max_page.load(Ordering::Relaxed), limit + 1);
        capacities.push(page.entries.capacity());
        kv.node_reads.store(0, Ordering::Relaxed);
        assert_eq!(f.fs.stat(&f.admin, "/f0000").await.unwrap().path, "/f0000");
        // Discovery, guarded revalidation and final lookup are each point reads.
        // 发现、持锁复验及最终查询各执行一次点读取。
        assert_eq!(kv.node_reads.load(Ordering::Relaxed), 3);
        assert_eq!(kv.whole_scans.load(Ordering::Relaxed), 0);
        f.fs.repo.initialize().await.unwrap();
        assert!(kv.max_page.load(Ordering::Relaxed) <= PAGE_SIZE);
        assert_eq!(kv.whole_scans.load(Ordering::Relaxed), 0);
    }
    assert_eq!(capacities[0], capacities[1]);
}

#[tokio::test]
async fn cancelled_request_keeps_membership_and_name_guards_until_commit() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let request = tokio::spawn(async move { fs.mkdir(&access, "/once").await });
    tokio::time::timeout(std::time::Duration::from_secs(5), kv.entered.notified())
        .await
        .unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    let mut lock = Box::pin(f.fs.resource_guard(
        &f.admin.project,
        Resource::Name(String::new(), "once".into()),
        true,
    ));
    assert!(futures::poll!(lock.as_mut()).is_pending());
    assert!(f.fs.projects.membership.try_write().is_err());
    kv.resume.notify_one();
    drop(
        tokio::time::timeout(std::time::Duration::from_secs(5), lock)
            .await
            .unwrap(),
    );
    assert_eq!(f.fs.stat(&f.admin, "/once").await.unwrap().path, "/once");
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 1);
    assert_eq!(
        f.fs.mkdir(&f.admin, "/once").await.unwrap_err().code(),
        Code::AlreadyExists
    );
    assert!(f.fs.projects.membership.try_write().is_ok());
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn rejected_publication_leaves_nodes_indexes_and_counts_unchanged() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.create("/file", b"a\0b\n").await;
    let before = kv.inner.scan_prefix("project:fs:").await.unwrap();
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        f.fs.move_entry(&f.admin, "/file", "/renamed")
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        f.fs.remove_entry(&f.admin, "/file")
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        f.fs.mkdir(&f.admin, "/dir").await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    let after = kv.inner.scan_prefix("project:fs:").await.unwrap();
    assert_eq!(
        before
            .iter()
            .map(|p| (&p.key, &p.value))
            .collect::<Vec<_>>(),
        after.iter().map(|p| (&p.key, &p.value)).collect::<Vec<_>>()
    );
    assert_eq!(f.bytes("/file").await, b"a\0b\n");
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 1);
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn layout_refuses_legacy_unknown_and_partial_indexes_without_modifying_data() {
    for (key, value, code) in [
        (
            "project:fs:node:old:node",
            b"legacy".as_slice(),
            Code::FailedPrecondition,
        ),
        (LAYOUT_KEY, b"future".as_slice(), Code::FailedPrecondition),
        (
            "project:fs:write:old",
            b"true".as_slice(),
            Code::FailedPrecondition,
        ),
    ] {
        let kv = Arc::new(crate::storage::kv::MemoryKvStore::new());
        kv.put(&key.into(), &value.to_vec()).await.unwrap();
        kv.put(&"object:sentinel".into(), &b"keep\0\n".to_vec())
            .await
            .unwrap();
        let before = kv.scan_prefix("").await.unwrap();
        let repo = ProjectFsRepository::new(kv.clone(), ProjectFsConfig::default());
        assert_eq!(repo.initialize().await.unwrap_err().code(), code);
        let after = kv.scan_prefix("").await.unwrap();
        assert_eq!(
            before
                .iter()
                .map(|p| (&p.key, &p.value))
                .collect::<Vec<_>>(),
            after.iter().map(|p| (&p.key, &p.value)).collect::<Vec<_>>()
        );
    }
    for index in 0..3 {
        let kv = Arc::new(ObservedKv::default());
        let f = Fixture::with_kv(kv.clone(), 16, 24).await;
        let info = f.create("/file", b"bytes").await;
        let node =
            f.fs.repo
                .node(&f.admin.project, &info.id)
                .await
                .unwrap()
                .unwrap();
        let key = match index {
            0 => child_key(&f.admin.project, "", "file"),
            1 => content_key(&f.admin.project, node_content(&node).unwrap()),
            _ => stats_key(&f.admin.project),
        };
        kv.inner.delete(&key).await.unwrap();
        assert_eq!(
            f.fs.repo.initialize().await.unwrap_err().code(),
            Code::DataLoss
        );
        assert!(f
            .fs
            .content
            .read(&f.admin.project, node_content(&node).unwrap(), 0, 5)
            .await
            .is_ok());
    }
}

#[tokio::test]
async fn indexed_deletion_cursor_remains_exclusive_and_empty_stats_are_removed() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    for name in ["a", "b", "c"] {
        f.fs.mkdir(&f.admin, &format!("/{name}")).await.unwrap();
    }
    let first = f.fs.list(&f.admin, "/", "", 1).await.unwrap();
    assert_eq!(first.next_name, "a");
    f.fs.remove_entry(&f.admin, "/a").await.unwrap();
    let next = f.fs.list(&f.admin, "/", &first.next_name, 1).await.unwrap();
    assert_eq!(next.entries[0].path, "/b");
    assert_eq!(next.next_name, "b");
    f.fs.remove_entry(&f.admin, "/b").await.unwrap();
    f.fs.remove_entry(&f.admin, "/c").await.unwrap();
    assert!(kv
        .inner
        .get(&stats_key(&f.admin.project))
        .await
        .unwrap()
        .is_none());
    f.fs.ensure_empty(&f.admin.project).await.unwrap();
    f.fs.repo.initialize().await.unwrap();
}

#[tokio::test]
async fn oversized_metadata_and_wrong_reverse_indexes_fail_closed() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let info = f.create("/file", b"bytes").await;
    let key = node_key(&f.admin.project, &info.id);
    let original = kv.inner.get(&key).await.unwrap().unwrap();
    let mut node: Node = serde_json::from_slice(&original).unwrap();
    if let Entry::File { content_type, .. } = &mut node.entry {
        *content_type = "x".repeat(MAX_NODE_BYTES);
    }
    kv.inner
        .put(&key, &serde_json::to_vec(&node).unwrap())
        .await
        .unwrap();
    assert_eq!(
        f.fs.repo
            .node(&f.admin.project, &info.id)
            .await
            .unwrap_err()
            .code(),
        Code::DataLoss
    );
    kv.inner.put(&key, &original).await.unwrap();
    kv.inner
        .put(
            &child_key(&f.admin.project, "", "other"),
            &info.id.as_bytes().to_vec(),
        )
        .await
        .unwrap();
    assert_eq!(
        f.fs.repo.initialize().await.unwrap_err().code(),
        Code::DataLoss
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn cancelled_close_retries_the_committed_version_without_replaying_append() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.create("/log", b"first\n").await;
    let fd = f.fs.open(&f.admin, "/log", "append", None).await.unwrap();
    f.fs.write(&f.admin, &fd.handle_id, fd.offset, b"next\n")
        .await
        .unwrap();
    f.fs.prepare(&f.admin, &fd.handle_id).await;
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let access = f.admin.clone();
    let id = fd.handle_id.clone();
    let request = tokio::spawn(async move { fs.commit(&access, &id).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), kv.entered.notified())
        .await
        .unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    let mut lock =
        Box::pin(f.fs.resource_guard(&f.admin.project, Resource::Node(fd.entry.id.clone()), true));
    assert!(futures::poll!(lock.as_mut()).is_pending());
    drop(lock);
    kv.resume.notify_one();
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        f.fs.close(&f.admin, &fd.handle_id),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(result.content_revision, 2);
    assert_eq!(f.bytes("/log").await, b"first\nnext\n");
    assert_eq!(f.fs.close(&f.admin, &fd.handle_id).await.unwrap(), result);
    assert_eq!(f.fs.runtime.used_bytes(), 0);
    f.fs.repo.initialize().await.unwrap();
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn indexed_gc_preserves_pinned_versions_without_metadata_scans() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.create("/file", b"old\0\n").await;
    let read = f.fs.open(&f.admin, "/file", "read", None).await.unwrap();
    let write = f.fs.open(&f.admin, "/file", "replace", None).await.unwrap();
    f.fs.write(&f.admin, &write.handle_id, 0, b"new\0\n")
        .await
        .unwrap();
    f.fs.close(&f.admin, &write.handle_id).await.unwrap();
    for index in 0..32 {
        f.fs.mkdir(&f.admin, &format!("/unrelated-{index}"))
            .await
            .unwrap();
    }
    kv.node_reads.store(0, Ordering::Relaxed);
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 0);
    assert_eq!(kv.node_reads.load(Ordering::Relaxed), 1);
    assert_eq!(kv.whole_scans.load(Ordering::Relaxed), 0);
    assert_eq!(
        f.fs.read(&f.admin, &read.handle_id, 0, 16)
            .await
            .unwrap()
            .as_ref(),
        b"old\0\n"
    );
    f.fs.close(&f.admin, &read.handle_id).await.unwrap();
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
    assert_eq!(f.bytes("/file").await, b"new\0\n");
    assert_eq!(kv.whole_scans.load(Ordering::Relaxed), 0);
}
