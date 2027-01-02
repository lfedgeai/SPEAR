//! Deterministic publication overlap and recovery, plus exact mutation scope.
//! 确定性提交并行与恢复测试，并精确检查修改范围。
use super::{test_kv::ObservedKv, *};
use crate::sms::project_fs::test_support::Fixture;
use std::{sync::atomic::Ordering, time::Duration};

#[tokio::test]
async fn replacement_batch_capacity_is_independent_of_project_node_count() {
    let mut capacities = Vec::new();
    for (variant, unrelated) in [("control", 16), ("stress", 128)] {
        let f = Fixture::new().await;
        f.create("/file", b"base").await;
        for index in 0..unrelated {
            f.fs.mkdir(&f.admin, &format!("/other-{index}"))
                .await
                .unwrap();
        }
        let mut node =
            f.fs.repo
                .resolve(&f.admin.project, "/file")
                .await
                .unwrap()
                .unwrap();
        let Entry::File { content_key, .. } = &mut node.entry else {
            panic!("Expected file")
        };
        *content_key = uuid::Uuid::new_v4().to_string();
        let sizing = f.fs.repo.count(&f.admin.project).await.unwrap();
        // Replacement requires one node and two content-index mutations.
        // 替换需要一个节点修改及两个内容索引修改。
        let demand = 3;
        let batch =
            f.fs.repo
                .replace_mutations(&f.admin.project, &node)
                .await
                .unwrap();
        let capacity = batch.capacity();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-63", "variant":variant,
                "test":"replacement_batch_capacity_is_independent_of_project_node_count",
                "demand":demand, "sizing":sizing, "metric":"capacity",
                "observed":capacity, "status":"completed"
            })
        );
        assert_eq!(batch.len(), demand);
        // BASE save reserved six mutations, independent of Project size.
        // BASE save 固定预留六个修改，与 Project 大小无关。
        assert!(capacity <= 6);
        capacities.push(capacity);
    }
    assert_eq!(capacities[0], capacities[1]);
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn cancelled_publication_retains_task_access_until_commit_finishes() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let task = f.task(&f.admin.project, "writer-task").await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let writer = f.fs.open(&task, "/file", "create", None).await.unwrap();
    f.fs.write(&task, &writer.handle_id, 0, b"saved\n")
        .await
        .unwrap();
    f.fs.prepare(&task, &writer.handle_id).await;
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let caller = task.clone();
    let id = writer.handle_id.clone();
    let publication = tokio::spawn(async move { fs.commit(&caller, &id).await });
    tokio::time::timeout(Duration::from_secs(5), kv.entered.notified())
        .await
        .unwrap();
    publication.abort();
    assert!(publication.await.unwrap_err().is_cancelled());

    // Named guard ownership must preserve membership and domain locks as well.
    // 具名守卫所有权也必须保留 membership 与领域锁。
    assert!(f.fs.projects.membership.try_write().is_err());
    let mut policy = Box::pin(f.fs.resource_guard(
        &f.admin.project,
        crate::sms::project_fs::domain_locks::Resource::Policy,
        true,
    ));
    assert!(futures::poll!(policy.as_mut()).is_pending());
    let mut deleting = f.tasks.get_task("writer-task").await.unwrap().unwrap();
    deleting.status = crate::proto::sms::TaskStatus::Deleting as i32;
    let mut deletion = Box::pin(f.tasks.upsert_task(&deleting));
    assert!(futures::poll!(deletion.as_mut()).is_pending());
    // An unrelated Task mutation completes while the original publication is paused.
    // 原提交暂停期间，无关 Task 修改仍可完成。
    tokio::time::timeout(
        Duration::from_secs(5),
        f.task(&f.admin.project, "other-task"),
    )
    .await
    .unwrap();
    assert!(futures::poll!(deletion.as_mut()).is_pending());
    assert_ne!(
        f.tasks
            .get_task("writer-task")
            .await
            .unwrap()
            .unwrap()
            .status,
        crate::proto::sms::TaskStatus::Deleting as i32
    );
    kv.resume.notify_one();
    tokio::time::timeout(Duration::from_secs(5), deletion)
        .await
        .unwrap()
        .unwrap();
    drop(
        tokio::time::timeout(Duration::from_secs(5), policy)
            .await
            .unwrap(),
    );
    drop(
        tokio::time::timeout(Duration::from_secs(5), f.fs.projects.membership.write())
            .await
            .unwrap(),
    );
    assert_eq!(f.bytes("/file").await, b"saved\n");
    // Committed history is recoverable by its saved owner even after Task deletion.
    // 即使 Task 删除，已提交历史仍可由保存的 owner 恢复。
    assert_eq!(f.fs.close(&task, &writer.handle_id).await.unwrap().size, 6);
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn deletion_before_close_rejects_task_publication() {
    let f = Fixture::new().await;
    let task = f.task(&f.admin.project, "writer-task").await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    f.create("/file", b"old\n").await;
    let writer = f.fs.open(&task, "/file", "replace", None).await.unwrap();
    f.fs.write(&task, &writer.handle_id, 0, b"new\n")
        .await
        .unwrap();
    let mut deleting = f.tasks.get_task("writer-task").await.unwrap().unwrap();
    deleting.status = crate::proto::sms::TaskStatus::Deleting as i32;
    f.tasks.upsert_task(&deleting).await.unwrap();
    assert_eq!(
        f.fs.close(&task, &writer.handle_id)
            .await
            .unwrap_err()
            .code(),
        tonic::Code::PermissionDenied
    );
    assert_eq!(f.bytes("/file").await, b"old\n");
    assert_eq!(
        f.fs.stat(&f.admin, "/file").await.unwrap().content_revision,
        1
    );
}

