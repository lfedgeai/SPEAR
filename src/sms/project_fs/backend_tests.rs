//! Real backend restart and visibility contracts / 真实后端重启与可见性契约。
//! These scenarios publish bytes through the Spearlet direct-upload client.
//! 这些场景通过 Spearlet 直传客户端发布文件字节。
#![cfg(feature = "sms-rustfs")]
#[cfg(any(feature = "rocksdb", feature = "sms-rustfs"))]
use super::config::{ContentStorage, ProjectFsConfig};
use super::test_support::Fixture;
use super::{service::ProjectFileSystem, types::FsAccessContext};
#[cfg(any(feature = "rocksdb", feature = "sms-rustfs"))]
use crate::sms::{projects::ProjectRepository, task_repository::TaskRepository};
use crate::storage::kv::KvStore;
#[cfg(feature = "rocksdb")]
use std::path::Path;
use std::sync::Arc;
use tonic::Code;

/// Open the production service on caller-owned storage / 在调用方持有的存储上打开生产服务。
#[cfg(any(feature = "rocksdb", feature = "sms-rustfs"))]
pub(super) async fn service(
    kv: Arc<dyn KvStore>,
    storage: ContentStorage,
) -> Arc<super::write_fixture::WriteTestDriver> {
    let mut fs = ProjectFileSystem::new(
        ProjectFsConfig {
            storage,
            max_write_buffer_bytes: 32,
            ..Default::default()
        },
        kv.clone(),
        Arc::new(ProjectRepository::new(kv.clone())),
        Arc::new(TaskRepository::new(kv)),
    )
    .await
    .unwrap();
    #[cfg(feature = "sms-rustfs")]
    let server = if matches!(fs.config.storage, ContentStorage::Local { .. }) {
        Some(super::repository::commit_test_support::TestUploadServer::install_on(&mut fs).await)
    } else {
        None
    };
    let mut files = super::write_fixture::WriteTestDriver::new(fs, 128);
    #[cfg(feature = "sms-rustfs")]
    {
        Arc::get_mut(&mut files).unwrap().upload_server = server;
    }
    files
}

pub(super) async fn write(
    fs: &super::write_fixture::WriteTestDriver,
    access: &FsAccessContext,
    path: &str,
    mode: &str,
    bytes: &[u8],
) {
    let opened = fs.open(access, path, mode, None).await.unwrap();
    fs.write(access, &opened.handle_id, opened.offset, bytes)
        .await
        .unwrap();
    fs.close(access, &opened.handle_id).await.unwrap();
}

#[cfg(feature = "rocksdb")]
fn persistent_kv(root: &Path) -> Arc<dyn KvStore> {
    Arc::new(crate::storage::kv::RocksDbKvStore::new(root).unwrap())
}

#[cfg(feature = "rocksdb")]
async fn restart_contract(test_name: &str) {
    const CHILD_ROOT: &str = "SPEAR_PROJECT_FS_CRASH_ROOT";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = Path::new(&root);
        let fs = service(
            persistent_kv(&root.join("metadata")),
            ContentStorage::Local {
                root: root.join("content").display().to_string(),
            },
        )
        .await;
        let project = fs.projects.create("restart", "", "").await.unwrap();
        let access = fs
            .resolve_access_context(&project.project_id, "", "child")
            .await
            .unwrap();
        fs.settings(&access, Some(true)).await.unwrap();
        fs.mkdir(&access, "/before").await.unwrap();
        write(&fs, &access, "/before/saved", "create", b"a\0b\n").await;
        write(&fs, &access, "/before/saved", "append", b"\xffz\n").await;
        fs.move_entry(&access, "/before", "/after").await.unwrap();
        fs.mkdir(&access, "/removed").await.unwrap();
        fs.remove_entry(&access, "/removed").await.unwrap();
        for (path, mode) in [("/pending", "create"), ("/after/saved", "append")] {
            let fd = fs.open(&access, path, mode, None).await.unwrap();
            fs.write(&access, &fd.handle_id, fd.offset, b"discard")
                .await
                .unwrap();
        }
        // Bypass Rust destructors and database Drop, not an OS power-loss simulation.
        // 跳过 Rust 析构和数据库 Drop，不模拟操作系统断电。
        std::process::exit(73);
    }

    let root = tempfile::tempdir().unwrap();
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            test_name.split_once("::").unwrap().1,
            "--nocapture",
        ])
        .env(CHILD_ROOT, root.path())
        .kill_on_drop(true);
    let status = tokio::time::timeout(std::time::Duration::from_secs(30), command.status())
        .await
        .expect("Child restart scenario timed out")
        .unwrap();
    assert_eq!(
        status.code(),
        Some(73),
        "Child did not reach the exit point"
    );
    let fs = service(
        persistent_kv(&root.path().join("metadata")),
        ContentStorage::Local {
            root: root.path().join("content").display().to_string(),
        },
    )
    .await;
    let projects = fs.projects.list().await.unwrap();
    assert_eq!(projects.len(), 1);
    let access = fs
        .resolve_access_context(&projects[0].project_id, "", "parent")
        .await
        .unwrap();
    assert!(fs.repo.writable(&access.project).await.unwrap());
    for path in ["/before", "/pending", "/removed"] {
        assert_eq!(
            fs.stat(&access, path).await.unwrap_err().code(),
            Code::NotFound
        );
    }
    let fd = fs
        .open(&access, "/after/saved", "read", None)
        .await
        .unwrap();
    assert_eq!(fd.entry.content_revision, 2);
    assert_eq!(
        fs.read(&access, &fd.handle_id, 0, 32)
            .await
            .unwrap()
            .as_ref(),
        b"a\0b\n\xffz\n"
    );
    fs.close(&access, &fd.handle_id).await.unwrap();
    assert_eq!(fs.collect_garbage().await.unwrap(), 1);
    assert_eq!(fs.content.keys(&access.project).await.unwrap().len(), 1);
}

#[cfg(feature = "rocksdb")]
#[tokio::test]
async fn project_fs_backend_rocksdb_survives_process_exit_without_drop() {
    restart_contract(concat!(
        module_path!(),
        "::project_fs_backend_rocksdb_survives_process_exit_without_drop"
    ))
    .await;
}

#[tokio::test]
async fn project_fs_backend_memory_publishes_close_and_discards_abort() {
    let kv = Arc::new(crate::storage::kv::MemoryKvStore::new());
    let f = Fixture::with_kv(kv, 16, 24).await;
    f.create("/file", b"a\0\n").await;
    write(&f.fs, &f.admin, "/file", "append", b"\xff\n").await;
    assert_eq!(f.bytes("/file").await, b"a\0\n\xff\n");
    let fd = f.fs.open(&f.admin, "/file", "replace", None).await.unwrap();
    f.fs.write(&f.admin, &fd.handle_id, 0, b"discard")
        .await
        .unwrap();
    f.fs.abort(&f.admin, &fd.handle_id).await.unwrap();
    assert_eq!(f.bytes("/file").await, b"a\0\n\xff\n");
    f.fs.remove_entry(&f.admin, "/file").await.unwrap();
    assert_eq!(
        f.fs.stat(&f.admin, "/file").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 2);
    // A successful sync does not make memory persistent / sync 成功不代表 memory 持久化。
    let fresh = crate::storage::kv::MemoryKvStore::new();
    assert_eq!(fresh.count().await.unwrap(), 0);
}
