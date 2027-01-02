//! Real RPC deadline and retry tests with deterministic storage pauses/failures.
//! 真实 RPC 截止时间与重试测试，使用确定性的存储暂停及故障。
use super::test_kv::ObservedKv;
use crate::{
    proto::sms::{project_file_system_service_server::ProjectFileSystemServiceServer, FsOpenMode},
    sms::project_fs::{
        content::ReadPause, test_support::Fixture, types::FsAccessContext,
        write_session::WriteState, ProjectFsRpc,
    },
    spearlet::{
        config::SpearletConfig,
        task_files::{ProjectFilesRuntime, TaskFilesClient},
    },
};
use std::{
    collections::BTreeSet,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use tonic::Code;

struct Rpc {
    config: SpearletConfig,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Rpc {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn fixture() -> (
    Fixture,
    Arc<ObservedKv>,
    Arc<ReadPause>,
    FsAccessContext,
    Rpc,
) {
    let kv = Arc::new(ObservedKv::default());
    let mut f = Fixture::with_kv(kv.clone(), 16, 16).await;
    let pause = Arc::new(ReadPause::default());
    Arc::get_mut(&mut Arc::get_mut(&mut f.fs).unwrap().sms)
        .unwrap()
        .content
        .read_pause = Some(pause.clone());
    let mut access = f.task(&f.admin.project, "task").await;
    access.owner = "owner".into();
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    f.create("/base", b"\0\xff\r\n").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = SpearletConfig {
        sms_grpc_addr: listener.local_addr().unwrap().to_string(),
        ..Default::default()
    };
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    let task = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(ProjectFileSystemServiceServer::new(rpc))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    (f, kv, pause, access, Rpc { config, task })
}

fn client(rpc: &Rpc, runtime: &Arc<ProjectFilesRuntime>, owner: &str) -> TaskFilesClient {
    TaskFilesClient::new(
        Some(&rpc.config),
        Some("task"),
        Some(owner),
        runtime.clone(),
    )
    .unwrap()
}

async fn released(runtime: &ProjectFilesRuntime) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while runtime.available_handles_for_test() != 1 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(runtime.used_bytes(), 0);
}

#[tokio::test]
async fn absolute_open_deadline_covers_settings_and_releases_admission() {
    // A connected TCP socket without an HTTP/2 peer keeps Settings pending.
    // TCP 已连接但没有 HTTP/2 对端，使 Settings 持续等待。
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = SpearletConfig {
        sms_grpc_addr: listener.local_addr().unwrap().to_string(),
        ..Default::default()
    };
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let client =
        TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime.clone()).unwrap();
    let opening = client.open_aged_for_test("/new", FsOpenMode::Create, Duration::from_secs(3599));
    tokio::pin!(opening);
    tokio::select! {
        result = &mut opening => panic!("Settings finished before TCP acceptance: {result:?}"),
        accepted = listener.accept() => {
            let _connection = accepted.unwrap().0;
            let error = tokio::time::timeout(Duration::from_secs(3), &mut opening).await.unwrap().unwrap_err();
            assert_eq!(error.code(), Code::DeadlineExceeded);
            assert_eq!(error.message(), "Local write open deadline exceeded");
        }
    }
    released(&runtime).await;
    assert!(client.pending_projects_for_test().is_empty());
    for id in ["allocation-216", "allocation-231"] {
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":id, "status":"not_applicable",
                "source":"src/spearlet/task_files.rs:open; src/spearlet/task_files/write.rs:open_admitted/begin_local; src/spearlet/task_files/buffer.rs:Buffer::new/write",
                "reason":"Mode dispatch and the fixed deadline allocate no collection capacity. Buffer::new uses Vec::new; write reserves only actual received bytes. The file maximum is a rejection bound, not a sizing source."
            })
        );
    }
}

