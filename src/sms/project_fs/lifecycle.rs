//! Handle expiry and immutable-content reclamation / 句柄过期与不可变内容回收。
use super::{content::storage_error, service::ProjectFileSystem, handles::HandleBody};
use futures::TryStreamExt;
use std::sync::atomic::Ordering;
use tokio::time::Instant;
use tonic::Status;

impl ProjectFileSystem {
    /// Sweep at least once per idle window / 至少每个空闲周期执行一次回收。
    pub(crate) fn maintenance_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.config.handle_idle_secs.min(30))
    }

    pub(crate) async fn expire_handles(&self) {
        for handle in self.handles.all() {
            // In-flight operations own the state; never reverse state -> Project lock order.
            // 进行中的操作持有状态锁；不得反转 状态 -> Project 的锁顺序。
            let Ok(mut state) = handle.state.try_lock() else {
                continue;
            };
            if state.expires <= Instant::now() || handle.cancel.is_cancelled() {
                handle.cancel.cancel();
                state.body = HandleBody::Aborted;
                handle.active.store(false, Ordering::Release);
                self.handles.remove(&handle.id);
            }
        }
        self.prune_locks();
    }

    pub(crate) async fn collect_garbage(&self) -> Result<usize, Status> {
        self.expire_handles().await;
        // Confirm prior metadata before considering any content for reclamation.
        // 考虑回收任何内容前，先确认此前元数据已持久化。
        self.repo.sync().await?;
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
            let _membership = self.projects.membership.read().await;
            let lock = self.lock(project);
            let _guard = lock.lock().await;
            if !self.handles.protects(project, key) && !self.repo.has_content(project, key).await?
            {
                self.content.delete(project, key).await?;
                removed += 1;
            }
            // Avoid retaining one lock entry for every historical project in a scan.
            // 避免一次扫描为每个历史项目保留一个锁条目。
            drop(_guard);
            drop(lock);
            drop(_membership);
            self.prune_locks();
        }
        Ok(removed)
    }
}
