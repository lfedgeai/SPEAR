//! One admission/recovery boundary protects every KV read and atomic publication.
//! 唯一准入与恢复边界保护所有 KV 读取及原子发布。
use super::*;

impl ProjectFsRepository {
    /// Failed barriers leave recovery pending and prohibit reclamation.
    /// 屏障失败时保留待恢复状态，禁止内容回收。
    pub(crate) async fn sync(&self) -> Result<(), Status> {
        self.publication.sync(self.kv.as_ref()).await
    }

    pub(super) async fn value(&self, key: &str) -> Result<Option<Vec<u8>>, Status> {
        let _admission = self.publication.admit(self.kv.as_ref()).await?;
        self.kv
            .get(&key.to_owned())
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)
    }

    pub(super) async fn page(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<KvPair>, Status> {
        let _admission = self.publication.admit(self.kv.as_ref()).await?;
        self.kv
            .scan_prefix_page(prefix, after, limit, false)
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)
    }

    pub(super) async fn publish(
        &self,
        mutations: Vec<KvMutation>,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let repo = self.clone();
        tokio::spawn(async move {
            // A detached request cannot release these guards while native IO still runs.
            // 请求分离后，原生 IO 仍运行时不能释放这些守卫。
            let _guards = guards;
            repo.apply(&mutations).await
        })
        .await
        .map_err(|_| Status::unavailable("Filesystem publication task failed"))?
    }

    pub(super) async fn apply(&self, mutations: &[KvMutation]) -> Result<(), Status> {
        let _admission = self.publication.admit(self.kv.as_ref()).await?;
        // The attempt drops before admission, including on panic/cancellation.
        // 包括 panic/取消在内，attempt 先于准入守卫析构并标记恢复。
        let mut attempt = self.publication.attempt();
        match self.kv.apply_atomic(mutations).await {
            Ok(()) => {
                attempt.confirm();
                Ok(())
            }
            Err(AtomicWriteError::Rejected(error)) => {
                attempt.confirm();
                Err(Status::failed_precondition(error))
            }
            Err(AtomicWriteError::Unknown(error)) => Err(Status::unavailable(error)),
        }
    }
}
