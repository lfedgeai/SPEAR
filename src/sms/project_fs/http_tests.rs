//! HTTP-to-gRPC filesystem contract tests / HTTP 到 gRPC 的文件系统契约测试。
use super::transport_test_support::Harness;
use axum::http::StatusCode;
use serde_json::{json, Value};

#[tokio::test]
async fn project_fs_http_legacy_grants_fail_closed_without_ui_gate() {
    let h = Harness::new(16).await;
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
        ("POST", "/handles", json!({"path":"/new","mode":"create"})),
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
    let h = Harness::new(16).await;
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

#[tokio::test]
async fn project_fs_http_upload_close_append_replace_and_binary_download() {
    let h = Harness::new(16).await;
    let id = h.open("/data", "create").await;
    let url = format!("{}/handles/{id}", h.base());
    let bytes = b"\0\xff\r\n";
    for _ in 0..2 {
        let response = h
            .raw(
                "PUT",
                &format!("{url}/data?offset=0"),
                bytes.to_vec(),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            serde_json::from_slice::<Value>(&response).unwrap(),
            json!({"next_offset":4})
        );
    }
    h.json(
        "GET",
        "/entry?path=/data",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let closed = h
        .raw("POST", &format!("{url}/close"), vec![], StatusCode::OK)
        .await;
    assert_eq!(
        h.raw("POST", &format!("{url}/close"), vec![], StatusCode::OK)
            .await,
        closed
    );
    let append = h
        .json(
            "POST",
            "/handles",
            json!({"path":"/data","mode":"append","expected_revision":1}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(append["offset"], 4);
    let append = append["handle_id"].as_str().unwrap();
    h.raw(
        "PUT",
        &format!("{}/handles/{append}/data?offset=4", h.base()),
        b"tail\n".to_vec(),
        StatusCode::OK,
    )
    .await;
    h.json(
        "POST",
        &format!("/handles/{append}/close"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let reader = h.open("/data", "read").await;
    let download = format!("{}/handles/{reader}/data?offset=0&length=65536", h.base());
    assert_eq!(
        h.raw("GET", &download, vec![], StatusCode::OK).await,
        b"\0\xff\r\ntail\n"
    );
    let replacement = h.open("/data", "replace").await;
    h.raw(
        "PUT",
        &format!("{}/handles/{replacement}/data?offset=0", h.base()),
        b"new\n".to_vec(),
        StatusCode::OK,
    )
    .await;
    h.json(
        "POST",
        &format!("/handles/{replacement}/close"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    // An open reader is a snapshot, including over the transport / 已打开读句柄经传输层仍保持快照。
    assert_eq!(
        h.raw("GET", &download, vec![], StatusCode::OK).await,
        b"\0\xff\r\ntail\n"
    );
    h.json(
        "POST",
        &format!("/handles/{reader}/close"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(h.fixture.bytes("/data").await, b"new\n");
}

#[tokio::test]
async fn project_fs_http_rejects_oversize_without_advancing_or_publishing() {
    let h = Harness::new(65536).await;
    let id = h.open("/bounded", "create").await;
    let url = format!("{}/handles/{id}", h.base());
    h.raw(
        "PUT",
        &format!("{url}/data?offset=0"),
        vec![b'x'; 65537],
        StatusCode::PAYLOAD_TOO_LARGE,
    )
    .await;
    let exact = vec![b'a'; 65536];
    h.raw(
        "PUT",
        &format!("{url}/data?offset=0"),
        exact.clone(),
        StatusCode::OK,
    )
    .await;
    let error = h
        .raw(
            "PUT",
            &format!("{url}/data?offset=65536"),
            vec![b'b'],
            StatusCode::CONFLICT,
        )
        .await;
    assert_eq!(
        serde_json::from_slice::<Value>(&error).unwrap()["message"],
        "EFBIG"
    );
    h.raw("POST", &format!("{url}/close"), vec![], StatusCode::OK)
        .await;
    assert_eq!(h.fixture.bytes("/bounded").await, exact);
    let abandoned = h.open("/abandoned", "create").await;
    h.raw(
        "PUT",
        &format!("{}/handles/{abandoned}/data?offset=0", h.base()),
        b"discard".to_vec(),
        StatusCode::OK,
    )
    .await;
    for _ in 0..2 {
        h.json(
            "DELETE",
            &format!("/handles/{abandoned}"),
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
        &format!("/handles/{abandoned}/close"),
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn project_fs_http_rejects_identity_injection_and_cross_project_handles() {
    let h = Harness::new(16).await;
    for extra in ["owner", "task_id", "project_id"] {
        let mut body = json!({"path":"/file","mode":"create"});
        body[extra] = json!("forged");
        h.raw(
            "POST",
            &format!("{}/handles", h.base()),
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
    let id = h.open("/file", "create").await;
    let other = h.fixture.fs.projects.create("other", "", "").await.unwrap();
    let url = format!("/admin/api/projects/{}/fs/handles/{id}", other.project_id);
    h.raw(
        "PUT",
        &format!("{url}/data?offset=0"),
        b"bad".to_vec(),
        StatusCode::NOT_FOUND,
    )
    .await;
    h.raw(
        "POST",
        &format!("{url}/close"),
        vec![],
        StatusCode::NOT_FOUND,
    )
    .await;
    h.raw("DELETE", &url, vec![], StatusCode::OK).await;
    h.raw(
        "PUT",
        &format!("{}/handles/{id}/data?offset=0", h.base()),
        b"good\n".to_vec(),
        StatusCode::OK,
    )
    .await;
    h.json(
        "POST",
        &format!("/handles/{id}/close"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(h.fixture.bytes("/file").await, b"good\n");
}
