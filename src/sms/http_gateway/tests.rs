//! Shared runtime dependency regression tests.
//! 共享运行时依赖回归测试。
use super::*;
use crate::sms::config::SmsConfig;
use crate::sms::session_trigger_store::TriggerSourceKind;
use std::sync::Arc;
use tempfile::tempdir;

#[tokio::test]
async fn build_gateway_state_reuses_shared_session_trigger_store() {
    let config = Arc::new(SmsConfig::default());
    let shared_store =
        SessionTriggerStore::with_limits(config.gateway_read_model.session_trigger_store);
    let shared_registry = ExecutionStreamRegistry::new();
    let root_dir = tempdir().expect("create temp blob root");
    let blob_store: SharedBlobStore = crate::sms::blob_store::local_fs_blob_store(
        root_dir.path().display().to_string(),
        std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
            std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
        )),
    )
    .await
    .expect("initialize test Objects store");
    let gateway = HttpGateway::new(
        config,
        shared_store.clone(),
        shared_registry.clone(),
        crate::sms::object_consumers::test_object_consumer_repository(),
        blob_store.clone(),
    );
    let channel = tonic::transport::Channel::from_static("http://127.0.0.1:50051").connect_lazy();
    let state = gateway.build_gateway_state(channel);
    assert!(Arc::ptr_eq(&state.blob_store, &blob_store));
    assert!(Arc::ptr_eq(
        &state.object_consumer_repository,
        &gateway.object_consumer_repository
    ));
    let session = state.session_trigger_store.create_session(
        "task-1",
        "endpoint-1",
        TriggerSourceKind::Session,
    );

    assert!(shared_store.get_session(&session.session_id).is_some());
    assert_eq!(
        shared_registry.shared_identity(),
        state.execution_stream_registry.shared_identity()
    );
}

#[tokio::test]
async fn prepare_preserves_injected_objects_and_lifecycle() {
    use crate::sms::blob_store::{BlobStoreError, PutBlobRequest};
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;

    let root = tempdir().unwrap();
    let blob_store: SharedBlobStore = crate::sms::blob_store::local_fs_blob_store(
        root.path().display().to_string(),
        std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
            std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
        )),
    )
    .await
    .expect("initialize test Objects store");
    let mut config = SmsConfig::default();
    config.http.addr = "127.0.0.1:0".parse().unwrap();
    // A conflicting path proves router construction reuses the injected backend.
    // 配置不同路径，确保构建路由时复用已注入的后端。
    let grpc = config.grpc.addr;
    let unused_root = root.path().join("must-not-be-used");
    config.object_storage.local_fs.root_dir = unused_root.display().to_string();
    let gateway = HttpGateway::new(
        Arc::new(config),
        SessionTriggerStore::default(),
        ExecutionStreamRegistry::new(),
        crate::sms::object_consumers::test_object_consumer_repository(),
        blob_store.clone(),
    );
    let bytes = b"shared\0object\n";
    let metadata = blob_store
        .put_blob(PutBlobRequest {
            name: None,
            content_type: None,
            bytes: bytes.to_vec(),
            classification: crate::sms::blob_store::BlobClassification {
                source: crate::sms::blob_store::BlobSource::UserUploaded,
                kind: crate::sms::blob_store::BlobKind::GenericFile,
                task_executable_types: Vec::new(),
            },
        })
        .await
        .unwrap();
    let channel = tonic::transport::Channel::from_shared(format!("http://{grpc}"))
        .unwrap()
        .connect_lazy();
    let app = gateway.router(channel);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/objects/{}/content", metadata.key))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), 1024).await.unwrap().as_ref(),
        bytes
    );
    blob_store.pin_blob(&metadata.key).await.unwrap();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/objects/{}", metadata.key))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), 1024).await.unwrap().as_ref(),
        br#"{"message":"Pinned objects cannot be deleted","success":false}"#
    );
    assert_eq!(
        blob_store.get_blob(&metadata.key).await.unwrap().bytes,
        bytes
    );
    blob_store.unpin_blob(&metadata.key).await.unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/objects/{}", metadata.key))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), 1024).await.unwrap().as_ref(),
        br#"{"success":true}"#
    );
    assert!(matches!(
        blob_store.get_blob(&metadata.key).await,
        Err(BlobStoreError::NotFound)
    ));
    assert!(!unused_root.exists());
}
