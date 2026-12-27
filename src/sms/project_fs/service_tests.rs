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
        Code::Cancelled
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

#[tokio::test]
async fn project_fs_deleted_identity_does_not_rebind_and_rename_conflicts_writer() {
    let f = Fixture::new().await;
    f.create("/old", b"original").await;
    let read = f.fs.open(&f.admin, "/old", "read", None).await.unwrap();
    let write =
        f.fs.open(&f.admin, "/old", "replace", Some(1))
            .await
            .unwrap();
    f.fs.move_entry(&f.admin, "/old", "/moved").await.unwrap();
    assert_eq!(
        f.fs.close(&f.admin, &write.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::Aborted
    );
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
    let access = fs.resolve_access_context(&project.project_id, "", "admin").await.unwrap();
    let remove = || {
        Request::new(DeleteProjectRequest {
            project_id: project.project_id.clone(),
        })
    };
    let fd = fs.open(&access, "/pending", "create", None).await.unwrap();
    assert_eq!(
        service.delete_project(remove()).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    fs.abort(&access, &fd.handle_id).await.unwrap();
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
        fs.open(&access, "/late", "create", None)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
}
