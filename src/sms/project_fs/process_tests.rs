//! Real OS processes own separate production runtimes against one SMS authority.
//! 真实 OS 进程分别持有生产 runtime，连接同一 SMS 权威。
use super::{
    process_backend::{self as backend, TestRpcServer},
    process_support::{self as control, Operation, TestWorkerProcess},
    service::ProjectFileSystem,
    types::FsAccessContext,
    write_session::WriteState,
};
use crate::proto::sms::{FsOpenMode, Task, TaskStatus};
use tonic::Code;

const TEST: &str = "sms::project_fs::process_tests::distributed_writes_across_processes";

#[tokio::test]
#[ignore = "Requires isolated Docker RustFS / 需要隔离 Docker RustFS"]
async fn distributed_writes_across_processes() {
    if let Ok(address) = std::env::var(control::CONTROL) {
        control::worker(&address).await;
    } else if let Ok(endpoint) = std::env::var(backend::ENDPOINT) {
        exercise(&endpoint).await;
    } else {
        backend::isolated(TEST).await;
    }
}

async fn bytes(fs: &ProjectFileSystem, access: &FsAccessContext, path: &str) -> Vec<u8> {
    let read = fs.open(access, path, "read", None).await.unwrap();
    let bytes = fs.read(access, &read.handle_id, 0, 32).await.unwrap();
    fs.close_read(access, &read.handle_id).await.unwrap();
    bytes.to_vec()
}

