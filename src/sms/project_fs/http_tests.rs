//! HTTP-to-gRPC filesystem contract tests / HTTP 到 gRPC 的文件系统契约测试。
use super::transport_test_support::HttpTestHarness;
use axum::http::StatusCode;
use serde_json::{json, Value};

#[cfg(not(feature = "sms-rustfs"))]
#[tokio::test]
async fn project_fs_http_without_upload_feature_keeps_reads_and_removed_routes() {
    let h = HttpTestHarness::new(16).await;
    h.fixture.create("/binary", b"\0\xff\r\n").await;
    let reader = h.open("/binary", "read").await;
    assert_eq!(
        h.raw(
            "GET",
            &format!("{}/handles/{reader}/data?offset=0&length=4", h.base()),
            vec![],
            StatusCode::OK
        )
        .await,
        b"\0\xff\r\n",
    );
    // The HTTP layer must expose unsupported uploads, not restore a byte relay.
    // HTTP 层必须明确返回不支持上传，不得恢复字节中转。
    let error = h
        .json(
            "POST",
            "/writes",
            json!({
                "write_id": uuid::Uuid::new_v4().to_string(), "path": "/new", "mode": "create",
            }),
            StatusCode::CONFLICT,
        )
        .await;
    assert_eq!(
        error,
        json!({
            "error": tonic::Code::FailedPrecondition.to_string(),
            "message": "Direct writes require an S3 backend and sms-rustfs",
        })
    );
    h.raw(
        "POST",
        &format!("{}/handles", h.base()),
        br#"{"path":"/new","mode":"create"}"#.to_vec(),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    h.raw(
        "PUT",
        &format!("{}/handles/{reader}/data?offset=0", h.base()),
        b"bad".to_vec(),
        StatusCode::METHOD_NOT_ALLOWED,
    )
    .await;
    h.raw(
        "POST",
        &format!("{}/handles/{reader}/close", h.base()),
        vec![],
        StatusCode::NOT_FOUND,
    )
    .await;
    h.json(
        "DELETE",
        &format!("/handles/{reader}"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(h.fixture.bytes("/binary").await, b"\0\xff\r\n");
}

#[tokio::test]
async fn project_fs_http_legacy_grants_fail_closed_without_ui_gate() {
    let h = HttpTestHarness::new(16).await;
    h.fixture
        .fs
        .projects
        .save_files(
            &h.fixture.admin.project,
            &crate::proto::sms::ProjectFiles {
                files: vec![crate::proto::sms::ProjectFileBinding {
                    binding_id: "legacy".into(),
                    path: "/files/input".into(),
                    object_key: "object".into(),
                }],
            },
        )
        .await
        .unwrap();
    for (method, path, body) in [
        ("GET", "/list?path=/", Value::Null),
        ("GET", "/settings", Value::Null),
        (
            "POST",
            "/writes",
            json!({
                "write_id":uuid::Uuid::new_v4().to_string(), "path":"/new","mode":"create"
            }),
        ),
    ] {
        let response = h.json(method, path, body, StatusCode::CONFLICT).await;
        assert_eq!(
            response["message"],
            "Revoke legacy Object grants before using the Project filesystem"
        );
    }
}

#[tokio::test]
async fn project_fs_http_directory_settings_pagination_and_conflicts() {
    let h = HttpTestHarness::new(16).await;
    let settings = h
        .json("GET", "/settings", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(
        settings,
        json!({
            "agent_writable": false, "max_write_buffer_bytes":16,
            "max_transfer_bytes":65536, "close_timeout_secs":120
        })
    );
    assert_eq!(
        h.json(
            "PUT",
            "/settings",
            json!({"agent_writable":true}),
            StatusCode::OK
        )
        .await["agent_writable"],
        true
    );
    for path in ["/b", "/a"] {
        let entry = h
            .json("POST", "/entry", json!({"path":path}), StatusCode::OK)
            .await;
        assert_eq!(entry["path"], path);
        assert_eq!(entry["kind"], 1);
    }
    let first = h
        .json("GET", "/list?path=/&limit=1", Value::Null, StatusCode::OK)
        .await;
    assert_eq!(first["entries"].as_array().unwrap().len(), 1);
    assert_eq!(first["entries"][0]["path"], "/a");
    assert_eq!(first["next_name"], "a");
    let next = h
        .json(
            "GET",
            "/list?path=/&limit=1&after_name=a",
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(next["entries"][0]["path"], "/b");
    assert_eq!(next["next_name"], "");
    h.json("POST", "/entry", json!({"path":"/a"}), StatusCode::CONFLICT)
        .await;
    assert_eq!(
        h.json(
            "POST",
            "/move",
            json!({"path":"/a","destination":"/moved"}),
            StatusCode::OK
        )
        .await["path"],
        "/moved"
    );
    h.json("GET", "/entry?path=/a", Value::Null, StatusCode::NOT_FOUND)
        .await;
    assert_eq!(
        h.json("DELETE", "/entry?path=/moved", Value::Null, StatusCode::OK)
            .await,
        json!({"success":true})
    );
    h.json(
        "GET",
        "/list?path=/&limit=129",
        Value::Null,
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_http_upload_close_append_replace_and_binary_download() {
    let h = HttpTestHarness::new(16).await;
    let id = h.begin("/data", "create", None).await;
    let bytes = b"\0\xff\r\n";
    for _ in 0..2 {
        h.upload(&id, bytes).await;
    }
    h.json(
        "GET",
        "/entry?path=/data",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let closed = h.commit(&id).await;
    assert_eq!(h.commit(&id).await, closed);
    let append = h.begin("/data", "append", Some(1)).await;
    assert_eq!(
        h.raw(
            "GET",
            &format!("{}/writes/{append}/base?offset=0&length=16", h.base()),
            vec![],
            StatusCode::OK
        )
        .await,
        bytes
    );
    h.upload(&append, b"\0\xff\r\ntail\n").await;
    h.commit(&append).await;
    let reader = h.open("/data", "read").await;
    let download = format!("{}/handles/{reader}/data?offset=0&length=65536", h.base());
    assert_eq!(
        h.raw("GET", &download, vec![], StatusCode::OK).await,
        b"\0\xff\r\ntail\n"
    );
    let replacement = h.begin("/data", "replace", Some(2)).await;
    h.upload(&replacement, b"new\n").await;
    h.commit(&replacement).await;
    // An open reader is a snapshot, including over the transport / 已打开读句柄经传输层仍保持快照。
    assert_eq!(
        h.raw("GET", &download, vec![], StatusCode::OK).await,
        b"\0\xff\r\ntail\n"
    );
    h.json(
        "DELETE",
        &format!("/handles/{reader}"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(h.fixture.bytes("/data").await, b"new\n");
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_http_rejects_oversize_without_advancing_or_publishing() {
    let h = HttpTestHarness::new(65536).await;
    let id = h.begin("/bounded", "create", None).await;
    let error = h
        .json(
            "POST",
            &format!("/writes/{id}/prepare"),
            json!({"size":65537, "sha256":vec![0;32], "content_type":"application/octet-stream"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert_eq!(error["message"], "File exceeds upload limit");
    // Rejected Prepare must not freeze the session or consume its retry.
    // 被拒绝的 Prepare 不得冻结会话，也不得消耗重试机会。
    let session = h
        .json("GET", &format!("/writes/{id}"), Value::Null, StatusCode::OK)
        .await;
    assert_eq!(session["state"], 1);
    h.json(
        "GET",
        "/entry?path=/bounded",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let exact = vec![b'a'; 65536];
    h.upload(&id, &exact).await;
    h.commit(&id).await;
    assert_eq!(h.fixture.bytes("/bounded").await, exact);
    let abandoned = h.begin("/abandoned", "create", None).await;
    h.upload(&abandoned, b"discard").await;
    for _ in 0..2 {
        h.json(
            "DELETE",
            &format!("/writes/{abandoned}"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    }
    h.json(
        "GET",
        "/entry?path=/abandoned",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    h.json(
        "POST",
        &format!("/writes/{abandoned}/commit"),
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
}

#[cfg(feature = "sms-rustfs")]
#[tokio::test]
async fn project_fs_http_rejects_identity_injection_and_cross_project_handles() {
    let h = HttpTestHarness::new(16).await;
    for extra in ["owner", "task_id", "project_id"] {
        let mut body =
            json!({"write_id":uuid::Uuid::new_v4().to_string(),"path":"/file","mode":"create"});
        body[extra] = json!("forged");
        h.raw(
            "POST",
            &format!("{}/writes", h.base()),
            serde_json::to_vec(&body).unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    }
    h.raw(
        "POST",
        &format!("{}/handles", h.base()),
        br#"{"path":"/file","mode":"flush"}"#.to_vec(),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    // Old content-plane endpoints must stay removed.
    // 旧内容面接口必须保持移除。
    h.raw(
        "POST",
        &format!("{}/handles", h.base()),
        br#"{"path":"/file","mode":"create"}"#.to_vec(),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let id = h.begin("/file", "create", None).await;
    h.raw(
        "PUT",
        &format!("{}/handles/{id}/data?offset=0", h.base()),
        b"bad".to_vec(),
        StatusCode::METHOD_NOT_ALLOWED,
    )
    .await;
    h.raw(
        "POST",
        &format!("{}/handles/{id}/close", h.base()),
        vec![],
        StatusCode::NOT_FOUND,
    )
    .await;
    let other = h.fixture.fs.projects.create("other", "", "").await.unwrap();
    let url = format!("/admin/api/projects/{}/fs/writes/{id}", other.project_id);
    h.raw("GET", &url, vec![], StatusCode::NOT_FOUND).await;
    h.raw(
        "POST",
        &format!("{url}/commit"),
        vec![],
        StatusCode::NOT_FOUND,
    )
    .await;
    h.raw("DELETE", &url, vec![], StatusCode::NOT_FOUND).await;
    h.upload(&id, b"good\n").await;
    h.commit(&id).await;
    assert_eq!(h.fixture.bytes("/file").await, b"good\n");
}
