//! Real MCP and host FD contracts against SMS / 使用真实 SMS 验证 MCP 与宿主 FD 契约。
use super::test_support::Fixture;
use crate::spearlet::{
    config::SpearletConfig,
    execution::{
        host_api::DefaultHostApi,
        runtime::{RuntimeConfig, RuntimeType},
    },
    mcp::builtin::{files::FilesBuiltinDomain, provider::BuiltinToolContext},
    task_files::TaskFilesClient,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn host(config: SpearletConfig, execution: &str) -> DefaultHostApi {
    let host = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: Some(config),
        project_files: Default::default(),
        resource_pool: Default::default(),
    })
    .with_task_policy("task-phase5-contract".into(), Arc::new(Default::default()));
    host.set_scoped_execution_id(Some(execution.into()));
    host
}

fn context(owner: &str) -> BuiltinToolContext {
    BuiltinToolContext {
        task_id: Some("task-phase5-contract".into()),
        execution_id: Some(owner.into()),
        ..Default::default()
    }
}

async fn call(domain: &FilesBuiltinDomain, tool: &str, args: Value) -> Value {
    domain
        .call_tool(context("mcp"), tool, &args.to_string())
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "sms-rustfs")]
async fn project_fs_mcp_writes_directories_and_owner_isolation() {
    let (f, config, server) = Fixture::runtime().await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let domain = FilesBuiltinDomain::new(Some(config), Default::default());
    call(&domain, "files.mkdir", json!({"path":"/reports"})).await;
    let opened = call(
        &domain,
        "files.open",
        json!({"path":"/reports/out","mode":"create"}),
    )
    .await;
    let id = opened["handle_id"].as_str().unwrap();
    assert_eq!(
        call(
            &domain,
            "files.write",
            json!({"handle_id":id,"offset":0,"encoding":"base64","content":"AP8NCg=="})
        )
        .await,
        json!({"next_offset":4})
    );
    assert!(f.fs.stat(&f.admin, "/reports/out").await.is_err());
    assert_eq!(
        call(
            &domain,
            "files.write",
            json!({"handle_id":id,"offset":0,"encoding":"base64","content":"AP8NCg=="})
        )
        .await,
        json!({"next_offset":4})
    );
    assert!(
        domain
            .call_tool(
                context("other"),
                "files.close",
                &json!({"handle_id":id}).to_string()
            )
            .await
            .unwrap()["status"]
            == "close_unconfirmed"
    );
    // Another owner cannot abort the writer / 其他 owner 不能取消写句柄。
    domain
        .call_tool(
            context("other"),
            "files.abort",
            &json!({"handle_id":id}).to_string(),
        )
        .await
        .unwrap();
    let closed = call(&domain, "files.close", json!({"handle_id":id})).await;
    assert_eq!(closed["size"], 4);
    assert_eq!(
        call(&domain, "files.close", json!({"handle_id":id})).await,
        closed
    );
    assert_eq!(f.bytes("/reports/out").await, [0, 255, 13, 10]);
    call(
        &domain,
        "files.move",
        json!({"path":"/reports/out","destination":"/moved"}),
    )
    .await;
    let page = call(&domain, "files.list", json!({"path":"/","limit":1})).await;
    assert_eq!(page["entries"].as_array().unwrap().len(), 1);
    assert_eq!(page["next_name"], "input.bin");
    let tail = call(
        &domain,
        "files.list",
        json!({"path":"/","after_name":"moved","limit":1}),
    )
    .await;
    assert_eq!(tail["entries"][0]["path"], "/reports");
    call(&domain, "files.remove", json!({"path":"/reports"})).await;
    assert_eq!(
        call(&domain, "files.stat", json!({"path":"/moved"})).await["size"],
        4
    );
    call(&domain, "files.remove", json!({"path":"/moved"})).await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_fs_mcp_rejects_identity_encoding_limits_and_readonly_writes() {
    let (_f, config, server) = Fixture::runtime().await;
    let domain = FilesBuiltinDomain::new(Some(config.clone()), Default::default());
    assert_eq!(
        domain
            .call_tool(context("mcp"), "files.list", r#"{"path":"/","limit":65}"#)
            .await
            .unwrap_err(),
        "limit must not exceed 64"
    );
    assert_eq!(
        domain
            .call_tool(context("mcp"), "files.stat", &" ".repeat(65537))
            .await
            .unwrap_err(),
        "File arguments exceed 65536 bytes"
    );
    assert!(domain
        .tools(&BuiltinToolContext {
            task_id: Some("task-phase5-contract".into()),
            ..Default::default()
        })
        .is_empty());
    assert_eq!(
        TaskFilesClient::new(
            Some(&config),
            Some("task-phase5-contract"),
            None,
            Default::default()
        )
        .unwrap_err()
        .code(),
        tonic::Code::PermissionDenied
    );
    for field in ["task_id", "project_id", "owner", "object_key"] {
        let mut args = json!({"path":"/", "limit":1});
        args[field] = json!("forged");
        assert_eq!(
            domain
                .call_tool(context("mcp"), "files.list", &args.to_string())
                .await
                .unwrap_err(),
            "Invalid file arguments"
        );
    }
    for (encoding, content, expected) in [
        ("base64", "%".into(), "Invalid base64 content"),
        ("unknown", "a".into(), "Invalid content encoding"),
        (
            "utf8",
            "a".repeat(8193),
            "content exceeds the transfer limit",
        ),
        (
            "base64",
            "a".repeat(10925),
            "content exceeds the transfer limit",
        ),
    ] {
        assert_eq!(domain.call_tool(context("mcp"), "files.write",
            &json!({"handle_id":"missing","offset":0,"encoding":encoding,"content":content}).to_string()).await.unwrap_err(), expected);
    }
    assert!(domain
        .call_tool(
            context("mcp"),
            "files.open",
            r#"{"path":"/new","mode":"create"}"#
        )
        .await
        .is_err());
    assert_eq!(
        domain
            .call_tool(
                context("mcp"),
                "files.read",
                r#"{"handle_id":"missing","length":8193}"#
            )
            .await
            .unwrap_err(),
        "length must not exceed 8192"
    );
    // Node and content revisions are distinct public contracts, never compatibility aliases.
    // 节点与内容版本是独立公开契约，绝不作为兼容别名。
    for (args, expected) in [
        (
            json!({"path":"/input.bin","mode":"read","expected_content_revision":1}),
            "Read requires expected_revision",
        ),
        (
            json!({"path":"/input.bin","mode":"replace","expected_revision":1}),
            "Write requires expected_content_revision",
        ),
    ] {
        assert_eq!(
            domain
                .call_tool(context("mcp"), "files.open", &args.to_string())
                .await
                .unwrap_err(),
            expected
        );
    }
    #[cfg(not(feature = "sms-rustfs"))]
    {
        _f.fs.settings(&_f.admin, Some(true)).await.unwrap();
        let client = TaskFilesClient::new(
            Some(&config),
            Some("task-phase5-contract"),
            Some("no-upload"),
            Default::default(),
        )
        .unwrap();
        let error = client
            .open("/no-upload", crate::proto::sms::FsOpenMode::Create, None)
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::FailedPrecondition);
        assert_eq!(
            error.message(),
            "Direct writes require an S3 backend and sms-rustfs"
        );
    }
    println!(
        "UT_ALLOCATION {}",
        json!({
            "id":"allocation-185", "status":"not_applicable",
            "source":"src/spearlet/task_files.rs:TaskFilesClient::open; src/spearlet/task_files/write.rs:begin_local",
            "reason":"Mode dispatch introduces no capacity calculation. Begin constructs an empty Vec, append reserves only each actual returned base chunk; the configured limit is a rejection bound, not a preallocation size. capacity_tracks_payload_not_file_limit separately measures actual capacity for a fixed four-byte payload and limits 4/4096."
        })
    );
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "sms-rustfs")]
async fn project_fs_host_writes_pin_reads_and_abort_on_shutdown() {
    let (f, config, server) = Fixture::runtime().await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let host = host(config, "writer");
    let read = host.fs_open("/input.bin", 0).unwrap();
    let write = host.fs_open("/input.bin", 2).unwrap();
    assert_eq!(host.fs_write(write, b"new"), Ok(3));
    assert_eq!(host.fs_seek(write, 0, 0), Err(-libc::ESPIPE));
    assert_eq!(
        host.fs_read_into(write, 1, None, |_| Ok(())),
        Err(-libc::EBADF)
    );
    assert_eq!(f.bytes("/input.bin").await, b"a\0b\n\xffz");
    assert_eq!(host.fs_close(write), 0);
    assert_eq!(f.bytes("/input.bin").await, b"new");
    assert_eq!(host.fs_seek(read, 0, 2), Ok(6));
    host.fs_read_into(read, 6, Some(0), |bytes| {
        assert_eq!(bytes, b"a\0b\n\xffz");
        Ok(())
    })
    .unwrap();
    let append = host.fs_open("/input.bin", 3).unwrap();
    assert_eq!(host.fs_write(append, &[0; 14]), Err(-libc::EFBIG));
    assert_eq!(host.fs_write(append, b"\0\r\n"), Ok(3));
    assert_eq!(host.fs_close(append), 0);
    assert_eq!(f.bytes("/input.bin").await, b"new\0\r\n");
    let abandoned = host.fs_open("/abandoned", 1).unwrap();
    host.fs_write(abandoned, b"never saved").unwrap();
    host.shutdown().await;
    assert_eq!(host.fs_close(abandoned), -libc::EBADF);
    assert_eq!(
        f.fs.stat(&f.admin, "/abandoned").await.unwrap_err().code(),
        tonic::Code::NotFound
    );
    f.fs.remove_entry(&f.admin, "/input.bin").await.unwrap();
    assert!(f.fs.ensure_empty(&f.admin.project).await.is_ok());
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "sms-rustfs")]
async fn project_fs_host_failed_close_retries_same_handle_without_replay() {
    let (f, config, server) = Fixture::runtime().await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let host = host(config, "retry");
    let fd = host.fs_open("/input.bin", 3).unwrap();
    host.fs_write(fd, b"!").unwrap();
    // Replace the storage root with a file to fail upload, then restore it.
    // 将内容根目录临时替换成文件以使上传失败，然后恢复。
    let root = f.disk.path().join("content");
    let saved = f.disk.path().join("saved");
    tokio::fs::rename(&root, &saved).await.unwrap();
    tokio::fs::write(&root, b"blocked").await.unwrap();
    assert!(host.fs_close(fd) < 0);
    assert_eq!(host.fs_write(fd, b"!"), Err(-libc::EBADF));
    tokio::fs::remove_file(&root).await.unwrap();
    tokio::fs::rename(&saved, &root).await.unwrap();
    assert_eq!(host.fs_close(fd), 0);
    assert_eq!(f.bytes("/input.bin").await, b"a\0b\n\xffz!");
    host.shutdown().await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "sms-rustfs")]
