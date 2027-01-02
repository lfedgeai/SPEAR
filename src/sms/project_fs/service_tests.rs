//! Directory, isolation and deletion contracts / 目录、隔离与删除契约。
use super::test_support::Fixture;
use crate::proto::sms::{project_service_server::ProjectService, DeleteProjectRequest, TaskStatus};
use tonic::{Code, Request};

#[tokio::test]
async fn project_fs_directories_page_move_and_reject_cycles_and_depth() {
    let f = Fixture::new().await;
    assert_eq!(f.fs.stat(&f.admin, "/").await.unwrap().path, "/");
    for name in ["c", "a", "b"] {
        f.fs.mkdir(&f.admin, &format!("/{name}")).await.unwrap();
    }
    let page = f.fs.list(&f.admin, "/", "", 2).await.unwrap();
    assert_eq!(
        page.entries
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        vec!["/a", "/b"]
    );
    assert_eq!(page.next_name, "b");
    let next = f.fs.list(&f.admin, "/", &page.next_name, 2).await.unwrap();
    assert_eq!(
        next.entries
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        vec!["/c"]
    );
    assert_eq!(next.next_name, "");
    let child = f.fs.mkdir(&f.admin, "/a/child").await.unwrap();
    f.create("/a/child/file", b"payload").await;
    // Depth is a metadata contract even when this build cannot issue upload tickets.
    // 即使当前构建不能签发上传票据，深度仍是元数据契约。
    assert_eq!(
        f.fs.begin_write(
            &f.admin,
            &uuid::Uuid::new_v4().to_string(),
            "/a/child/deeper/file",
            super::write_session::WriteMode::Create,
            None,
        )
        .await
        .unwrap_err()
        .message(),
        "ENAMETOOLONG"
    );
    #[cfg(feature = "sms-rustfs")]
    assert_eq!(
        f.fs.open(&f.admin, "/a/child/deeper/file", "create", None)
            .await
            .unwrap_err()
            .message(),
        "ENAMETOOLONG"
    );
    assert_eq!(
        f.fs.move_entry(&f.admin, "/a", "/a/child/loop")
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    assert_eq!(
        f.fs.remove_entry(&f.admin, "/a")
            .await
            .unwrap_err()
            .message(),
        "ENOTEMPTY"
    );
    f.fs.move_entry(&f.admin, "/a", "/renamed").await.unwrap();
    assert_eq!(
        f.fs.stat(&f.admin, "/renamed/child").await.unwrap().id,
        child.id
    );
    assert_eq!(f.bytes("/renamed/child/file").await, b"payload");
    assert_eq!(
        f.fs.move_entry(&f.admin, "/b", "/c")
            .await
            .unwrap_err()
            .code(),
        Code::AlreadyExists
    );
    assert_eq!(
        f.fs.remove_entry(&f.admin, "/")
            .await
            .unwrap_err()
            .message(),
        "EBUSY"
    );
    assert_eq!(
        f.fs.mkdir(&f.admin, "/../escape").await.unwrap_err().code(),
        Code::InvalidArgument
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_tasks_share_only_direct_project_and_revocation_is_permanent() {
    let f = Fixture::new().await;
    f.create("/shared", b"bytes\n").await;
    let task = f.task(&f.admin.project, "task").await;
    assert_eq!(f.fs.stat(&task, "/shared").await.unwrap().size, 6);
    assert_eq!(
        f.fs.open(&task, "/shared", "append", None)
            .await
            .unwrap_err()
            .message(),
        "EROFS"
    );
    let child =
        f.fs.projects
            .create("child", "", &f.admin.project)
            .await
            .unwrap();
    let child_task = f.task(&child.project_id, "child-task").await;
    assert_eq!(
        f.fs.stat(&child_task, "/shared").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        f.fs.settings(&task, Some(true)).await.unwrap_err().code(),
        Code::PermissionDenied
    );
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let fd = f.fs.open(&task, "/shared", "append", None).await.unwrap();
    f.fs.write(&task, &fd.handle_id, 6, b"tail").await.unwrap();
    f.fs.settings(&f.admin, Some(false)).await.unwrap();
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    assert_eq!(
        f.fs.close(&task, &fd.handle_id).await.unwrap_err().code(),
        Code::PermissionDenied
    );
    f.fs.expire_handles().await;
    assert_eq!(f.bytes("/shared").await, b"bytes\n");
    let reader = f.fs.open(&task, "/shared", "read", None).await.unwrap();
    let mut snapshot = f.tasks.get_task("task").await.unwrap().unwrap();
    snapshot.status = TaskStatus::Deleting as i32;
    f.tasks.upsert_task(&snapshot).await.unwrap();
    assert_eq!(
        f.fs.read(&task, &reader.handle_id, 0, 1)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    f.fs.abort(&task, &reader.handle_id).await.unwrap();
    assert_eq!(
        f.fs.resolve_access_context(&f.admin.project, "task", "owner")
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_deleted_identity_does_not_rebind_and_rename_preserves_writer() {
    let f = Fixture::new().await;
    f.create("/old", b"original").await;
    let read = f.fs.open(&f.admin, "/old", "read", None).await.unwrap();
    let write =
        f.fs.open(&f.admin, "/old", "replace", Some(1))
            .await
            .unwrap();
    f.fs.write(&f.admin, &write.handle_id, 0, b"updated")
        .await
        .unwrap();
    f.fs.move_entry(&f.admin, "/old", "/moved").await.unwrap();
    let committed = f.fs.close(&f.admin, &write.handle_id).await.unwrap();
    assert_eq!(committed.path, "/moved");
    assert_eq!(committed.revision, 3);
    assert_eq!(committed.content_revision, 2);
    assert_eq!(f.bytes("/moved").await, b"updated");
    // Publication must preserve the pinned reader's original bytes.
    // 发布不能改变已固定读句柄看到的原始字节。
    assert_eq!(
        f.fs.read(&f.admin, &read.handle_id, 0, 8)
            .await
            .unwrap()
            .as_ref(),
        b"original"
    );
    f.fs.remove_entry(&f.admin, "/moved").await.unwrap();
    f.create("/old", b"replacement").await;
    assert_eq!(
        f.fs.read(&f.admin, &read.handle_id, 0, 8)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    f.abort_owner(&f.admin).await;
    assert_eq!(f.bytes("/old").await, b"replacement");
}

#[tokio::test]
async fn project_fs_seeded_reads_preserve_project_and_deleted_node_isolation() {
    let f = Fixture::new().await;
    let original = f.create("/shared", b"\0\xff\r\n").await;
    let task = f.task(&f.admin.project, "reader").await;
    assert_eq!(f.fs.stat(&task, "/shared").await.unwrap(), original);
    let child =
        f.fs.projects
            .create("child", "", &f.admin.project)
            .await
            .unwrap();
    let child_task = f.task(&child.project_id, "child-reader").await;
    assert_eq!(
        f.fs.stat(&child_task, "/shared").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        f.fs.settings(&task, Some(true)).await.unwrap_err().code(),
        Code::PermissionDenied
    );
    assert_eq!(
        f.fs.open(&task, "/shared", "append", None)
            .await
            .unwrap_err()
            .message(),
        "EROFS"
    );
    let read = f.fs.open(&task, "/shared", "read", None).await.unwrap();
    f.fs.move_entry(&f.admin, "/shared", "/moved")
        .await
        .unwrap();
    assert_eq!(
        f.fs.read(&task, &read.handle_id, 0, 4)
            .await
            .unwrap()
            .as_ref(),
        b"\0\xff\r\n"
    );
    f.fs.remove_entry(&f.admin, "/moved").await.unwrap();
    let replacement = f.create("/shared", b"new").await;
    assert_ne!(original.id, replacement.id);
    assert_eq!(
        f.fs.read(&task, &read.handle_id, 0, 4)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    f.fs.abort(&task, &read.handle_id).await.unwrap();
    let current = f.fs.open(&task, "/shared", "read", None).await.unwrap();
    let mut snapshot = f.tasks.get_task("reader").await.unwrap().unwrap();
    snapshot.status = TaskStatus::Deleting as i32;
    f.tasks.upsert_task(&snapshot).await.unwrap();
    assert_eq!(
        f.fs.read(&task, &current.handle_id, 0, 3)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    f.fs.abort(&task, &current.handle_id).await.unwrap();
    assert_eq!(f.bytes("/shared").await, b"new");
}

#[tokio::test]
async fn project_fs_runtime_delete_blocks_nodes_and_unpublished_handles() {
    let service = crate::sms::service::SmsServiceImpl::with_storage_config(
        &crate::config::base::StorageConfig {
            backend: "memory".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let project = service.projects.create("delete", "", "").await.unwrap();
    let fs = &service.project_fs;
    let access = fs
        .resolve_access_context(&project.project_id, "", "admin")
        .await
        .unwrap();
    let remove = || {
        Request::new(DeleteProjectRequest {
            project_id: project.project_id.clone(),
        })
    };
    let id = uuid::Uuid::new_v4().to_string();
    fs.begin_write(
        &access,
        &id,
        "/pending",
        super::write_session::WriteMode::Create,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        service.delete_project(remove()).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    fs.change_write(&access, &id, super::writes::WriteChange::Abort)
        .await
        .unwrap();
    fs.mkdir(&access, "/directory").await.unwrap();
    assert_eq!(
        service.delete_project(remove()).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    fs.remove_entry(&access, "/directory").await.unwrap();
    assert!(
        service
            .delete_project(remove())
            .await
            .unwrap()
            .into_inner()
            .success
    );
    assert_eq!(
        fs.begin_write(
            &access,
            &uuid::Uuid::new_v4().to_string(),
            "/late",
            super::write_session::WriteMode::Create,
            None
        )
        .await
        .unwrap_err()
        .code(),
        Code::NotFound
    );
}
