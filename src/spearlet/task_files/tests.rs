//! Exercise trusted client inputs and the shared local registry.
//! 验证可信客户端实参与共享本地注册表。
use super::*;
use runtime::{LocalWriteSession, LocalWriteState};
use serde_json::json;

#[tokio::test]
async fn clients_share_execution_state_without_copying_buffers() {
    let config = SpearletConfig::default();
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 2));
    let first =
        TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime.clone()).unwrap();
    let second =
        TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime.clone()).unwrap();
    assert!(Arc::ptr_eq(&first.owner, &second.owner));
    assert!(Arc::ptr_eq(&first.runtime, &second.runtime));
    assert_eq!(
        first.identity,
        FsIdentity {
            principal: Some(fs_identity::Principal::TaskId("task".into())),
            owner: "owner".into(),
        }
    );
    let write = Arc::new(LocalWriteSession::new(
        FsWriteHandle {
            identity: Some(first.identity.clone()),
            project_id: "project".into(),
            write_id: "id".into(),
        },
        first.endpoint.clone(),
        buffer::Buffer::new(runtime.budget.clone(), 8),
        runtime.admit(&first.owner).unwrap(),
        first.owner.clone(),
    ));
    runtime.insert(write.clone()).unwrap();
    assert_eq!(
        second
            .write("id", 0, b"data".to_vec())
            .await
            .unwrap()
            .next_offset,
        4
    );
    let frozen = write.freeze().unwrap();
    assert_eq!(frozen.bytes.as_ref(), b"data");
    assert_eq!(
        second
            .write("id", 4, b"x".to_vec())
            .await
            .unwrap_err()
            .code(),
        tonic::Code::FailedPrecondition
    );
    assert!(matches!(*write.state.lock(), LocalWriteState::Frozen(_)));
    println!(
        "UT_ALLOCATION {}",
        json!({
            "id":"allocation-184", "status":"not_applicable",
            "source":"src/spearlet/task_files.rs:TaskFilesClient::new; src/spearlet/task_files/runtime.rs:execution",
            "reason":"Arc cloning shares the existing runtime and execution state. Endpoint/task/owner String copies follow their own complete strings. The bounded retained owner registry grows per actual identity and never reserves from buffer quotas."
        })
    );
}

fn staged(client: &TaskFilesClient, id: &str) -> Arc<LocalWriteSession> {
    Arc::new(LocalWriteSession::new(
        FsWriteHandle {
            identity: Some(client.identity.clone()),
            project_id: "project".into(),
            write_id: id.into(),
        },
        client.endpoint.clone(),
        buffer::Buffer::new(client.runtime.budget.clone(), 8),
        client.runtime.admit(&client.owner).unwrap(),
        client.owner.clone(),
    ))
}

/// Empty bases avoid RPCs; invalid limits fail before any buffer reservation.
/// 空基础内容不发 RPC，无效限制在预留缓冲配额前失败。
#[tokio::test]
async fn append_base_checks_limits_without_allocating_or_connecting() {
    let config = SpearletConfig::default();
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let client =
        TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime.clone()).unwrap();
    let handle = FsWriteHandle::default();
    let empty = client.load_append_base(&handle, 0, 8, 65536).await.unwrap();
    assert_eq!(empty.as_ref(), b"");
    assert_eq!(empty.capacity(), 0);
    for (size, chunk, code, message) in [
        (9, 0, tonic::Code::OutOfRange, "EFBIG"),
        (
            0,
            0,
            tonic::Code::FailedPrecondition,
            "Invalid transfer limit",
        ),
    ] {
        let error = client
            .load_append_base(&handle, size, 8, chunk)
            .await
            .unwrap_err();
        assert_eq!(error.code(), code);
        assert_eq!(error.message(), message);
        assert_eq!(runtime.used_bytes(), 0);
    }
}

