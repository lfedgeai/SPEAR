//! Optimistic lock-set discovery followed by guarded path revalidation.
//! 乐观发现锁集合，加锁后重新校验路径。
use super::{
    domain_locks::{MutationGuards, Requests, Resource},
    lock_plan::{LockPlan, LockPlanner, Operation},
    service::ProjectFileSystem,
};
use tonic::Status;

impl ProjectFileSystem {
    /// Discover, acquire and verify a complete set; never upgrade held locks.
    /// 发现、获取并复核完整集合；绝不升级已持有的锁。
    pub(super) async fn coordinate(
        &self,
        project: &str,
        operation: Operation<'_>,
    ) -> Result<MutationGuards, Status> {
        let planner = LockPlanner::new(&self.repo, self.config.max_depth);
        for _ in 0..8 {
            let mut proposed = LockPlan::default();
            // Speculative errors can be transient index/node races; verify under locks.
            // 乐观读取的错误可能来自索引与节点间竞态，必须持锁确认。
            let _ = planner.discover(project, &operation, &mut proposed).await;
            let guards = self.domain_locks.acquire(project, &proposed.requests).await;
            let mut verified = LockPlan::default();
            let result = planner.discover(project, &operation, &mut verified).await;
            if proposed.requests == verified.requests {
                result?;
                return Ok(guards);
            }
            // Never extend or upgrade a held set; all contenders use one total order.
            // 不扩展或升级已持有的锁集合；所有请求遵循同一全序。
            drop(guards);
        }
        Err(Status::aborted(
            "Filesystem namespace changed; retry the operation",
        ))
    }

    pub(super) async fn resource_guard(
        &self,
        project: &str,
        resource: Resource,
        exclusive: bool,
    ) -> MutationGuards {
        self.domain_locks
            .acquire(project, &Requests::from([(resource, exclusive)]))
            .await
    }
}
