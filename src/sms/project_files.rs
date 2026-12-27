//! Explicit retirement of legacy Object grants / 显式退出旧 Object 授权。

use crate::proto::sms::RemoveProjectFileRequest;
use crate::sms::service::SmsServiceImpl;
use tonic::Status;

impl SmsServiceImpl {
    /// Repair conservative deletion protection before serving traffic / 提供服务前修复保守删除保护
    pub(crate) async fn reconcile_file_consumers(&self) -> Result<(), Status> {
        let mut desired = Vec::new();
        for project in self.projects.list().await? {
            let files = self.projects.files(&project.project_id).await?;
            desired.push((project.project_id, files));
        }
        self.object_consumer_repository()
            .reconcile_project_files(&desired)
            .await
            .map_err(Status::from)
    }

    pub(crate) async fn remove_file_binding(
        &self,
        req: RemoveProjectFileRequest,
    ) -> Result<(), Status> {
        let _membership = self.projects.membership.read().await;
        let consumers = self.object_consumer_repository();
        let _lifecycle = consumers.lifecycle.write().await;
        let mut files = self.projects.files(&req.project_id).await?;
        files.files.retain(|file| file.binding_id != req.binding_id);
        self.projects.save_files(&req.project_id, &files).await?;
        // Revocation commits first; retries and startup can finish releasing protection.
        // 先提交撤权；重试与启动恢复可继续释放保护。
        self.reconcile_file_consumers().await
    }
}
