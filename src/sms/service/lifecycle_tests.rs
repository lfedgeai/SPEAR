//! RPC completion and the lifecycle effects visible to callers.
//! 验证 RPC 返回及调用方可见的生命周期变化。
use super::*;
use crate::proto::sms::{
    Instance, InstanceStatus, RetireInstanceRequest, SendMailboxMessageRequest,
};

/// Acknowledged node transitions must already be reflected in task placement.
/// 节点状态变化得到确认时，任务分配应已体现这次变化。
#[tokio::test]
async fn node_lifecycle_reconciles_existing_task_before_ack() {
    let service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    let task = crate::proto::sms::Task {
        task_id: "existing".into(),
        desired_replicas: 1,
        status: crate::proto::sms::TaskStatus::Active as i32,
        ..Default::default()
    };
    service
        .tasks
        .test_task_repository()
        .upsert_task(&task)
        .await
        .unwrap();
    let mut node = crate::proto::sms::Node {
        uuid: Uuid::new_v4().to_string(),
        status: "online".into(),
        last_heartbeat: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    let placements = || {
        service
            .task_assignment_service
            .list_task_assignments(&task.task_id)
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let ack = service
            .register_node(Request::new(RegisterNodeRequest {
                node: Some(node.clone()),
            }))
            .await
            .unwrap()
            .into_inner();
        assert!(ack.success);
        assert_eq!(ack.node_uuid, node.uuid);
        let assigned = placements().await;
        assert_eq!(assigned.len(), 1);
        assert_eq!(assigned[0].node_uuid, node.uuid);
        assert_eq!(assigned[0].desired_instances, 1);

        node.status = "offline".into();
        assert!(
            service
                .update_node(Request::new(UpdateNodeRequest {
                    uuid: node.uuid.clone(),
                    node: Some(node.clone())
                }))
                .await
                .unwrap()
                .into_inner()
                .success
        );
        assert!(placements().await.is_empty());

        assert!(
            service
                .heartbeat(Request::new(HeartbeatRequest {
                    uuid: node.uuid.clone(),
                    ..Default::default()
                }))
                .await
                .unwrap()
                .into_inner()
                .success
        );
        let recovered = placements().await;
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].node_uuid, node.uuid);
        assert_eq!(recovered[0].desired_instances, 1);

        assert!(
            service
                .delete_node(Request::new(DeleteNodeRequest { uuid: node.uuid }))
                .await
                .unwrap()
                .into_inner()
                .success
        );
        assert!(placements().await.is_empty());
    })
    .await
    .expect("node lifecycle RPCs must complete");
}

#[tokio::test]
async fn instance_deletion_orphans_mailbox_only_after_accepted_commit() {
    let service = SmsServiceImpl::with_storage_config(&crate::config::base::StorageConfig {
        backend: "memory".into(),
        ..Default::default()
    })
    .await
    .unwrap();
    let instance = Instance {
        instance_id: "mailbox-owner".into(),
        task_id: "task".into(),
        node_uuid: "node".into(),
        status: InstanceStatus::Running as i32,
        updated_at_ms: 100,
        last_seen_ms: 100,
        created_at_ms: 100,
        ..Default::default()
    };
    service
        .instance_execution_index
        .observe_instance(instance.clone())
        .await
        .unwrap();
    let message = || SendMailboxMessageRequest {
        sender_id: "system/test".into(),
        to_mailbox_id: "agent/mailbox-owner".into(),
        subject: "subject".into(),
        body: "body\n".into(),
        ..Default::default()
    };
    let stale = service
        .retire_instance(Request::new(RetireInstanceRequest {
            instance_id: instance.instance_id.clone(),
            task_id: instance.task_id.clone(),
            node_uuid: "other".into(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        stale.outcome(),
        crate::proto::sms::RetirementOutcome::OwnerConflict
    );
    let sent = service
        .mailbox_service
        .send_message(message())
        .await
        .unwrap();
    assert_eq!(sent.seq, 1);
    let deleted = service
        .retire_instance(Request::new(RetireInstanceRequest {
            instance_id: instance.instance_id.clone(),
            task_id: instance.task_id.clone(),
            node_uuid: instance.node_uuid.clone(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        deleted.outcome(),
        crate::proto::sms::RetirementOutcome::Applied
    );
    assert!(service
        .instance_execution_index
        .get_instance(&instance.instance_id)
        .await
        .unwrap()
        .is_none());
    // Verify the marker independently of a rejected attempt to revive its owner.
    // 独立验证邮箱标记，不依赖已经被拒绝的实例复活。
    let mut renewed = instance;
    renewed.updated_at_ms = 102;
    let (accepted, _) = service
        .instance_execution_index
        .observe_instance(renewed)
        .await
        .unwrap();
    assert!(!accepted);
    assert!(!service
        .mailbox_service
        .mark_mailbox_orphaned("agent/mailbox-owner")
        .await
        .unwrap());
    assert!(matches!(
        service.mailbox_service.send_message(message()).await,
        Err(crate::sms::services::error::SmsError::NotFound(_))
    ));
    let stored = service
        .mailbox_service
        .get_message(GetMailboxMessageRequest {
            message_id: sent.message_id,
        })
        .await
        .unwrap()
        .message
        .unwrap();
    assert_eq!(stored.body, "body\n");
}
