//! Public controls exercise real RPC/HTTP adapters and durable storage.
//! 公开控制验证真实 RPC/HTTP 适配器与持久存储。
use super::commit_test_support::TestUploadServer;
use crate::{
    proto::sms::{
        fs_identity::Principal, project_file_system_service_server::ProjectFileSystemService, *,
    },
    sms::project_fs::{
        test_support::Fixture, transport_test_support::HttpTestHarness, write_session::FrozenUpload,
        ProjectFsRpc,
    },
};
use axum::{
    body::Body,
    http::{Request as HttpRequest, StatusCode},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tonic::{Code, Request};
use tower::ServiceExt;

fn identity(f: &Fixture) -> Option<FsIdentity> {
    Some(FsIdentity {
        principal: Some(Principal::ProjectId(f.admin.project.clone())),
        owner: f.admin.owner.clone(),
    })
}

fn begin(f: &Fixture, path: &str, mode: FsOpenMode) -> FsBeginWriteRequest {
    FsBeginWriteRequest {
        identity: identity(f),
        write_id: uuid::Uuid::new_v4().to_string(),
        path: path.into(),
        mode: mode as i32,
        expected_content_revision: None,
    }
}

fn handle(f: &Fixture, id: String) -> FsWriteHandle {
    FsWriteHandle {
        identity: identity(f),
        project_id: f.admin.project.clone(),
        write_id: id,
    }
}

#[tokio::test]
async fn public_controls_validate_capability_ids_owner_and_frozen_specification() {
    let mut f = Fixture::new().await;
    // Explicitly remove the fixture backend to verify fail-closed admission.
    // 显式移除夹具后端，验证准入失败关闭。
    let uploads = Arc::get_mut(&mut Arc::get_mut(&mut f.fs).unwrap().sms)
        .unwrap()
        .uploads
        .take();
    let req = begin(&f, "/file", FsOpenMode::Create);
    assert_eq!(
        ProjectFsRpc(f.fs.sms.clone())
            .begin_write(Request::new(req.clone()))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    Arc::get_mut(&mut Arc::get_mut(&mut f.fs).unwrap().sms)
        .unwrap()
        .uploads = uploads;
    let _server = TestUploadServer::install(&mut f).await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    for invalid in [
        "bad".to_string(),
        uuid::Uuid::new_v4().to_string().to_uppercase(),
    ] {
        let mut bad = req.clone();
        bad.write_id = invalid;
        assert_eq!(
            rpc.begin_write(Request::new(bad)).await.unwrap_err().code(),
            Code::InvalidArgument
        );
    }
    let opened = rpc
        .begin_write(Request::new(req))
        .await
        .unwrap()
        .into_inner();
    let h = handle(&f, opened.write_id);
    let mut foreign = h.clone();
    foreign.identity.as_mut().unwrap().owner = "other".into();
    assert_eq!(
        rpc.get_write_status(Request::new(foreign))
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    let mut foreign = h.clone();
    foreign.project_id = uuid::Uuid::new_v4().to_string();
    assert_eq!(
        rpc.abort_write(Request::new(foreign))
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    let mut spec = FsPrepareUploadRequest {
        handle: Some(h.clone()),
        size: 3,
        sha256: vec![7; 31],
        content_type: "application/octet-stream".into(),
    };
    assert_eq!(
        rpc.prepare_upload(Request::new(spec.clone()))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    spec.sha256.push(7);
    let prepared = rpc
        .prepare_upload(Request::new(spec.clone()))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        prepared.session.unwrap().state,
        FsWriteState::Prepared as i32
    );
    assert_eq!(prepared.ticket.unwrap().headers["if-none-match"], "*");
    spec.size += 1;
    assert_eq!(
        rpc.prepare_upload(Request::new(spec))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
    assert_eq!(
        rpc.renew_write(Request::new(h.clone()))
            .await
            .unwrap()
            .into_inner()
            .state,
        FsWriteState::Prepared as i32
    );
    assert_eq!(
        rpc.abort_write(Request::new(h))
            .await
            .unwrap()
            .into_inner()
            .state,
        FsWriteState::Aborted as i32
    );
}

#[tokio::test]
async fn public_controls_cleanup_deleted_tasks_without_granting_foreign_access() {
    let mut f = Fixture::new().await;
    let _server = TestUploadServer::install(&mut f).await;
    f.fs.settings(&f.admin, Some(true)).await.unwrap();
    let task = f.task(&f.admin.project, "deleted-task").await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    let mut req = begin(&f, "/pending", FsOpenMode::Create);
    req.identity = Some(FsIdentity {
        principal: Some(Principal::TaskId("deleted-task".into())),
        owner: task.owner,
    });
    let opened = rpc
        .begin_write(Request::new(req.clone()))
        .await
        .unwrap()
        .into_inner();
    f.tasks.delete_task("deleted-task").await.unwrap();
    let h = FsWriteHandle {
        identity: req.identity.clone(),
        project_id: opened.project_id.clone(),
        write_id: opened.write_id,
    };
    assert_eq!(
        rpc.get_write_status(Request::new(h.clone()))
            .await
            .unwrap()
            .into_inner()
            .state,
        FsWriteState::Open as i32
    );
    assert_eq!(
        rpc.renew_write(Request::new(h.clone()))
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    rpc.abort_write_owner(Request::new(FsWriteOwnerRequest {
        identity: req.identity,
        project_id: opened.project_id,
    }))
    .await
    .unwrap();
    assert_eq!(
        rpc.get_write_status(Request::new(h))
            .await
            .unwrap()
            .into_inner()
            .state,
        FsWriteState::Aborted as i32
    );
    assert_eq!(
        f.fs.stat(&f.admin, "/pending").await.unwrap_err().code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn public_append_reads_original_base_after_move_replace_and_gc() {
    let mut f = Fixture::new().await;
    let _server = TestUploadServer::install(&mut f).await;
    f.create("/file", b"\0\xff\r\n").await;
    let rpc = ProjectFsRpc(f.fs.sms.clone());
    let mut req = begin(&f, "/file", FsOpenMode::Append);
    req.expected_content_revision = Some(1);
    let opened = rpc
        .begin_write(Request::new(req))
        .await
        .unwrap()
        .into_inner();
    f.fs.move_entry(&f.admin, "/file", "/moved").await.unwrap();
    let replacement =
        f.fs.open(&f.admin, "/moved", "replace", None)
            .await
            .unwrap();
    f.fs.write(&f.admin, &replacement.handle_id, 0, b"new")
        .await
        .unwrap();
    f.fs.close(&f.admin, &replacement.handle_id).await.unwrap();
    assert_eq!(f.fs.collect_garbage().await.unwrap(), 0);
    let h = handle(&f, opened.write_id);
    let request = FsReadWriteBaseRequest {
        handle: Some(h.clone()),
        offset: 0,
        length: 65536,
    };
    assert_eq!(
        rpc.read_write_base(Request::new(request.clone()))
            .await
            .unwrap()
            .into_inner()
            .data,
        b"\0\xff\r\n"
    );
    let mut invalid = request.clone();
    invalid.length = 65537;
    assert_eq!(
        rpc.read_write_base(Request::new(invalid))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    let mut eof = request.clone();
    eof.offset = u64::MAX;
    assert!(rpc
        .read_write_base(Request::new(eof))
        .await
        .unwrap()
        .into_inner()
        .data
        .is_empty());
    rpc.abort_write(Request::new(h)).await.unwrap();
    assert_eq!(
        rpc.read_write_base(Request::new(request))
            .await
            .unwrap_err()
            .code(),
        Code::FailedPrecondition
    );
}

#[tokio::test]
async fn http_write_controls_use_metadata_only_and_return_uncached_tickets() {
    let mut f = Fixture::new().await;
    let server = TestUploadServer::install(&mut f).await;
    let harness = HttpTestHarness::with_fixture(f).await;
    let id = uuid::Uuid::new_v4().to_string();
    let opened = harness
        .json(
            "POST",
            "/writes",
            json!({"write_id":id,"path":"/file","mode":"create"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(opened["state"], 1);
    let data = b"\0\xff\r\n";
    let digest: [u8; 32] = Sha256::digest(data).into();
    let spec = json!({"size":data.len(),"sha256":digest,"content_type":"application/octet-stream"});
    let response = harness
        .router
        .clone()
        .oneshot(
            HttpRequest::builder()
                .method("POST")
                .uri(format!("{}/writes/{id}/prepare", harness.base()))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&spec).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    // Simulate object arrival separately; HTTP controls never carry these bytes.
    // 单独模拟对象到达，HTTP 控制请求绝不携带这些字节。
    harness
        .fixture
        .fs
        .content
        .put(&harness.fixture.admin.project, &id, data.to_vec().into())
        .await
        .unwrap();
    server.heads.objects.lock().unwrap().insert(
        id.clone(),
        FrozenUpload {
            size: data.len() as u64,
            sha256: digest,
            content_type: "application/octet-stream".into(),
        },
    );
    let committed = harness
        .json(
            "POST",
            &format!("/writes/{id}/commit"),
            json!(null),
            StatusCode::OK,
        )
        .await;
    assert_eq!(committed["size"], data.len());
    assert_eq!(harness.fixture.bytes("/file").await, data);
    assert_eq!(
        harness
            .json("GET", &format!("/writes/{id}"), json!(null), StatusCode::OK)
            .await["state"],
        3
    );
    assert_eq!(
        harness
            .json(
                "DELETE",
                &format!("/writes/{id}"),
                json!(null),
                StatusCode::OK
            )
            .await["state"],
        3
    );
    // Axum extraction errors are plain text, unlike application JSON errors.
    // Axum 提取错误使用纯文本，不同于应用层 JSON 错误。
    for (body, status) in [
        (
            json!({"write_id":uuid::Uuid::new_v4().to_string(),"path":"/bad","mode":"create","owner":"forged"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"write_id":uuid::Uuid::new_v4().to_string(),"path":"/bad","mode":"create","padding":"x".repeat(8192)}),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        harness
            .raw(
                "POST",
                &format!("{}/writes", harness.base()),
                serde_json::to_vec(&body).unwrap(),
                status,
            )
            .await;
    }
}
