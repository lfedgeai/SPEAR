//! Resource observations for retained Task RPC paths / 保留的 Task RPC 路径资源观测。
use crate::proto::sms::{
    task_service_server::TaskService, UpdateTaskResultRequest, UpdateTaskStatusRequest,
};
use crate::sms::tasks::test_support::isolated_sms_service;
use crate::storage::kv::allocation_tests::measure;
use tonic::Request;

#[tokio::test]
async fn missing_task_status_allocation_ignores_identifier_capacity() {
    let svc = isolated_sms_service();
    let id = uuid::Uuid::new_v4().to_string();
    // Worker initialization and background loops are not input-sized allocation.
    // worker 初始化和后台循环不属于输入规模导致的分配。
    svc.update_task_status(Request::new(UpdateTaskStatusRequest {
        task_id: id.clone(),
        ..Default::default()
    }))
    .await
    .unwrap();
    let mut measured = Vec::new();
    for (variant, capacity) in [("control", 36), ("stress", 256)] {
        let mut task_id = String::with_capacity(capacity);
        task_id.push_str(&id);
        let request = Request::new(UpdateTaskStatusRequest {
            task_id,
            ..Default::default()
        });
        let demand = request.get_ref().task_id.len();
        let sizing = request.get_ref().task_id.capacity();
        let (response, observed) = measure(svc.update_task_status(request)).await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-731", "variant":variant,
                "test":"missing_task_status_allocation_ignores_identifier_capacity",
                "demand":demand, "sizing":sizing, "metric":"bytes",
                "observed":observed, "status":"completed"
            })
        );
        let response = response.unwrap().into_inner();
        assert!(!response.success);
        assert_eq!(response.message, "Task not found");
        assert!(response.task.is_none());
        measured.push(observed);
    }
    // KV lookup formats string contents, never its unused backing capacity.
    // KV 查询按字符串内容构造键，不使用底层未使用的容量。
    assert_eq!(measured[0], measured[1]);
}

#[tokio::test]
async fn missing_task_result_allocation_ignores_identifier_capacity() {
    let svc = isolated_sms_service();
    let id = uuid::Uuid::new_v4().to_string();
    // Keep one-time initialization outside both measured variants.
    // 将一次性初始化排除在两组测量之外。
    svc.update_task_result(Request::new(UpdateTaskResultRequest {
        task_id: id.clone(),
        ..Default::default()
    }))
    .await
    .unwrap();
    let mut measured = Vec::new();
    for (variant, capacity) in [("control", 36), ("stress", 256)] {
        let mut task_id = String::with_capacity(capacity);
        task_id.push_str(&id);
        let request = Request::new(UpdateTaskResultRequest {
            task_id,
            ..Default::default()
        });
        assert_eq!(request.get_ref().task_id, id);
        let demand = request.get_ref().task_id.len();
        let sizing = request.get_ref().task_id.capacity();
        let (response, observed) = measure(svc.update_task_result(request)).await;
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-732", "variant":variant,
                "test":"missing_task_result_allocation_ignores_identifier_capacity",
                "demand":demand, "sizing":sizing, "metric":"bytes",
                "observed":observed, "status":"completed"
            })
        );
        let response = response.unwrap().into_inner();
        assert!(!response.success);
        assert_eq!(response.message, "Task not found");
        assert!(response.task.is_none());
        measured.push(observed);
    }
    // Lookup consumes the identifier's contents, not unused String capacity.
    // 查询消费标识符内容，不消费 String 未使用的容量。
    assert_eq!(measured[0], measured[1]);
}
