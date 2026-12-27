//! Notification retirement must preserve mailbox lifecycle effects.
//! 通知退役不得移除 mailbox 生命周期副作用。
use super::*;
use crate::proto::sms::{DeleteInstanceRequest, InstanceStatus, SendMailboxMessageRequest};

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
        .upsert_instance_record(instance.clone())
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
        .delete_instance(Request::new(DeleteInstanceRequest {
            instance_id: instance.instance_id.clone(),
            task_id: instance.task_id.clone(),
            deleted_at_ms: 99,
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(!stale.accepted);
    assert_eq!(stale.stored_updated_at_ms, 100);
    let sent = service
        .mailbox_service
        .send_message(message())
        .await
        .unwrap();
    assert_eq!(sent.seq, 1);
    let deleted = service
        .delete_instance(Request::new(DeleteInstanceRequest {
            instance_id: instance.instance_id.clone(),
            task_id: instance.task_id.clone(),
            deleted_at_ms: 101,
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(deleted.accepted);
    assert!(service
        .instance_execution_index
        .get_instance(&instance.instance_id)
        .await
        .unwrap()
        .is_none());
    // Reappearance must not hide a missing orphan marker from the deletion RPC.
    // 重新出现的实例不能掩盖删除 RPC 漏写 orphan 标记的问题。
    let mut renewed = instance;
    renewed.updated_at_ms = 102;
    service
        .instance_execution_index
        .upsert_instance_record(renewed)
        .await
        .unwrap();
    assert!(matches!(
        service.mailbox_service.send_message(message()).await,
        Err(crate::sms::services::error::SmsError::Conflict(_))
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
