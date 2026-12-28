//! Independent source failures must never become healthy zero counts.
//! 独立数据源失败绝不能转化为健康的零计数。
use super::*;
mod fixture;

#[test]
fn dashboard_node_categories_and_heartbeat_boundaries() {
    let nodes: Vec<_> = [
        ("online", 1_000),
        ("active", 910),
        ("online", 909),
        ("offline", 1_000),
        ("maintenance", 0),
        ("online", 0),
        ("active", 1_001),
        ("unexpected", 1_000),
    ]
    .into_iter()
    .map(|(status, last_heartbeat)| Node {
        status: status.into(),
        last_heartbeat,
        ..Default::default()
    })
    .collect();
    assert_eq!(
        node_counts(&nodes, 1_000, 90),
        NodeCounts {
            total: 8,
            online: 2,
            offline: 2,
            maintenance: 1,
            unknown: 3,
        }
    );
    assert_eq!(node_counts(&[], 1_000, 90), NodeCounts::default());
}

#[tokio::test]
async fn dashboard_source_distinguishes_zero_and_failure() {
    let (zero, failed) = tokio::join!(
        load(async { Ok::<_, &str>(0) }),
        load(async { Err::<usize, _>("private upstream details") }),
    );
    assert_eq!(
        serde_json::to_value(zero).unwrap(),
        json!({"data":0,"error":null})
    );
    assert_eq!(
        serde_json::to_value(failed).unwrap(),
        json!({"data":null,"error":"Temporarily unavailable"})
    );
}

#[tokio::test(start_paused = true)]
async fn dashboard_source_times_out_without_inventing_a_value() {
    let result = load(std::future::pending::<Result<usize, &str>>()).await;
    assert!(result.data.is_none());
    assert_eq!(result.error, Some("Temporarily unavailable"));
}

#[tokio::test]
async fn dashboard_http_reads_persisted_instances_and_preserves_partial_failure() {
    use crate::proto::sms::{Instance, InstanceStatus};
    use std::sync::Arc;
    let objects = tempfile::tempdir().unwrap();
    let mut config = crate::sms::config::SmsConfig::default();
    config.database.db_type = "memory".into();
    config.object_storage.local_fs.root_dir = objects.path().to_string_lossy().into_owned();
    let service = crate::sms::service::SmsServiceImpl::new(
        Arc::new(tokio::sync::RwLock::new(
            crate::sms::services::NodeService::new(),
        )),
        Arc::new(crate::sms::services::ResourceService::new()),
        Arc::new(config),
    )
    .await
    .unwrap();
    service
        .tasks
        .test_task_repository()
        .upsert_task(&crate::proto::sms::Task {
            task_id: "test-task".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    for (id, status, last_seen_ms) in [
        (
            "fresh",
            InstanceStatus::Running,
            chrono::Utc::now().timestamp_millis(),
        ),
        ("stale", InstanceStatus::Idle, 1),
        ("stale-stop", InstanceStatus::Terminating, 1),
        ("gone", InstanceStatus::Terminated, 1),
    ] {
        service
            .instance_execution_index
            .observe_instance(Instance {
                instance_id: id.into(),
                task_id: "test-task".into(),
                node_uuid: "test-node".into(),
                status: status as i32,
                last_seen_ms,
                ..Default::default()
            })
            .await
            .unwrap();
    }
    for name in ["first", "second"] {
        service.projects.create(name, "", "").await.unwrap();
    }
    let (state, handle) = fixture::start(service).await;
    let server = axum_test::TestServer::new(
        crate::sms::web_admin::create_admin_router(state).into_make_service(),
    )
    .unwrap();
    let response = server.get("/admin/api/dashboard").await;
    response.assert_status_ok();
    let body: Value = response.json();
    assert_eq!(
        body["instances"],
        json!({"data": {
        "total":3,"healthy":1,"running":1,"idle":0,"stale":1,"terminating":0,"stale_terminating":1,"unknown":0
    }, "error":null})
    );
    assert_eq!(body["projects"], json!({"data":2,"error":null}));
    assert_eq!(body["tasks"], json!({"data":1,"error":null}));
    assert_eq!(body["objects"], json!({"data":0,"error":null}));
    assert_eq!(
        body["nodes"],
        json!({"data":{
        "total":0,"online":0,"offline":0,"maintenance":0,"unknown":0
    },"error":null})
    );
    assert_eq!(
        body["mcp"],
        json!({"builtin": crate::mcp_catalog::BUILTINS.len(),
        "external":{"data":null,"error":"Temporarily unavailable"}})
    );
    assert!(body["sampled_at_ms"].as_i64().unwrap() > 0);
    let page = server
        .get("/admin/api/dashboard/terminations?stale=true")
        .await;
    page.assert_status_ok();
    assert_eq!(
        page.json::<Value>(),
        json!({"records":[{"instance_id":"stale-stop","last_seen_ms":1}],"next":""})
    );
    handle.abort();
}
