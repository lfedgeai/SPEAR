//! Reporting commits query views without an event transport.
//! 上报直接提交查询视图，不依赖事件传输。
use super::*;
use crate::proto::sms::{
    execution_registry_service_server::ExecutionRegistryService,
    instance_registry_service_server::InstanceRegistryService, task_service_server::TaskService,
    ExecutionStatus, RegisterTaskRequest,
};
use crate::sms::service::SmsServiceImpl;
use tonic::Request;

#[tokio::test]
async fn reports_commit_all_views_without_event_transport() {
    let mut service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    let project = service.projects.create("index-test", "", "").await.unwrap();
    let task = service
        .register_task(Request::new(RegisterTaskRequest {
            project_id: project.project_id,
            name: "index-test".into(),
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner()
        .task
        .unwrap();
    // Ordinary KV writes are rejected: the RPC must use the atomic domain commit.
    // 普通 KV 写入会被拒绝：RPC 必须使用领域原子提交。
    let atomic_only = Arc::new(super::test_kv::FaultKv::default());
    service.instance_execution_index = Arc::new(InstanceExecutionIndex::new(
        atomic_only.clone(),
        100,
        120_000,
    ));
    let now = chrono::Utc::now().timestamp_millis();
    let inst = Instance {
        instance_id: "rpc-inst".into(),
        task_id: task.task_id.clone(),
        node_uuid: "node".into(),
        status: InstanceStatus::Running as i32,
        created_at_ms: now,
        updated_at_ms: now,
        last_seen_ms: now,
        current_execution_id: "rpc-exe".into(),
        ..Default::default()
    };
    assert!(
        service
            .report_instance(Request::new(crate::proto::sms::InstanceObservation {
                sequence: 1,
                snapshot: Some(inst)
            }))
            .await
            .unwrap()
            .into_inner()
            .accepted
    );
    let exe = Execution {
        execution_id: "rpc-exe".into(),
        task_id: task.task_id.clone(),
        node_uuid: "node".into(),
        instance_id: "rpc-inst".into(),
        started_at_ms: now,
        updated_at_ms: now,
        status: ExecutionStatus::Running as i32,
        ..Default::default()
    };
    assert!(
        service
            .report_execution(Request::new(exe))
            .await
            .unwrap()
            .into_inner()
            .accepted
    );
    let idx = &service.instance_execution_index;
    assert_eq!(
        idx.list_task_instances(&task.task_id, now, 10, "")
            .await
            .unwrap()
            .0
            .len(),
        1
    );
    assert_eq!(
        idx.list_executions(Some(&task.task_id), None, 10, "")
            .await
            .unwrap()
            .0
            .len(),
        1
    );
    assert_eq!(
        idx.list_instance_executions("rpc-inst", 10, "")
            .await
            .unwrap()
            .executions
            .len(),
        1
    );
    assert!(atomic_only.inner.count().await.unwrap() > 0);
}
