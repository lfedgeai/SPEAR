//! Exercise the real BFF and SMS cleanup chain with isolated memory storage.
//! 使用隔离的内存存储验证真实 BFF 与 SMS 清理链路。
use super::*;
use crate::proto::sms::{
    execution_index_service_server::ExecutionIndexServiceServer, Execution, ExecutionStatus,
};
use crate::sms::{config::SmsConfig, service::SmsServiceImpl, web_admin::WebAdminServer};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tonic::transport::{Channel, Server};

#[test]
fn validates_entire_batch_and_accepts_exact_limit() {
    for (ids, error) in [
        (
            vec![],
            "execution_ids must contain between 1 and 100 entries",
        ),
        (
            vec!["e".into(); 101],
            "execution_ids must contain between 1 and 100 entries",
        ),
        (vec!["e".into(), "e".into()], "execution_ids must be unique"),
        (
            vec!["e".into(), "".into()],
            "execution_ids must be non-empty, unpadded identifiers of at most 256 bytes",
        ),
        (
            vec![" e".into()],
            "execution_ids must be non-empty, unpadded identifiers of at most 256 bytes",
        ),
        (
            vec!["x".repeat(257)],
            "execution_ids must be non-empty, unpadded identifiers of at most 256 bytes",
        ),
    ] {
        assert_eq!(
            BatchDeleteBody { execution_ids: ids }.validate(),
            Err(error)
        );
    }
    assert_eq!(
        BatchDeleteBody {
            execution_ids: (0..100).map(|i| format!("e-{i}")).collect()
        }
        .validate(),
        Ok(())
    );
    assert_eq!(
        BatchDeleteBody {
            execution_ids: vec!["x".repeat(256)]
        }
        .validate(),
        Ok(())
    );
}

async fn setup(service: SmsServiceImpl) -> (axum_test::TestServer, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let channel = Channel::from_shared(format!("http://{addr}"))
        .unwrap()
        .connect_lazy();
    let admin = WebAdminServer::new(
        addr,
        service.config.clone(),
        1024,
        service.blob_store.clone(),
        Default::default(),
        crate::sms::gateway::ExecutionStreamRegistry::new(),
        service.object_consumer_repository(),
    );
    let state = admin
        .build_gateway_state(channel, CancellationToken::new())
        .await;
    let handle = tokio::spawn(async move {
        Server::builder()
            .add_service(ExecutionIndexServiceServer::new(service))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    (
        axum_test::TestServer::new(
            crate::sms::web_admin::create_admin_router(state).into_make_service(),
        )
        .unwrap(),
        handle,
    )
}

#[tokio::test]
async fn batch_http_preserves_partial_results_and_idempotent_retry() {
    let root = tempfile::tempdir().unwrap();
    let mut config = SmsConfig::default();
    config.database.db_type = "memory".into();
    config.object_storage.local_fs.root_dir = root.path().display().to_string();
    let service = SmsServiceImpl::new(
        Arc::new(tokio::sync::RwLock::new(
            crate::sms::services::NodeService::new(),
        )),
        Arc::new(crate::sms::services::ResourceService::new()),
        Arc::new(config),
    )
    .await
    .unwrap();
    // Keep the running fixture alive under the real background reconciler.
    // 补齐真实后台收口逻辑要求的存活条件，避免运行中夹具被当作孤儿收口。
    let now = chrono::Utc::now().timestamp_millis();
    service
        .tasks
        .test_task_repository()
        .upsert_task(&crate::proto::sms::Task {
            task_id: "task".into(),
            project_id: "00000000-0000-4000-8000-000000000001".into(),
            name: "task".into(),
            status: crate::proto::sms::TaskStatus::Active as i32,
            ..Default::default()
        })
        .await
        .unwrap();
    service
        .instance_execution_index
        .upsert_instance_record(crate::proto::sms::Instance {
            instance_id: "instance".into(),
            task_id: "task".into(),
            node_uuid: "node".into(),
            status: crate::proto::sms::InstanceStatus::Running as i32,
            current_execution_id: "live".into(),
            created_at_ms: now,
            updated_at_ms: now,
            last_seen_ms: now,
            ..Default::default()
        })
        .await
        .unwrap();
    for (id, status) in [
        ("done", ExecutionStatus::Completed),
        ("live", ExecutionStatus::Running),
        ("failed", ExecutionStatus::Failed),
    ] {
        service
            .instance_execution_index
            .upsert_execution_record(Execution {
                execution_id: id.into(),
                task_id: "task".into(),
                instance_id: "instance".into(),
                node_uuid: "node".into(),
                status: status as i32,
                ..Default::default()
            })
            .await
            .unwrap();
    }
    let index = service.instance_execution_index.clone();
    let (server, handle) = setup(service).await;
    assert_eq!(
        index.get_execution("live").await.unwrap().unwrap().status,
        ExecutionStatus::Running as i32
    );
    let invalid = server
        .post("/admin/api/executions/batch-delete")
        .json(&json!({"execution_ids":["done",""]}))
        .await;
    invalid.assert_status(StatusCode::BAD_REQUEST);
    assert!(index.get_execution("done").await.unwrap().is_some());
    let response = server
        .post("/admin/api/executions/batch-delete")
        .json(&json!({"execution_ids":["done","live","missing","failed"]}))
        .await;
    response.assert_status_ok();
    let body: Value = response.json();
    assert_eq!(body["success"], false, "{body}");
    let outcomes: Vec<_> = body["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["execution_id"].as_str().unwrap(),
                row["success"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        outcomes,
        vec![
            ("done", true),
            ("live", false),
            ("missing", true),
            ("failed", true)
        ]
    );
    assert!(index.get_execution("done").await.unwrap().is_none());
    assert!(index.get_execution("failed").await.unwrap().is_none());
    assert!(index.get_execution("live").await.unwrap().is_some());
    let retry = server
        .post("/admin/api/executions/batch-delete")
        .json(&json!({"execution_ids":["done","missing"]}))
        .await;
    assert_eq!(retry.json::<Value>()["success"], true);
    let oversized = server
        .post("/admin/api/executions/batch-delete")
        .json(&json!({"execution_ids":["x".repeat(70_000)]}))
        .await;
    oversized.assert_status(StatusCode::PAYLOAD_TOO_LARGE);
    handle.abort();
}