#[tokio::test]
async fn pending_append_deadline_aborts_session_without_publishing() {
    let (f, _, pause, access, rpc) = fixture().await;
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let writer = client(&rpc, &runtime, "owner");
    pause.enabled.store(true, Ordering::Release);
    let opening = tokio::spawn(async move {
        writer
            .open_aged_for_test("/base", FsOpenMode::Append, Duration::from_secs(3598))
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), pause.entered.notified())
        .await
        .unwrap();
    let ids = f.fs.repo.owner_writes(&access).await.unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(runtime.available_handles_for_test(), 0);
    let error = tokio::time::timeout(Duration::from_secs(5), opening)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code(), Code::DeadlineExceeded);
    assert_eq!(error.message(), "Local write open deadline exceeded");
    released(&runtime).await;
    assert_eq!(
        f.fs.write_status(&access, &ids[0]).await.unwrap().state,
        WriteState::Aborted
    );
    pause.resume.notify_one();
    assert_eq!(f.bytes("/base").await, b"\0\xff\r\n");
    let independent = client(&rpc, &runtime, "independent");
    let opened = independent
        .open("/independent", FsOpenMode::Create, None)
        .await
        .unwrap();
    independent.abort(&opened.handle_id).await.unwrap();
}

#[tokio::test]
async fn cancelling_pending_append_remains_fenced_after_client_recreation() {
    let (f, _, pause, access, rpc) = fixture().await;
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let writer = client(&rpc, &runtime, "owner");
    pause.enabled.store(true, Ordering::Release);
    let pending = writer.clone();
    let opening =
        tokio::spawn(async move { pending.open("/base", FsOpenMode::Append, None).await });
    tokio::time::timeout(Duration::from_secs(2), pause.entered.notified())
        .await
        .unwrap();
    let id = f.fs.repo.owner_writes(&access).await.unwrap().remove(0);
    writer.abort_owner().await.unwrap();
    assert_eq!(opening.await.unwrap().unwrap_err().code(), Code::Cancelled);
    released(&runtime).await;
    drop(writer);
    let retry = client(&rpc, &runtime, "owner");
    retry.abort_owner().await.unwrap();
    assert_eq!(
        retry
            .open("/late", FsOpenMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    assert_eq!(
        f.fs.write_status(&access, &id).await.unwrap().state,
        WriteState::Aborted
    );
    pause.resume.notify_one();
    assert_eq!(f.bytes("/base").await, b"\0\xff\r\n");
}

#[tokio::test]
async fn reconstructed_client_retries_failed_cleanup_and_preserves_successful_read_cleanup() {
    let (f, kv, _, access, rpc) = fixture().await;
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let writer = client(&rpc, &runtime, "owner");
    let write = writer
        .open("/lost", FsOpenMode::Create, None)
        .await
        .unwrap();
    writer
        .write(&write.handle_id, 0, b"lost".to_vec())
        .await
        .unwrap();
    let read = writer.open("/base", FsOpenMode::Read, None).await.unwrap();
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        writer.abort_owner().await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        writer.read(&read.handle_id, 0, 1).await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        writer.pending_projects_for_test(),
        BTreeSet::from([access.project.clone()])
    );
    released(&runtime).await;
    drop(writer);
    kv.reject.store(false, Ordering::Release);
    let retry = client(&rpc, &runtime, "owner");
    assert_eq!(
        retry.pending_projects_for_test(),
        BTreeSet::from([access.project.clone()])
    );
    retry.abort_owner().await.unwrap();
    assert!(retry.pending_projects_for_test().is_empty());
    assert_eq!(
        f.fs.write_status(&access, &write.handle_id)
            .await
            .unwrap()
            .state,
        WriteState::Aborted
    );
    assert_eq!(
        retry
            .open("/late", FsOpenMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    assert_eq!(
        f.fs.stat(&f.admin, "/lost").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(f.bytes("/base").await, b"\0\xff\r\n");
}

/// A rejected AbortWrite must remain a write retry across short-lived clients.
/// AbortWrite 被拒绝后，跨短生命周期客户端的重试仍必须取消同一写会话。
#[tokio::test]
async fn single_abort_retries_the_write_after_remote_rejection() {
    let (f, kv, _, access, rpc) = fixture().await;
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let writer = client(&rpc, &runtime, "owner");
    let write = writer
        .open("/lost", FsOpenMode::Create, None)
        .await
        .unwrap();
    writer
        .write(&write.handle_id, 0, b"lost".to_vec())
        .await
        .unwrap();
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        writer.abort(&write.handle_id).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    assert_eq!(runtime.used_bytes(), 0);
    assert_eq!(runtime.available_handles_for_test(), 0);
    assert_eq!(
        writer
            .write(&write.handle_id, 0, b"late".to_vec())
            .await
            .unwrap_err()
            .code(),
        Code::Cancelled
    );
    assert_eq!(
        writer.close(&write.handle_id, 1).await.unwrap_err().code(),
        Code::Cancelled
    );
    assert_eq!(
        writer
            .open("/extra", FsOpenMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        Code::ResourceExhausted
    );
    assert_eq!(
        f.fs.write_status(&access, &write.handle_id)
            .await
            .unwrap()
            .state,
        WriteState::Open
    );
    drop(writer);
    kv.reject.store(false, Ordering::Release);
    let retry = client(&rpc, &runtime, "owner");
    retry.abort(&write.handle_id).await.unwrap();
    assert_eq!(
        f.fs.write_status(&access, &write.handle_id)
            .await
            .unwrap()
            .state,
        WriteState::Aborted
    );
    released(&runtime).await;
    assert_eq!(
        f.fs.stat(&f.admin, "/lost").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(f.bytes("/base").await, b"\0\xff\r\n");
}

/// Owner cleanup can take over a failed single abort of an uploaded append.
/// owner 清理可接管已上传追加写的单句柄取消失败。
#[tokio::test]
async fn owner_cleanup_finishes_a_pending_single_abort() {
    let (f, kv, _, access, rpc) = fixture().await;
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let writer = client(&rpc, &runtime, "owner");
    let write = writer
        .open("/base", FsOpenMode::Append, None)
        .await
        .unwrap();
    writer
        .write(&write.handle_id, 4, b"tail".to_vec())
        .await
        .unwrap();
    writer.prepare_for_test(&write.handle_id).await;
    kv.reject.store(true, Ordering::Release);
    assert_eq!(
        writer.abort(&write.handle_id).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    assert!(matches!(
        f.fs.write_status(&access, &write.handle_id)
            .await
            .unwrap()
            .state,
        WriteState::Prepared { .. }
    ));
    assert_eq!(runtime.used_bytes(), 0);
    assert_eq!(runtime.available_handles_for_test(), 0);
    drop(writer);
    kv.reject.store(false, Ordering::Release);
    client(&rpc, &runtime, "owner").abort_owner().await.unwrap();
    released(&runtime).await;
    assert_eq!(
        f.fs.write_status(&access, &write.handle_id)
            .await
            .unwrap()
            .state,
        WriteState::Aborted
    );
    assert_eq!(f.bytes("/base").await, b"\0\xff\r\n");
}

/// Dropping an in-flight abort does not discard its retry identity.
/// 丢弃在途取消请求不能丢失重试身份。
#[tokio::test]
async fn single_abort_retries_after_its_future_is_dropped() {
    let (f, kv, _, access, rpc) = fixture().await;
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let writer = client(&rpc, &runtime, "owner");
    let write = writer
        .open("/lost", FsOpenMode::Create, None)
        .await
        .unwrap();
    writer
        .write(&write.handle_id, 0, b"lost".to_vec())
        .await
        .unwrap();
    kv.pause.store(true, Ordering::Release);
    let request = writer.clone();
    let id = write.handle_id.clone();
    let aborting = tokio::spawn(async move { request.abort(&id).await });
    tokio::time::timeout(Duration::from_secs(2), kv.entered.notified())
        .await
        .unwrap();
    aborting.abort();
    assert!(aborting.await.unwrap_err().is_cancelled());
    assert_eq!(runtime.used_bytes(), 0);
    assert_eq!(runtime.available_handles_for_test(), 0);
    drop(writer);
    kv.resume.notify_one();
    tokio::time::timeout(
        Duration::from_secs(2),
        client(&rpc, &runtime, "owner").abort(&write.handle_id),
    )
    .await
    .unwrap()
    .unwrap();
    released(&runtime).await;
    assert_eq!(
        f.fs.write_status(&access, &write.handle_id)
            .await
            .unwrap()
            .state,
        WriteState::Aborted
    );
    assert_eq!(
        f.fs.stat(&f.admin, "/lost").await.unwrap_err().code(),
        Code::NotFound
    );
}