/// COMMITTED keeps handle admission, while frozen byte clones own their budget separately.
/// COMMITTED 保留句柄名额，冻结字节克隆独立持有缓冲配额。
#[tokio::test]
async fn committed_admission_and_last_body_reservation_have_distinct_lifetimes() {
    let config = SpearletConfig::default();
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 1));
    let client =
        TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime.clone()).unwrap();
    let write = staged(&client, "owned");
    runtime.insert(write.clone()).unwrap();
    client
        .write("owned", 0, b"\0\xff\r\n".to_vec())
        .await
        .unwrap();
    let frozen = write.freeze().unwrap();
    let body = frozen.bytes.clone();
    let entry = FsEntry {
        id: "node".into(),
        ..Default::default()
    };
    *write.state.lock() = LocalWriteState::Committed(entry.clone());
    drop(frozen);
    let error = runtime.admit(&client.owner).unwrap_err();
    assert_eq!(error.code(), tonic::Code::ResourceExhausted);
    assert_eq!(error.message(), "Execution write handle limit exceeded");
    runtime.remove("owned");
    assert!(matches!(&*write.state.lock(), LocalWriteState::Committed(saved) if saved == &entry));
    assert_eq!(runtime.used_bytes(), 4);
    drop(write);
    let admission = runtime.admit(&client.owner).unwrap();
    assert_eq!(body.as_ref(), b"\0\xff\r\n");
    assert_eq!(runtime.used_bytes(), 4);
    drop(body);
    assert_eq!(runtime.used_bytes(), 0);
    drop(admission);
}

#[tokio::test]
async fn owner_collection_capacity_ignores_unrelated_handles() {
    for (variant, total) in [("control", 1), ("stress", 8)] {
        let config = SpearletConfig::default();
        let runtime = Arc::new(ProjectFilesRuntime::new(64, 16));
        let client =
            TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime.clone())
                .unwrap();
        runtime.insert(staged(&client, "owned")).unwrap();
        let mut writers = vec![client.clone()];
        for index in 1..total {
            let other = TaskFilesClient::new(
                Some(&config),
                Some("task"),
                Some(&format!("other-{index}")),
                runtime.clone(),
            )
            .unwrap();
            runtime
                .insert(staged(&other, &format!("id-{index}")))
                .unwrap();
            writers.push(other);
        }
        let demand = writers
            .iter()
            .filter(|writer| {
                writer.identity == client.identity && writer.endpoint == client.endpoint
            })
            .count();
        let sizing = writers.len();
        let selected = runtime.owner(&client.identity, &client.endpoint);
        for id in ["allocation-186", "allocation-217", "allocation-232"] {
            println!(
                "UT_ALLOCATION {}",
                json!({
                    "id":id, "variant":variant,
                    "test":format!("owner_collection_capacity_ignores_unrelated_handles/{variant}"),
                    "demand":demand, "sizing":sizing, "metric":"capacity",
                    "observed":selected.capacity(), "status":"completed"
                })
            );
        }
        assert_eq!(selected.len(), demand);
        // Vec's minimum non-ZST growth is four; unrelated entries must not reserve space.
        // Vec 非零大小元素的最小增长为四，无关条目不应占用预留容量。
        assert!(selected.capacity() <= 4);
        assert_eq!(selected[0].handle.write_id, "owned");
    }
}

#[tokio::test]
async fn cleanup_fences_pending_opens_and_retains_failed_project_identity() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut config = SpearletConfig::default();
    config.sms_grpc_addr = listener.local_addr().unwrap().to_string();
    drop(listener);
    let runtime = Arc::new(ProjectFilesRuntime::new(8, 2));
    let client =
        TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime.clone()).unwrap();
    let pending = staged(&client, "pending");
    let opened = staged(&client, "opened");
    runtime.insert(opened.clone()).unwrap();
    client.owner.projects.lock().insert("project".into());
    assert!(client.abort_owner().await.is_err());
    assert!(client.owner.projects.lock().contains("project"));
    assert!(matches!(*opened.state.lock(), LocalWriteState::Aborted));
    assert!(runtime.owner(&client.identity, &client.endpoint).is_empty());
    assert_eq!(
        runtime.insert(pending).unwrap_err().code(),
        tonic::Code::Cancelled
    );
    assert_eq!(
        client
            .open("/new", FsOpenMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Cancelled
    );
    let owner = Arc::downgrade(&client.owner);
    drop(opened);
    drop(client);
    let retry = TaskFilesClient::new(Some(&config), Some("task"), Some("owner"), runtime).unwrap();
    assert!(Arc::ptr_eq(&owner.upgrade().unwrap(), &retry.owner));
    assert_eq!(
        *retry.owner.projects.lock(),
        BTreeSet::from(["project".into()])
    );
    assert!(retry.abort_owner().await.is_err());
    assert_eq!(
        retry
            .open("/late", FsOpenMode::Create, None)
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Cancelled
    );
}