#[tokio::test]
async fn namespace_publications_fence_task_deletion() {
    for operation in ["mkdir", "move", "remove"] {
        let kv = Arc::new(ObservedKv::default());
        let f = Fixture::with_kv(kv.clone(), 16, 24).await;
        let task = f.task(&f.admin.project, "namespace-task").await;
        f.fs.settings(&f.admin, Some(true)).await.unwrap();
        if operation != "mkdir" {
            f.fs.mkdir(&f.admin, "/source").await.unwrap();
        }
        kv.pause.store(true, Ordering::Release);
        let fs = f.fs.clone();
        let caller = task.clone();
        let publication = tokio::spawn(async move {
            match operation {
                "mkdir" => fs.mkdir(&caller, "/destination").await.map(|_| ()),
                "move" => fs
                    .move_entry(&caller, "/source", "/destination")
                    .await
                    .map(|_| ()),
                _ => fs.remove_entry(&caller, "/source").await,
            }
        });
        tokio::time::timeout(Duration::from_secs(5), kv.entered.notified())
            .await
            .unwrap();
        let mut deleting = f.tasks.get_task("namespace-task").await.unwrap().unwrap();
        deleting.status = crate::proto::sms::TaskStatus::Deleting as i32;
        let mut deletion = Box::pin(f.tasks.upsert_task(&deleting));
        assert!(futures::poll!(deletion.as_mut()).is_pending());
        tokio::time::timeout(Duration::from_secs(5), f.task(&f.admin.project, "other"))
            .await
            .unwrap();
        assert!(futures::poll!(deletion.as_mut()).is_pending());
        kv.resume.notify_one();
        publication.await.unwrap().unwrap();
        tokio::time::timeout(Duration::from_secs(5), deletion)
            .await
            .unwrap()
            .unwrap();
        if operation == "remove" {
            assert_eq!(
                f.fs.stat(&f.admin, "/source").await.unwrap_err().code(),
                tonic::Code::NotFound
            );
        } else {
            assert_eq!(
                f.fs.stat(&f.admin, "/destination").await.unwrap().kind,
                "directory"
            );
        }
        assert_eq!(
            f.fs.mkdir(&task, "/late").await.unwrap_err().code(),
            tonic::Code::PermissionDenied
        );
        f.fs.repo.initialize().await.unwrap();
    }
}

#[tokio::test]
async fn independent_projects_publish_while_another_commit_is_paused() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let other = f.fs.projects.create("other", "", "").await.unwrap();
    let access =
        f.fs.resolve_access_context(&other.project_id, "", "other")
            .await
            .unwrap();
    kv.pause.store(true, Ordering::Release);
    let fs = f.fs.clone();
    let first_access = f.admin.clone();
    let first = tokio::spawn(async move { fs.mkdir(&first_access, "/paused").await });
    tokio::time::timeout(Duration::from_secs(5), kv.entered.notified())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), f.fs.mkdir(&access, "/independent"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        f.fs.stat(&access, "/independent").await.unwrap().path,
        "/independent"
    );
    kv.resume.notify_one();
    first.await.unwrap().unwrap();
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 1);
    assert_eq!(f.fs.repo.count(&access.project).await.unwrap(), 1);
}

#[tokio::test]
async fn recovery_drains_inflight_and_success_cannot_clear_another_unknown_result() {
    let kv = Arc::new(ObservedKv::default());
    let repo = ProjectFsRepository::new(kv.clone(), ProjectFsConfig::default());
    kv.pause.store(true, Ordering::Release);
    let first_repo = repo.clone();
    let first = tokio::spawn(async move {
        first_repo
            .apply(&[KvMutation::Put("first".into(), b"one".to_vec())])
            .await
    });
    tokio::time::timeout(Duration::from_secs(5), kv.entered.notified())
        .await
        .unwrap();
    kv.lose_ack.store(true, Ordering::Release);
    assert_eq!(
        repo.apply(&[KvMutation::Put("second".into(), b"two".to_vec())])
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unavailable
    );
    let mut recovery = Box::pin(repo.value("second"));
    assert!(futures::poll!(recovery.as_mut()).is_pending());
    assert_eq!(kv.sync_calls.load(Ordering::Acquire), 0);
    kv.fail_sync.store(true, Ordering::Release);
    kv.resume.notify_one();
    first.await.unwrap().unwrap();
    assert!(recovery.await.is_err());
    assert_eq!(kv.sync_calls.load(Ordering::Acquire), 1);
    assert!(repo.value("second").await.is_err());
    kv.fail_sync.store(false, Ordering::Release);
    assert_eq!(repo.value("second").await.unwrap(), Some(b"two".to_vec()));
    let recovered_syncs = kv.sync_calls.load(Ordering::Acquire);
    assert_eq!(repo.value("first").await.unwrap(), Some(b"one".to_vec()));
    assert_eq!(kv.sync_calls.load(Ordering::Acquire), recovered_syncs);
}

