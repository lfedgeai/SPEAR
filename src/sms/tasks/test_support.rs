//! Construct the fixture outside the measured RPC runtime.
//! 在被测 RPC 运行时以外构造夹具。
use crate::sms::service::SmsServiceImpl;

// Fixture access is compiled only for tests; production callers receive use cases.
// 夹具访问只在测试中编译，生产调用方仅获得用例。
impl super::TaskDomainContext {
    pub(crate) fn test_task_repository(
        &self,
    ) -> &std::sync::Arc<crate::sms::task_repository::TaskRepository> {
        &self.task_repository
    }

    pub(crate) fn test_registry(
        &self,
    ) -> &std::sync::Arc<tokio::sync::RwLock<super::TaskRegistry>> {
        &self.registry
    }
}

pub(crate) fn isolated_sms_service() -> SmsServiceImpl {
    std::thread::spawn(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(SmsServiceImpl::with_storage_config(
                &crate::config::base::StorageConfig {
                    backend: "memory".into(),
                    ..Default::default()
                },
            ))
            .unwrap()
    })
    .join()
    .unwrap()
}
