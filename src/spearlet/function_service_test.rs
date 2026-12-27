//! Function service tests / 函数服务测试

use crate::spearlet::function_service::FunctionServiceImpl;
use std::sync::Arc;

#[tokio::test]
async fn test_function_service_creation() {
    // Test creating function service with memory store / 测试使用内存存储创建函数服务
    let service =
        FunctionServiceImpl::new(Arc::new(crate::spearlet::SpearletConfig::default()), None)
            .await
            .unwrap();

    // Verify initial state / 验证初始状态
    let stats = service.get_stats().await;
    assert_eq!(stats.task_count, 0);
    assert_eq!(stats.execution_count, 0);
    assert_eq!(stats.running_executions, 0);
}

#[tokio::test]
async fn test_function_service_stats() {
    // Test function service statistics / 测试函数服务统计信息
    let mut config = crate::spearlet::SpearletConfig::default();
    config.sms_grpc_addr.clear();
    let service = FunctionServiceImpl::new(Arc::new(config), None)
        .await
        .unwrap();

    let stats = service.get_stats().await;

    // Verify stats structure / 验证统计结构
    assert_eq!(stats.task_count, 0);
    assert_eq!(stats.execution_count, 0);
    assert_eq!(stats.running_executions, 0);
    // A real dispatch failure must be visible through a service clone.
    // 实际分发失败后，服务克隆也应立即看到相同的计数。
    let manager = service.get_execution_manager();
    let workers =
        crate::spearlet::execution::manager::ExecutionWorkers::start(manager.clone()).unwrap();
    assert!(manager
        .invocation()
        .submit(crate::proto::spearlet::InvokeRequest {
            task_id: "missing-task".into(),
            ..Default::default()
        })
        .await
        .is_err());
    let stats = service.clone().get_stats().await;
    assert_eq!(stats.execution_count, 1);
    assert_eq!(stats.failed_executions, 1);
    assert_eq!(stats.running_executions, 0);
    assert_eq!(stats.instance_count, 0);
    workers.shutdown().await.unwrap();
}

// TODO: Add integration tests when proto types are generated
// TODO: 当proto类型生成后添加集成测试
// Integration tests will be added after the proto files are regenerated
// 在proto文件重新生成后将添加集成测试