async fn exercise(endpoint: &str) {
    backend::bucket(endpoint).await;
    let disk = tempfile::tempdir().unwrap();
    let (fs, tasks) = backend::authority(disk.path(), endpoint).await;
    let project = fs.projects.create("processes", "", "").await.unwrap();
    let admin = fs
        .resolve_access_context(&project.project_id, "", "admin")
        .await
        .unwrap();
    fs.settings(&admin, Some(true)).await.unwrap();
    for id in ["task-a", "task-b"] {
        tasks
            .upsert_task(&Task {
                task_id: id.into(),
                project_id: project.project_id.clone(),
                status: TaskStatus::Registered as i32,
                ..Default::default()
            })
            .await
            .unwrap();
    }
    let server = TestRpcServer::start(fs.clone()).await;
    let mut a = TestWorkerProcess::spawn(TEST, &server.address, "task-a", "owner-a").await;
    let mut b = TestWorkerProcess::spawn(TEST, &server.address, "task-b", "owner-b").await;
    let seed = a.open("/file", FsOpenMode::Create, None).await;
    a.write(&seed, 0, b"\0\xff\r\n").await;
    let original = a.call(Operation::Close(seed)).await.success();
    let left = a.open("/file", FsOpenMode::Append, Some(1)).await;
    let right = b.open("/file", FsOpenMode::Append, Some(1)).await;
    a.write(&left, 4, b"A").await;
    b.write(&right, 4, b"B").await;
    fs.move_entry(&admin, "/file", "/renamed").await.unwrap();

    // Saturate A locally while B can still commit a different file.
    // A 的本地配额耗尽时，B 仍能提交另一文件。
    let quota = a.open("/quota", FsOpenMode::Create, None).await;
    assert_eq!(
        a.call(Operation::Write(quota.clone(), 0, vec![7; 12]))
            .await
            .code,
        Some(Code::ResourceExhausted as i32)
    );
    a.write(&quota, 0, &[7; 11]).await;
    let fourth = a.open("/fourth", FsOpenMode::Create, None).await;
    assert_eq!(
        a.call(Operation::Open(
            "/fifth".into(),
            FsOpenMode::Create as i32,
            None
        ))
        .await
        .code,
        Some(Code::ResourceExhausted as i32)
    );
    assert_eq!(
        a.call(Operation::Write(fourth, 0, vec![1])).await.code,
        Some(Code::ResourceExhausted as i32)
    );
    let independent = b.open("/independent", FsOpenMode::Create, None).await;
    b.write(&independent, 0, b"ok\n").await;
    b.call(Operation::Close(independent)).await.success();
    assert_eq!(bytes(&fs, &admin, "/independent").await, b"ok\n");

    // Both sessions exist before either close, with the same base revision.
    // 两个会话均在 close 前建立，并共享相同基础版本。
    let (l, r) = tokio::join!(
        a.call(Operation::Close(left.clone())),
        b.call(Operation::Close(right.clone()))
    );
    assert_eq!(
        usize::from(l.code.is_none()) + usize::from(r.code.is_none()),
        1
    );
    let (winner, expected) = if l.code.is_none() {
        assert_eq!(r.code, Some(Code::Aborted as i32));
        (l.success(), b"\0\xff\r\nA".as_slice())
    } else {
        assert_eq!(l.code, Some(Code::Aborted as i32));
        (r.success(), b"\0\xff\r\nB".as_slice())
    };
    assert_eq!(winner["id"], original["id"]);
    assert_eq!(winner["path"], "/renamed");
    assert_eq!(winner["content_revision"], 2);
    assert_eq!(bytes(&fs, &admin, "/renamed").await, expected);
    let access_a = fs
        .resolve_access_context("", "task-a", "owner-a")
        .await
        .unwrap();
    let access_b = fs
        .resolve_access_context("", "task-b", "owner-b")
        .await
        .unwrap();
    let states = [
        fs.write_status(&access_a, &left).await.unwrap().state,
        fs.write_status(&access_b, &right).await.unwrap().state,
    ];
    assert_eq!(
        states
            .iter()
            .filter(|s| matches!(s, WriteState::Committed { .. }))
            .count(),
        1
    );
    assert_eq!(
        states
            .iter()
            .filter(|s| matches!(s, WriteState::Conflict))
            .count(),
        1
    );

    // Owner cancellation discards only unpublished local bytes.
    // owner 取消仅丢弃尚未发布的本地字节。
    a.call(Operation::Cancel).await.success();
    assert_eq!(
        fs.write_status(&access_a, &quota).await.unwrap().state,
        WriteState::Aborted
    );
    assert_eq!(
        fs.stat(&admin, "/quota").await.unwrap_err().code(),
        Code::NotFound
    );
    a.crash().await;
    let pending = b.open("/lost", FsOpenMode::Create, None).await;
    b.write(&pending, 0, b"lost").await;
    b.crash().await;
    let mut replacement =
        TestWorkerProcess::spawn(TEST, &server.address, "task-b", "owner-b").await;
    assert_eq!(
        replacement
            .call(Operation::Close(pending.clone()))
            .await
            .code,
        Some(Code::NotFound as i32)
    );
    assert_eq!(
        fs.stat(&admin, "/lost").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        fs.write_status(&access_b, &pending).await.unwrap().state,
        WriteState::Open
    );
    let fresh = replacement.open("/fresh", FsOpenMode::Create, None).await;
    replacement.write(&fresh, 0, b"fresh\n").await;
    replacement.call(Operation::Close(fresh)).await.success();
    replacement.crash().await;

    // Release the sole authority before reopening its actual RocksDB directory.
    // 释放唯一权威后，重新打开其真实 RocksDB 目录。
    server.shutdown().await;
    drop(tasks);
    drop(fs);
    let (fs, _) = backend::authority(disk.path(), endpoint).await;
    assert_eq!(bytes(&fs, &admin, "/renamed").await, expected);
    assert_eq!(bytes(&fs, &admin, "/fresh").await, b"fresh\n");
    assert_eq!(
        fs.write_status(&access_a, &left).await.unwrap().state,
        states[0]
    );
    assert_eq!(
        fs.write_status(&access_b, &right).await.unwrap().state,
        states[1]
    );
    assert_eq!(
        fs.write_status(&access_a, &quota).await.unwrap().state,
        WriteState::Aborted
    );
    let abandoned = fs.write_status(&access_b, &pending).await.unwrap();
    fs.expire_writes(abandoned.expires_at_ms).await.unwrap();
    assert_eq!(
        fs.write_status(&access_b, &pending).await.unwrap().state,
        WriteState::Expired
    );
    assert_eq!(
        fs.stat(&admin, "/lost").await.unwrap_err().code(),
        Code::NotFound
    );
}