#[tokio::test]
async fn rejected_batch_does_not_poison_healthy_admission() {
    let kv = Arc::new(ObservedKv::default());
    let repo = ProjectFsRepository::new(kv.clone(), ProjectFsConfig::default());
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        repo.apply(&[KvMutation::Put("key".into(), b"value".to_vec())])
            .await
            .unwrap_err()
            .code(),
        tonic::Code::FailedPrecondition
    );
    assert_eq!(repo.value("key").await.unwrap(), None);
    assert_eq!(kv.sync_calls.load(Ordering::Acquire), 0);
}

#[tokio::test]
async fn dropping_unconfirmed_attempt_requires_recovery() {
    let kv = Arc::new(ObservedKv::default());
    let repo = ProjectFsRepository::new(kv.clone(), ProjectFsConfig::default());
    let admission = repo.publication.admit(kv.as_ref()).await.unwrap();
    let attempt = repo.publication.attempt();
    drop(attempt);
    drop(admission);
    kv.fail_sync.store(true, Ordering::Release);
    assert!(repo.value("key").await.is_err());
    kv.fail_sync.store(false, Ordering::Release);
    assert_eq!(repo.value("key").await.unwrap(), None);
    assert_eq!(kv.sync_calls.load(Ordering::Acquire), 2);
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-7", "status":"not_applicable",
            "source":"src/sms/project_fs/repository/barrier.rs:PublicationBarrier; src/sms/project_fs/repository.rs:ProjectFsRepository::new",
            "reason":"The constructor replaces a fixed-size Arc<Mutex<bool>> with fixed-size Arc<PublicationBarrier> and Arc<RwLock<()>>. No collection capacity, file-size-derived allocation, or sizing-dependent reservation is introduced."
        })
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn replacing_content_and_renaming_only_write_changed_indexes() {
    let kv = Arc::new(ObservedKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let initial = f.create("/file", b"old").await;
    let node =
        f.fs.repo
            .node(&f.admin.project, &initial.id)
            .await
            .unwrap()
            .unwrap();
    let old_content = node_content(&node).unwrap().to_owned();
    let fd = f.fs.open(&f.admin, "/file", "replace", None).await.unwrap();
    f.fs.write(&f.admin, &fd.handle_id, 0, b"new")
        .await
        .unwrap();
    f.fs.close(&f.admin, &fd.handle_id).await.unwrap();
    let batch = kv.last_batch.lock().unwrap().clone();
    let content_batch: Vec<_> = batch
        .iter()
        .filter(|mutation| {
            let key = match mutation {
                KvMutation::Put(key, _) | KvMutation::Delete(key) => key,
            };
            key.starts_with("project:fs:node:")
                || key.starts_with("project:fs:content_ref:")
                || key.starts_with("project:fs:child:")
                || key.starts_with("project:fs:stats:")
        })
        .collect();
    assert_eq!(content_batch.len(), 3);
    assert!(batch.iter().any(|m| matches!(m, KvMutation::Delete(key) if key == &content_key(&f.admin.project, &old_content))));
    assert!(batch.iter().any(
        |m| matches!(m, KvMutation::Put(key, _) if key == &node_key(&f.admin.project, &initial.id))
    ));
    assert!(batch.iter().any(|m| matches!(m, KvMutation::Put(key, value) if key == &content_key(&f.admin.project, &fd.handle_id) && value == initial.id.as_bytes())));
    f.fs.move_entry(&f.admin, "/file", "/renamed")
        .await
        .unwrap();
    let batch = kv.last_batch.lock().unwrap().clone();
    assert_eq!(batch.len(), 3);
    assert!(batch.iter().any(
        |m| matches!(m, KvMutation::Delete(key) if key == &child_key(&f.admin.project, "", "file"))
    ));
    assert!(batch.iter().any(|m| matches!(m, KvMutation::Put(key, value) if key == &child_key(&f.admin.project, "", "renamed") && value == initial.id.as_bytes())));
    assert!(batch.iter().any(
        |m| matches!(m, KvMutation::Put(key, _) if key == &node_key(&f.admin.project, &initial.id))
    ));
    assert_eq!(f.fs.repo.count(&f.admin.project).await.unwrap(), 1);
    assert_eq!(f.bytes("/renamed").await, b"new");
    f.fs.repo.initialize().await.unwrap();
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"publication-mutation-scope", "status":"not_applicable",
            "source":"src/sms/project_fs/repository/publication.rs:ProjectFsRepository::replace_mutations/ProjectFsRepository::move_node",
            "reason":"Domain methods build fixed small batches from actual mutations, independent of file byte length or Project node count. This test checks the exact three-mutation replacement and rename batches."
        })
    );
}
