//! Real storage and RPC file-access contracts / 使用真实存储与 RPC 验证文件访问契约
use crate::proto::sms::{
    project_service_server::ProjectService, task_service_server::TaskService, *,
};
use crate::sms::{blob_store::*, service::SmsServiceImpl};
use crate::spearlet::execution::{
    host_api::DefaultHostApi,
    runtime::{RuntimeConfig, RuntimeType},
};
use std::sync::Arc;
use tonic::{Code, Request};

pub(crate) async fn fixture() -> (
    SmsServiceImpl,
    tempfile::TempDir,
    String,
    String,
    ProjectFileBinding,
) {
    let mut service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    let temp = tempfile::tempdir().unwrap();
    service.blob_store = local_fs_blob_store(
        temp.path().display().to_string(),
        service.object_consumer_repository(),
    )
    .await
    .expect("initialize test Objects store");
    let project = service.projects.create("files", "", "").await.unwrap();
    let task = add_task(&service, &project.project_id).await;
    let object = service
        .blob_store
        .put_blob(PutBlobRequest {
            bytes: b"a\0b\n\xffz".to_vec(),
            name: Some("input.bin".into()),
            content_type: Some("application/octet-stream".into()),
            classification: BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::GenericFile,
                task_executable_types: vec![],
            },
        })
        .await
        .unwrap();
    // Seed the persisted pre-migration format; no production creation API remains.
    // 写入迁移前的持久化格式；生产环境不再提供创建旧授权的 API。
    let file = ProjectFileBinding {
        binding_id: uuid::Uuid::new_v4().to_string(),
        path: "/files/input.bin".into(),
        object_key: object.key,
    };
    service
        .projects
        .save_files(
            &project.project_id,
            &ProjectFiles {
                files: vec![file.clone()],
            },
        )
        .await
        .unwrap();
    service.reconcile_file_consumers().await.unwrap();
    (service, temp, project.project_id, task, file)
}

