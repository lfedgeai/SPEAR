//! Failure injection at the real KV boundary and persistent reopening / 真实 KV 边界故障注入与持久化重开。
use super::test_support::Fixture;
// Writer reopen fixtures require both persistent metadata and direct uploads.
// 写入重开 fixture 同时要求持久化元数据与直传能力。
#[cfg(all(feature = "rocksdb", feature = "sms-rustfs"))]
use super::service::ProjectFileSystem;
#[cfg(all(feature = "rocksdb", feature = "sms-rustfs"))]
use crate::sms::{projects::ProjectRepository, task_repository::TaskRepository};
use crate::storage::kv::{
    AtomicWriteError, KvKey, KvMutation, KvPair, KvStore, KvValue, MemoryKvStore, RangeOptions,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
#[cfg(feature = "sms-rustfs")]
use tonic::Code;

#[derive(Debug, Default)]
struct UncertainKv {
    inner: MemoryKvStore,
    fail_put_ack: AtomicBool,
    fail_sync: AtomicBool,
}

#[tokio::test]
async fn project_fs_legacy_revocation_requires_sync_and_project_delete_clears_settings() {
    let kv = Arc::new(UncertainKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    let project = &f.admin.project;
    let files = crate::proto::sms::ProjectFiles {
        files: vec![crate::proto::sms::ProjectFileBinding {
            binding_id: "legacy".into(),
            path: "/files/input".into(),
            object_key: "object".into(),
        }],
    };
    f.fs.projects.save_files(project, &files).await.unwrap();
    kv.fail_sync.store(true, Ordering::Release);
    assert!(f
        .fs
        .projects
        .save_files(project, &Default::default())
        .await
        .is_err());
    kv.fail_sync.store(false, Ordering::Release);
    f.fs.projects
        .save_files(project, &Default::default())
        .await
        .unwrap();
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    assert!(kv
        .exists(&format!("project:fs:write:{project}"))
        .await
        .unwrap());
    let guard = f.fs.projects.membership.clone().write_owned().await;
    f.fs.ensure_empty(project).await.unwrap();
    f.fs.projects
        .delete_unreferenced(project, guard)
        .await
        .unwrap();
    for key in [
        format!("project:fs:write:{project}"),
        format!("project:fs:write_epoch:{project}"),
        format!("project:files:{project}"),
        format!("project:record:{project}"),
    ] {
        assert!(!kv.exists(&key).await.unwrap());
    }
}

#[tokio::test]
async fn project_fs_volatile_kv_sync_preserves_values() {
    let kv = MemoryKvStore::new();
    kv.put(&"key".into(), &b"value\0\n".to_vec()).await.unwrap();
    kv.sync().await.unwrap();
    assert_eq!(
        kv.get(&"key".into()).await.unwrap(),
        Some(b"value\0\n".to_vec())
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-968", "status":"not_applicable", "source":"src/storage/kv.rs:RocksDbKvStore::sync; rocksdb/src/db.rs:879",
            "reason":"The new barrier clones only an Arc and passes sync=true to rocksdb_flush_wal. No capacity expression or sizing-dependent collection changed; RocksDB runtime is not exercised by this memory test."
        })
    );
}