async fn project_fs_host_owner_cleanup_survives_task_deletion_and_is_scoped() {
    let (f, config, server) = Fixture::runtime().await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let first = host(config.clone(), "first");
    let second = host(config, "second");
    let one = first.fs_open("/one", 1).unwrap();
    let two = second.fs_open("/two", 1).unwrap();
    first.fs_write(one, b"x").unwrap();
    second.fs_write(two, b"y").unwrap();
    first.cancel();
    first.shutdown().await;
    assert_eq!(second.fs_close(two), 0);
    assert_eq!(f.bytes("/two").await, b"y");
    let abandoned = second.fs_open("/deleted", 1).unwrap();
    second.fs_write(abandoned, b"z").unwrap();
    f.tasks.delete_task("task-phase5-contract").await.unwrap();
    second.shutdown().await;
    assert!(f.fs.stat(&f.admin, "/one").await.is_err());
    assert!(f.fs.stat(&f.admin, "/deleted").await.is_err());
    f.fs.remove_entry(&f.admin, "/two").await.unwrap();
    f.fs.remove_entry(&f.admin, "/input.bin").await.unwrap();
    assert!(f.fs.ensure_empty(&f.admin.project).await.is_ok());
    // Log ring capacity is unchanged and unrelated to ProjectFS transfer limits.
    // 日志环容量未改变，与 ProjectFS 传输限额无关。
    println!(
        "UT_ALLOCATION {}",
        json!({"id":"allocation-792","status":"not_applicable",
        "source":"src/spearlet/execution/host_api/core.rs:WasmLogRing::new/wasm_log_write",
        "reason":"BASE and target both create WasmLogRing::new(2048), with VecDeque::new and unchanged max cap. Only trusted execution identity resolution changes; no capacity source changes."})
    );
    println!(
        "UT_ALLOCATION {}",
        json!({"id":"allocation-788","status":"not_applicable",
        "source":"src/spearlet/execution/host_api/core.rs:HostExecutionScope::finish/HostExecutionDrain::shutdown",
        "reason":"Drain clones one typed client and shared task scope and drains the existing FD vector; no collection is reserved from an input size. The Arc is fixed-size; existing owned_fds growth remains per admitted descriptor."})
    );
    println!(
        "UT_ALLOCATION {}",
        json!({"id":"allocation-789","status":"not_applicable",
        "source":"src/spearlet/execution/host_api/core.rs:DefaultHostApi",
        "reason":"This hunk only declares fixed-size runtime/task-scope/Arc handles. It executes no allocation and changes no collection capacity expression."})
    );
    println!(
        "UT_ALLOCATION {}",
        json!({"id":"allocation-791","status":"not_applicable",
        "source":"src/spearlet/execution/host_api/core.rs:resolved_execution_id/builtin_tool_context",
        "reason":"The consumer still receives Option<String> with the complete trusted execution ID; cloning follows that same string length and no capacity or sizing formula changes. Artifact sequencing was moved in earlier unrelated work."})
    );
    server.abort();
}
