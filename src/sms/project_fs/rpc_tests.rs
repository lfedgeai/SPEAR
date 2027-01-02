//! RPC contracts, including cleanup after identity removal / RPC 契约，包括身份删除后的清理。
use super::{test_support::Fixture, ProjectFsRpc};
use crate::proto::sms::{
    fs_identity::Principal, project_file_system_service_server::ProjectFileSystemService, *,
};
use tonic::{Code, Request};

fn admin(f: &Fixture) -> Option<FsIdentity> {
    Some(FsIdentity {
        principal: Some(Principal::ProjectId(f.admin.project.clone())),
        owner: f.admin.owner.clone(),
    })
}

#[cfg(not(feature = "sms-rustfs"))]
#[tokio::test]
async fn project_fs_rpc_without_upload_feature_reads_but_rejects_all_write_modes() {
    let f = Fixture::new().await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    let entry = f.create("/binary", b"\0\xff\r\n").await;
    let read = rpc
        .open(Request::new(FsOpenRequest {
            identity: admin(&f),
            path: "/binary".into(),
            mode: FsOpenMode::Read as i32,
            expected_revision: Some(entry.revision),
        }))
        .await
        .unwrap()
        .into_inner();
    let handle = FsHandleRequest {
        identity: admin(&f),
        handle_id: read.handle_id,
    };
    assert_eq!(
        rpc.read(Request::new(FsReadRequest {
            handle: Some(handle.clone()),
            offset: 0,
            length: 4,
        }))
        .await
        .unwrap()
        .into_inner()
        .data,
        b"\0\xff\r\n"
    );
    rpc.close_read(Request::new(handle)).await.unwrap();
    // Unsupported writes must not create durable sessions or mutate the seeded file.
    // 不支持的写入不得创建持久会话，也不得修改预置文件。
    for mode in [FsOpenMode::Create, FsOpenMode::Replace, FsOpenMode::Append] {
        let id = uuid::Uuid::new_v4().to_string();
        let error = rpc
            .begin_write(Request::new(FsBeginWriteRequest {
                identity: admin(&f),
                write_id: id.clone(),
                path: if mode == FsOpenMode::Create {
                    "/new"
                } else {
                    "/binary"
                }
                .into(),
                mode: mode as i32,
                expected_content_revision: None,
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code(), Code::FailedPrecondition);
        assert_eq!(
            error.message(),
            "Direct writes require an S3 backend and sms-rustfs"
        );
        assert_eq!(
            f.fs.write_status(&f.admin, &id).await.unwrap_err().code(),
            Code::NotFound
        );
    }
    assert_eq!(f.fs.stat(&f.admin, "/binary").await.unwrap(), entry);
    assert_eq!(f.bytes("/binary").await, b"\0\xff\r\n");
    assert_eq!(
        f.fs.stat(&f.admin, "/new").await.unwrap_err().code(),
        Code::NotFound
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_rpc_legacy_grants_block_access_but_not_cleanup() {
    let f = Fixture::new().await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    f.create("/saved", b"keep\n").await;
    let access = f.task(&f.admin.project, "task").await;
    let pending =
        f.fs.open(&f.admin, "/pending", "create", None)
            .await
            .unwrap();
    f.fs.write(&f.admin, &pending.handle_id, 0, b"discard")
        .await
        .unwrap();
    // Seed pre-upgrade state after opening to verify reauthorization of existing handles.
    // 打开后注入升级前状态，验证既有句柄仍会重新授权。
    f.fs.projects
        .save_files(
            &f.admin.project,
            &ProjectFiles {
                files: vec![ProjectFileBinding {
                    binding_id: "legacy".into(),
                    path: "/files/input".into(),
                    object_key: "object".into(),
                }],
            },
        )
        .await
        .unwrap();
    for identity in [
        admin(&f),
        Some(FsIdentity {
            principal: Some(Principal::TaskId("task".into())),
            owner: access.owner,
        }),
    ] {
        assert_eq!(
            rpc.list(Request::new(FsListRequest {
                identity: identity.clone(),
                path: "/".into(),
                ..Default::default()
            }))
            .await
            .unwrap_err()
            .code(),
            Code::FailedPrecondition
        );
        assert_eq!(
            rpc.open(Request::new(FsOpenRequest {
                identity,
                path: "/saved".into(),
                mode: FsOpenMode::Read as i32,
                expected_revision: None,
            }))
            .await
            .unwrap_err()
            .code(),
            Code::FailedPrecondition
        );
    }
    let handle = FsHandleRequest {
        identity: admin(&f),
        handle_id: pending.handle_id,
    };
    assert_eq!(
        f.fs.close(&f.admin, &handle.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    f.fs.abort(&f.admin, &handle.handle_id).await.unwrap();
    rpc.abort_owner(Request::new(admin(&f).unwrap()))
        .await
        .unwrap();
    f.fs.projects
        .save_files(&f.admin.project, &ProjectFiles::default())
        .await
        .unwrap();
    assert_eq!(f.bytes("/saved").await, b"keep\n");
    assert_eq!(
        f.fs.stat(&f.admin, "/pending").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        f.fs.stat(&f.admin, "/files/input")
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn project_fs_rpc_rejects_missing_identity_handle_and_unknown_modes() {
    let f = Fixture::new().await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    for identity in [
        None,
        Some(FsIdentity {
            principal: None,
            owner: "owner".into(),
        }),
        Some(FsIdentity {
            principal: Some(Principal::TaskId("".into())),
            owner: "owner".into(),
        }),
        Some(FsIdentity {
            principal: Some(Principal::ProjectId(f.admin.project.clone())),
            owner: "".into(),
        }),
    ] {
        assert_eq!(
            rpc.stat(Request::new(FsPathRequest {
                identity,
                path: "/".into()
            }))
            .await
            .unwrap_err()
            .code(),
            Code::InvalidArgument
        );
    }
    for mode in [
        0,
        -1,
        99,
        FsOpenMode::Create as i32,
        FsOpenMode::Replace as i32,
        FsOpenMode::Append as i32,
    ] {
        assert_eq!(
            rpc.open(Request::new(FsOpenRequest {
                identity: admin(&f),
                path: "/file".into(),
                mode,
                expected_revision: None,
            }))
            .await
            .unwrap_err()
            .code(),
            Code::InvalidArgument
        );
    }
    assert_eq!(
        rpc.read(Request::new(FsReadRequest::default()))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    assert_eq!(
        rpc.close_read(Request::new(FsHandleRequest {
            identity: admin(&f),
            handle_id: "".into()
        }))
        .await
        .unwrap_err()
        .code(),
        Code::InvalidArgument
    );
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_rpc_task_policy_and_owner_isolation_are_enforced() {
    let f = Fixture::new().await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    let task = f.task(&f.admin.project, "task").await;
    let identity = Some(FsIdentity {
        principal: Some(Principal::TaskId("task".into())),
        owner: task.owner.clone(),
    });
    assert_eq!(
        rpc.settings(Request::new(FsSettingsRequest {
            identity: identity.clone(),
            agent_writable: Some(true)
        }))
        .await
        .unwrap_err()
        .code(),
        Code::PermissionDenied
    );
    assert_eq!(
        f.fs.open(&task, "/pending", "create", None)
            .await
            .unwrap_err()
            .message(),
        "EROFS"
    );
    rpc.settings(Request::new(FsSettingsRequest {
        identity: admin(&f),
        agent_writable: Some(true),
    }))
    .await
    .unwrap();
    let id =
        f.fs.open(&task, "/pending", "create", None)
            .await
            .unwrap()
            .handle_id;
    let mut other_owner = identity.clone().unwrap();
    other_owner.owner = "another-execution".into();
    let mut foreign_access = task.clone();
    foreign_access.owner = other_owner.owner.clone();
    assert_eq!(
        f.fs.write(&foreign_access, &id, 0, b"bad")
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    assert_eq!(
        f.fs.close(&foreign_access, &id).await.unwrap_err().code(),
        Code::NotFound
    );
    f.fs.abort(&foreign_access, &id).await.unwrap();
    f.abort_owner(&foreign_access).await;
    // Foreign cleanup must leave the legitimate writer usable / 他人清理不得影响合法写句柄。
    let handle = FsHandleRequest {
        identity,
        handle_id: id,
    };
    assert_eq!(
        f.fs.write(&task, &handle.handle_id, 0, b"ok\n")
            .await
            .unwrap(),
        3
    );
    f.fs.close(&task, &handle.handle_id).await.unwrap();
    assert_eq!(f.bytes("/pending").await, b"ok\n");
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_rpc_abort_survives_deleting_and_deleted_tasks_without_publish() {
    let f = Fixture::new().await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let access = f.task(&f.admin.project, "removed").await;
    let first = f.fs.open(&access, "/first", "create", None).await.unwrap();
    let second = f.fs.open(&access, "/second", "create", None).await.unwrap();
    f.fs.write(&access, &first.handle_id, 0, b"discard")
        .await
        .unwrap();
    let mut snapshot = f.tasks.get_task("removed").await.unwrap().unwrap();
    snapshot.status = TaskStatus::Deleting as i32;
    f.tasks.upsert_task(&snapshot).await.unwrap();
    assert_eq!(
        f.fs.close(&access, &first.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    f.fs.abort(&access, &first.handle_id).await.unwrap();
    f.tasks.delete_task("removed").await.unwrap();
    f.abort_owner(&access).await;
    f.abort_owner(&access).await;
    assert_eq!(
        f.fs.close(&access, &second.handle_id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    assert!(f
        .fs
        .list(&f.admin, "/", "", 128)
        .await
        .unwrap()
        .entries
        .is_empty());
    assert!(f
        .fs
        .content
        .keys(&f.admin.project)
        .await
        .unwrap()
        .is_empty());
    f.fs.ensure_empty(&f.admin.project).await.unwrap();
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_rpc_binary_ranges_and_retries_preserve_exact_bytes() {
    let f = Fixture::new().await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    let opened =
        f.fs.open(&f.admin, "/binary", "create", None)
            .await
            .unwrap();
    let handle = FsHandleRequest {
        identity: admin(&f),
        handle_id: opened.handle_id,
    };
    let data = b"\0\xff\"\\\r\n";
    for _ in 0..2 {
        assert_eq!(
            f.fs.write(&f.admin, &handle.handle_id, 0, data)
                .await
                .unwrap(),
            data.len() as u64
        );
    }
    let closed = f.fs.close(&f.admin, &handle.handle_id).await.unwrap();
    assert_eq!(
        f.fs.close(&f.admin, &handle.handle_id).await.unwrap(),
        closed
    );
    assert_eq!(closed.kind, "file");
    let read = rpc
        .open(Request::new(FsOpenRequest {
            identity: admin(&f),
            path: "/binary".into(),
            mode: FsOpenMode::Read as i32,
            expected_revision: Some(closed.revision),
        }))
        .await
        .unwrap()
        .into_inner();
    let handle = FsHandleRequest {
        identity: admin(&f),
        handle_id: read.handle_id,
    };
    assert_eq!(
        rpc.read(Request::new(FsReadRequest {
            handle: Some(handle.clone()),
            offset: 0,
            length: 65536
        }))
        .await
        .unwrap()
        .into_inner()
        .data,
        data
    );
    assert_eq!(
        rpc.read(Request::new(FsReadRequest {
            handle: Some(handle.clone()),
            offset: 0,
            length: 65537
        }))
        .await
        .unwrap_err()
        .code(),
        Code::InvalidArgument
    );
    assert!(rpc
        .read(Request::new(FsReadRequest {
            handle: Some(handle.clone()),
            offset: u64::MAX,
            length: 1
        }))
        .await
        .unwrap()
        .into_inner()
        .data
        .is_empty());
    rpc.close_read(Request::new(handle)).await.unwrap();
}
