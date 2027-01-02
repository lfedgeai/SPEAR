//! Bounded expiry and owner cleanup use the same session/content guards as requests.
//! 有界过期与 owner 清理使用和请求相同的会话及内容守卫。
use super::WriteChange;
use crate::sms::project_fs::{
    lock_plan::Operation,
    repository::PublicationGuards,
    service::ProjectFileSystem,
    types::FsAccessContext,
    write_session::{deadline, WriteState},
};
use tonic::Status;

impl ProjectFileSystem {
    pub(in crate::sms::project_fs) async fn expire_writes(
        &self,
        time: i64,
    ) -> Result<usize, Status> {
        let mut changed = 0;
        for candidate in self.repo.due_writes(time).await? {
            let membership = self.projects.membership.clone().read_owned().await;
            let guards = self
                .coordinate(
                    &candidate.access.project,
                    Operation::MaintainSession(&candidate.id),
                )
                .await?;
            let Some(previous) = self
                .repo
                .write_session(&candidate.access.project, &candidate.id)
                .await?
            else {
                continue;
            };
            if previous.expires_at_ms > time {
                continue;
            }
            if previous.state.active() {
                let mut expired = previous.clone();
                expired.state = WriteState::Expired;
                expired.expires_at_ms = deadline(time, self.config.result_retention_secs)?;
                self.repo
                    .update_session(
                        &previous,
                        &expired,
                        PublicationGuards {
                            _membership: membership,
                            _domains: guards,
                            _task_access: None,
                        },
                    )
                    .await?;
            } else {
                self.repo
                    .forget_session(
                        &previous,
                        PublicationGuards {
                            _membership: membership,
                            _domains: guards,
                            _task_access: None,
                        },
                    )
                    .await?;
            }
            changed += 1;
        }
        Ok(changed)
    }

    pub(in crate::sms::project_fs) async fn abort_write_owner(
        &self,
        access: &FsAccessContext,
    ) -> Result<(), Status> {
        // Each page terminates its entries, removing them from the active owner index.
        // 每页将其中会话转为终态，从活动 owner 索引移除。
        loop {
            let ids = self.repo.owner_writes(access).await?;
            if ids.is_empty() {
                return Ok(());
            }
            for id in ids {
                match self.change_write(access, &id, WriteChange::Abort).await {
                    Ok(_) => {}
                    Err(error) if error.code() == tonic::Code::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
}