#[async_trait::async_trait]
impl KvStore for UncertainKv {
    // Lose the acknowledgement only after the real batch is visible.
    // 仅在真实批次可见后丢失确认。
    async fn apply_atomic(&self, mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
        self.inner.apply_atomic(mutations).await?;
        if mutations
            .iter()
            .any(|m| matches!(m, KvMutation::Put(key, _) if key.starts_with("project:fs:node:")))
            && self.fail_put_ack.swap(false, Ordering::AcqRel)
        {
            return Err(AtomicWriteError::Unknown(
                "Injected lost acknowledgement".into(),
            ));
        }
        if self.fail_sync.load(Ordering::Acquire) {
            return Err(AtomicWriteError::Unknown("Injected sync failure".into()));
        }
        Ok(())
    }
    async fn scan_prefix_page(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
        reverse: bool,
    ) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        self.inner
            .scan_prefix_page(prefix, after, limit, reverse)
            .await
    }
    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), crate::storage::kv::KvError> {
        self.inner.put(key, value).await?;
        Ok(())
    }
    async fn sync(&self) -> Result<(), crate::storage::kv::KvError> {
        if self.fail_sync.load(Ordering::Acquire) {
            return Err(crate::storage::kv::KvError::backend(
                "test fault",
                std::io::Error::other("Injected sync failure"),
            ));
        }
        Ok(())
    }
    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, crate::storage::kv::KvError> {
        self.inner.get(key).await
    }
    async fn delete(&self, key: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        self.inner.delete(key).await
    }
    async fn exists(&self, key: &KvKey) -> Result<bool, crate::storage::kv::KvError> {
        self.inner.exists(key).await
    }
    async fn keys_with_prefix(
        &self,
        prefix: &str,
    ) -> Result<Vec<KvKey>, crate::storage::kv::KvError> {
        self.inner.keys_with_prefix(prefix).await
    }
    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        self.inner.scan_prefix(prefix).await
    }
    async fn range(
        &self,
        options: &RangeOptions,
    ) -> Result<Vec<KvPair>, crate::storage::kv::KvError> {
        self.inner.range(options).await
    }
    async fn count(&self) -> Result<usize, crate::storage::kv::KvError> {
        self.inner.count().await
    }
    async fn clear(&self) -> Result<(), crate::storage::kv::KvError> {
        self.inner.clear().await
    }
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_close_recovers_lost_kv_ack_without_replaying_append() {
    let kv = Arc::new(UncertainKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.create("/log", b"first\n").await;
    let fd = f.fs.open(&f.admin, "/log", "append", None).await.unwrap();
    f.fs.write(&f.admin, &fd.handle_id, 6, b"next\n")
        .await
        .unwrap();
    kv.fail_put_ack.store(true, Ordering::Release);
    assert!(f.fs.close(&f.admin, &fd.handle_id).await.is_err());
    kv.fail_sync.store(true, Ordering::Release);
    assert!(f.fs.close(&f.admin, &fd.handle_id).await.is_err());
    assert!(f.fs.collect_garbage().await.is_err());
    kv.fail_sync.store(false, Ordering::Release);
    let committed = f.fs.close(&f.admin, &fd.handle_id).await.unwrap();
    assert_eq!(committed.content_revision, 2);
    assert_eq!(f.bytes("/log").await, b"first\nnext\n");
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id).await.unwrap(),
        committed
    );
    assert_eq!(f.fs.runtime.used_bytes(), 0);
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_lost_ack_then_rename_does_not_replay_append() {
    let kv = Arc::new(UncertainKv::default());
    let f = Fixture::with_kv(kv.clone(), 16, 24).await;
    f.create("/log", b"first\n").await;
    let fd = f.fs.open(&f.admin, "/log", "append", None).await.unwrap();
    f.fs.write(&f.admin, &fd.handle_id, 6, b"next\n")
        .await
        .unwrap();
    kv.fail_put_ack.store(true, Ordering::Release);
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::Unavailable
    );
    // Rename retains the commit identity while advancing only node revision.
    // 改名保留提交身份，仅递增节点版本。
    f.fs.move_entry(&f.admin, "/log", "/renamed").await.unwrap();
    let committed = f.fs.close(&f.admin, &fd.handle_id).await.unwrap();
    assert_eq!(committed.path, "/log");
    assert_eq!(committed.revision, 2);
    assert_eq!(committed.content_revision, 2);
    assert_eq!(f.bytes("/renamed").await, b"first\nnext\n");
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id).await.unwrap(),
        committed
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_upload_failure_keeps_old_content_and_allows_same_handle_retry() {
    let f = Fixture::new().await;
    f.create("/file", b"old").await;
    let fd = f.fs.open(&f.admin, "/file", "replace", None).await.unwrap();
    f.fs.write(&f.admin, &fd.handle_id, 0, b"new")
        .await
        .unwrap();
    // Temporarily move the dedicated content root; no Objects path is touched / 临时移走专属内容目录，不接触 Objects。
    let root = f.disk.path().join("content");
    let backup = f.disk.path().join("backup");
    tokio::fs::rename(&root, &backup).await.unwrap();
    tokio::fs::write(&root, b"not a directory").await.unwrap();
    // Commit verifies HEAD after a failed PUT; the object is still absent.
    // PUT 失败后 Commit 校验 HEAD，此时对象仍不存在。
    assert_eq!(
        f.fs.close(&f.admin, &fd.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    assert_eq!(
        f.fs.stat(&f.admin, "/file").await.unwrap().content_revision,
        1
    );
    assert_eq!(
        f.fs.write(&f.admin, &fd.handle_id, 3, b"x")
            .await
            .unwrap_err()
            .message(),
        "Write is frozen or terminal"
    );
    tokio::fs::remove_file(&root).await.unwrap();
    tokio::fs::rename(&backup, &root).await.unwrap();
    assert_eq!(f.bytes("/file").await, b"old");
    f.fs.close(&f.admin, &fd.handle_id).await.unwrap();
    assert_eq!(f.bytes("/file").await, b"new");
}

#[cfg(all(feature = "rocksdb", feature = "sms-rustfs"))]
#[tokio::test]
async fn project_fs_rocksdb_reopen_preserves_committed_files_and_drops_unclosed_buffers() {
    let metadata = tempfile::tempdir().unwrap();
    let kv: Arc<dyn KvStore> =
        Arc::new(crate::storage::kv::RocksDbKvStore::new(metadata.path()).unwrap());
    let f = Fixture::with_kv(kv, 16, 24).await;
    f.create("/saved", b"durable\0\n").await;
    let pending =
        f.fs.open(&f.admin, "/pending", "create", None)
            .await
            .unwrap();
    f.fs.write(&f.admin, &pending.handle_id, 0, b"discard")
        .await
        .unwrap();
    let Fixture {
        mut fs,
        tasks,
        config,
        admin,
        disk: _disk,
        ..
    } = f;
    Arc::get_mut(&mut fs).unwrap().shutdown().await;
    drop(fs);
    drop(tasks);
    let kv: Arc<dyn KvStore> =
        Arc::new(crate::storage::kv::RocksDbKvStore::new(metadata.path()).unwrap());
    let reopened = ProjectFileSystem::new(
        config,
        kv.clone(),
        Arc::new(ProjectRepository::new(kv.clone())),
        Arc::new(TaskRepository::new(kv)),
    )
    .await
    .unwrap();
    let fd = reopened.open(&admin, "/saved", "read", None).await.unwrap();
    assert_eq!(
        reopened
            .read(&admin, &fd.handle_id, 0, 99)
            .await
            .unwrap()
            .as_ref(),
        b"durable\0\n"
    );
    assert_eq!(
        reopened.stat(&admin, "/pending").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        reopened
            .write_status(&admin, &pending.handle_id)
            .await
            .unwrap()
            .state,
        super::write_session::WriteState::Open
    );
}