async fn add_task(service: &SmsServiceImpl, project_id: &str) -> String {
    service
        .register_task(Request::new(RegisterTaskRequest {
            project_id: project_id.into(),
            name: "reader".into(),
            endpoint: uuid::Uuid::new_v4().to_string(),
            version: "v1".into(),
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner()
        .task
        .unwrap()
        .task_id
}

#[tokio::test]
async fn project_files_retired_rpc_paths_are_unimplemented() {
    let (svc, _temp, _, _, _) = fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(crate::proto::sms::project_service_server::ProjectServiceServer::new(svc))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    let channel = tonic::transport::Channel::from_shared(format!("http://{address}"))
        .unwrap()
        .connect()
        .await
        .unwrap();
    // Exercise old wire paths without retaining generated compatibility clients.
    // 直接验证旧传输路径，不保留生成的兼容客户端。
    for path in [
        "/sms.ProjectService/AddProjectFile",
        "/sms.ProjectService/ListTaskFiles",
        "/sms.ProjectService/StatTaskFile",
        "/sms.ProjectService/ReadTaskFile",
    ] {
        let mut client = tonic::client::Grpc::new(channel.clone());
        client.ready().await.unwrap();
        let result: Result<tonic::Response<ProjectFiles>, tonic::Status> = client
            .unary(
                Request::new(GetProjectRequest::default()),
                tonic::codegen::http::uri::PathAndQuery::from_static(path),
                tonic::codec::ProstCodec::default(),
            )
            .await;
        assert_eq!(result.unwrap_err().code(), Code::Unimplemented);
    }
    server.abort();
}

#[tokio::test]
async fn project_files_share_direct_tasks_without_parent_or_sibling_inheritance() {
    let f = crate::sms::project_fs::test_support::Fixture::new().await;
    f.create("/input.bin", b"a\0b\n\xffz").await;
    for id in ["first", "second"] {
        let access = f.task(&f.admin.project, id).await;
        let fd =
            f.fs.open(&access, "/input.bin", "read", None)
                .await
                .unwrap();
        assert_eq!(
            f.fs.read(&access, &fd.handle_id, 0, 6)
                .await
                .unwrap()
                .as_ref(),
            b"a\0b\n\xffz"
        );
        f.fs.close(&access, &fd.handle_id).await.unwrap();
    }
    for (name, parent) in [("child", f.admin.project.as_str()), ("sibling", "")] {
        let project = f.project(name, parent).await;
        let access = f.task(&project, name).await;
        assert_eq!(
            f.fs.open(&access, "/input.bin", "read", None)
                .await
                .unwrap_err()
                .code(),
            Code::NotFound
        );
        assert!(f
            .fs
            .list(&access, "/", "", 64)
            .await
            .unwrap()
            .entries
            .is_empty());
    }
    let mut snapshot = f.tasks.get_task("first").await.unwrap().unwrap();
    snapshot.status = TaskStatus::Deleting as i32;
    f.tasks.upsert_task(&snapshot).await.unwrap();
    assert_eq!(
        f.fs.resolve_access_context("", "first", "execution")
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
}

#[tokio::test]
async fn project_files_range_eof_binary_and_missing_content() {
    let f = crate::sms::project_fs::test_support::Fixture::new().await;
    f.create("/input.bin", b"a\0b\n\xffz").await;
    let fd =
        f.fs.open(&f.admin, "/input.bin", "read", None)
            .await
            .unwrap();
    assert_eq!(fd.entry.size, 6);
    for (offset, length, expected) in [
        (1, 3, b"\0b\n".as_slice()),
        (0, 0, b"".as_slice()),
        (5, 64, b"z".as_slice()),
        (6, 3, b"".as_slice()),
        (u64::MAX, 1, b"".as_slice()),
    ] {
        assert_eq!(
            f.fs.read(&f.admin, &fd.handle_id, offset, length)
                .await
                .unwrap()
                .as_ref(),
            expected
        );
    }
    assert_eq!(
        f.fs.read(&f.admin, &fd.handle_id, 0, 65537)
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    // Simulate external data loss, not an authorized deletion / 模拟外部数据丢失，而非授权删除
    tokio::fs::remove_dir_all(f.disk.path().join("content").join(&f.admin.project))
        .await
        .unwrap();
    assert_eq!(f.fs.stat(&f.admin, "/input.bin").await.unwrap().size, 6);
    assert_eq!(
        f.fs.read(&f.admin, &fd.handle_id, 0, 1)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn project_files_validate_binding_and_recover_conservative_consumers() {
    let (svc, _temp, project, task, file) = fixture().await;
    assert_eq!(
        svc.project_fs
            .resolve_access_context(&project, "", "admin")
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        svc.project_fs
            .resolve_access_context("", &task, "execution")
            .await
            .unwrap_err()
            .message(),
        "Revoke legacy Object grants before using the Project filesystem"
    );
    let consumers = svc.object_consumer_repository();
    assert_eq!(
        consumers
            .list_active_consumers(&file.object_key)
            .await
            .unwrap()[0]
            .project_id
            .as_deref(),
        Some(project.as_str())
    );
    // Keep a separate executable consumer while revoking the legacy grant.
    // 撤销旧授权时保留独立的可执行文件 consumer。
    let executable = Task {
        task_id: task.clone(),
        executable: Some(TaskExecutable {
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Object(
                    TaskObjectReference {
                        key: file.object_key.clone(),
                    },
                )),
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    consumers.sync_task_consumers(&executable).await.unwrap();
    for _ in 0..2 {
        svc.remove_file_binding(RemoveProjectFileRequest {
            project_id: project.clone(),
            binding_id: file.binding_id.clone(),
        })
        .await
        .unwrap();
    }
    let active = consumers
        .list_active_consumers(&file.object_key)
        .await
        .unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(
        active[0].kind,
        crate::sms::object_consumers::ObjectConsumerKind::TaskExecutable
    );
    assert_eq!(
        svc.blob_store
            .get_blob_range(&file.object_key, 0, 6)
            .await
            .unwrap(),
        b"a\0b\n\xffz"
    );
    let access = svc
        .project_fs
        .resolve_access_context(&project, "", "admin")
        .await
        .unwrap();
    assert!(svc
        .project_fs
        .list(&access, "/", "", 64)
        .await
        .unwrap()
        .entries
        .is_empty());
    consumers
        .protect_project_files(&project, &[file.clone()])
        .await
        .unwrap();
    assert_eq!(
        consumers
            .list_active_consumers(&file.object_key)
            .await
            .unwrap()
            .len(),
        2
    );
    svc.reconcile_file_consumers().await.unwrap();
    assert_eq!(
        consumers
            .list_active_consumers(&file.object_key)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn project_files_block_empty_project_deletion_and_bound_catalog() {
    let (svc, _temp, project, task, file) = fixture().await;
    svc.tasks
        .test_task_repository()
        .delete_task(&task)
        .await
        .unwrap();
    assert_eq!(
        svc.delete_project(Request::new(DeleteProjectRequest {
            project_id: project.clone()
        }))
        .await
        .unwrap_err()
        .code(),
        Code::FailedPrecondition
    );
    svc.remove_file_binding(RemoveProjectFileRequest {
        project_id: project.clone(),
        binding_id: file.binding_id,
    })
    .await
    .unwrap();
    let access = svc
        .project_fs
        .resolve_access_context(&project, "", "admin")
        .await
        .unwrap();
    svc.project_fs.settings(&access, Some(true)).await.unwrap();
    for i in 0..128 {
        svc.project_fs
            .mkdir(&access, &format!("/f{i:03}"))
            .await
            .unwrap();
    }
    assert_eq!(
        svc.delete_project(Request::new(DeleteProjectRequest {
            project_id: project.clone()
        }))
        .await
        .unwrap_err()
        .code(),
        Code::FailedPrecondition
    );
    let mut paths = Vec::new();
    let mut after = String::new();
    loop {
        let page = svc.project_fs.list(&access, "/", &after, 7).await.unwrap();
        paths.extend(page.entries.into_iter().map(|f| f.path));
        after = page.next_name;
        if after.is_empty() {
            break;
        }
    }
    assert_eq!(paths.len(), 128);
    let mut sorted = paths.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(paths, sorted);
    for path in paths {
        svc.project_fs.remove_entry(&access, &path).await.unwrap();
    }
    svc.delete_project(Request::new(DeleteProjectRequest {
        project_id: project.clone(),
    }))
    .await
    .unwrap();
    assert_eq!(
        tonic::Status::from(svc.projects.get(&project).await.unwrap_err()).code(),
        Code::NotFound
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_files_mcp_uses_trusted_identity_and_preserves_binary_cursor() {
    use crate::spearlet::mcp::builtin::{files::FilesBuiltinDomain, provider::BuiltinToolContext};
    let (_fixture, config, server) = crate::sms::project_fs::test_support::Fixture::runtime().await;
    let domain = FilesBuiltinDomain::new(Some(config), Default::default());
    assert!(domain.tools(&BuiltinToolContext::default()).is_empty());
    let ctx = BuiltinToolContext {
        task_id: Some("task-phase5-contract".into()),
        execution_id: Some("mcp-read".into()),
        ..Default::default()
    };
    assert_eq!(domain.tools(&ctx).len(), 10);
    let opened = domain
        .call_tool(
            ctx.clone(),
            "files.open",
            r#"{"path":"/input.bin","mode":"read"}"#,
        )
        .await
        .unwrap();
    let handle = opened["handle_id"].as_str().unwrap();
    let result = domain
        .call_tool(
            ctx.clone(),
            "files.read",
            &serde_json::json!({"handle_id":handle,"length":6}).to_string(),
        )
        .await
        .unwrap();
    assert_eq!(
        result,
        serde_json::json!({"encoding":"base64","content":"YQBiCv96","bytes_read":6,"next_offset":6})
    );
    let text = domain
        .call_tool(
            ctx.clone(),
            "files.read",
            &serde_json::json!({"handle_id":handle,"offset":1,"length":3}).to_string(),
        )
        .await
        .unwrap();
    assert_eq!(
        text,
        serde_json::json!({"encoding":"utf8","content":"\0b\n","bytes_read":3,"next_offset":4})
    );
    for args in [
        r#"{"path":"/files/input.bin","task_id":"another"}"#,
        r#"{"path":"/files/input.bin","object_key":"other"}"#,
    ] {
        assert_eq!(
            domain
                .call_tool(ctx.clone(), "files.read", args)
                .await
                .unwrap_err(),
            "Invalid file arguments"
        );
    }
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_files_host_fd_cursor_copy_failure_revoke_and_cleanup() {
    let (fixture, config, server) = crate::sms::project_fs::test_support::Fixture::runtime().await;
    let runtime = RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: Some(config),
        project_files: Default::default(),
        resource_pool: Default::default(),
    };
    let host = DefaultHostApi::new(runtime)
        .with_task_policy("task-phase5-contract".into(), Arc::new(Default::default()));
    host.set_scoped_execution_id(Some("host-read".into()));
    assert_eq!(host.fs_open("/input.bin", 1), Err(-libc::EROFS));
    let fd = host.fs_open("/input.bin", 0).unwrap();
    // Blocking files must not advertise unsupported readiness / 阻塞文件不得宣称支持就绪事件。
    let epfd = host.spear_ep_create();
    assert_eq!(host.spear_ep_ctl(epfd, 1, fd, 1), -libc::EINVAL);
    assert_eq!(
        host.fs_read_into(fd, 2, None, |_| Err(-libc::EFAULT)),
        Err(-libc::EFAULT)
    );
    assert_eq!(host.fs_seek(fd, 0, 1).unwrap(), 0);
    host.fs_read_into(fd, 2, None, |bytes| {
        assert_eq!(bytes, b"a\0");
        Ok(())
    })
    .unwrap();
    host.fs_read_into(fd, 1, Some(5), |bytes| {
        assert_eq!(bytes, b"z");
        Ok(())
    })
    .unwrap();
    assert_eq!(host.fs_seek(fd, 0, 1).unwrap(), 2);
    assert_eq!(host.fs_seek(fd, -1, 0), Err(-libc::EINVAL));
    assert_eq!(host.fs_seek(fd, -1, 2).unwrap(), 5);
    assert_eq!(host.fs_close(fd), 0);
    assert_eq!(host.fs_close(fd), -libc::EBADF);
    let fd = host.fs_open("/input.bin", 0).unwrap();
    fixture
        .fs
        .remove_entry(&fixture.admin, "/input.bin")
        .await
        .unwrap();
    assert_eq!(
        host.fs_read_into(fd, 1, None, |_| panic!("revoked copy")),
        Err(-libc::EACCES)
    );
    host.shutdown().await;
    assert_eq!(host.fs_close(fd), -libc::EBADF);
    assert!(fixture
        .fs
        .ensure_empty(&fixture.admin.project)
        .await
        .is_ok());
    // FdTable::new receives a descriptor seed, not a collection capacity.
    // FdTable::new 接收描述符起点，并非集合容量。
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-790","status":"not_applicable",
            "source":"src/spearlet/execution/hostcall/fd_table.rs:48-53",
            "reason":"FdTable::new(1000) retains the identical descriptor seed and DashMap::new in BASE; new fixed-size Arc ownership and draining do not introduce input-derived capacity calculations."
        })
    );
    server.abort();
}
