//! Recovery, protected content claims and lock-free remote reclamation.
//! 恢复、受保护的内容认领与锁外远端回收。
use super::{
    content::storage_error, domain_locks::Resource, repository::PublicationGuards,
    service::ProjectFileSystem,
};
use futures::TryStreamExt;
use tonic::Status;

impl ProjectFileSystem {
    /// Sweep at least once per idle window / 至少每个空闲周期执行一次回收。
    pub(crate) fn maintenance_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.config.handle_idle_secs.min(30))
    }

    pub(crate) async fn collect_garbage(&self) -> Result<usize, Status> {
        self.expire_handles().await;
        // Confirm prior metadata before considering any content for reclamation.
        // 考虑回收任何内容前，先确认此前元数据已持久化。
        self.repo.sync().await?;
        self.expire_writes(chrono::Utc::now().timestamp_millis())
            .await?;
        let mut removed = 0;
        let mut entries = self.content.objects().await?;
        while let Some(entry) = entries.try_next().await.map_err(storage_error)? {
            if !entry.metadata().is_file() {
                continue;
            }
            let mut parts = entry.path().split('/');
            let (Some(project), Some("content"), Some(key), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if ![project, key]
                .iter()
                .all(|s| uuid::Uuid::parse_str(s).is_ok_and(|id| id.to_string() == *s))
            {
                continue;
            }
            let membership = self.projects.membership.clone().read_owned().await;
            let guard = self
                .resource_guard(project, Resource::Content(key.into()), true)
                .await;
            if !self.handles.protects(project, key)
                && !self.read_pins.protects(project, key)
                && self
                    .repo
                    .claim_content(
                        project,
                        key,
                        PublicationGuards {
                            _membership: membership,
                            _domains: guard,
                            _task_access: None,
                        },
                    )
                    .await?
            {
                // DELETING is durable; release all domain guards before remote IO.
                // DELETING 已持久化，在远端 IO 前释放所有领域守卫。
                self.content.delete(project, key).await?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}
