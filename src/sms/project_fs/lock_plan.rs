//! Discover resource identities from metadata without acquiring domain locks.
//! 仅根据元数据发现资源身份，不获取领域锁。
use super::{
    domain_locks::{Requests, Resource},
    model::{components, fs_error, Entry, Node},
    repository::ProjectFsRepository,
    write_session::WriteMode,
};
use tonic::Status;

pub(super) enum Operation<'a> {
    Read(&'a str),
    List(&'a str),
    Create(&'a str),
    Move(&'a str, &'a str),
    Remove(&'a str),
    Node(&'a str),
    Begin(&'a str, &'a str, WriteMode),
    Session(&'a str),
    MaintainSession(&'a str),
    Publish(&'a str),
}

/// Keep partial discovery on error so coordination can verify it under locks.
/// 发现失败时保留部分资源，使协调流程仍可持锁复核。
#[derive(Default)]
pub(super) struct LockPlan {
    pub(super) requests: Requests,
}

impl LockPlan {
    fn add(&mut self, resource: Resource, exclusive: bool) {
        *self.requests.entry(resource).or_default() |= exclusive;
    }

    fn node(&mut self, node: &Node, exclusive: bool) {
        self.add(Resource::Node(node.id.clone()), exclusive);
        match &node.entry {
            Entry::Directory => self.add(Resource::Directory(node.id.clone()), exclusive),
            Entry::File { content_key, .. } => {
                self.add(Resource::Content(content_key.clone()), exclusive);
            }
        }
    }
}

pub(super) struct LockPlanner<'a> {
    repo: &'a ProjectFsRepository,
    max_depth: usize,
}

impl<'a> LockPlanner<'a> {
    pub(super) fn new(repo: &'a ProjectFsRepository, max_depth: usize) -> Self {
        Self { repo, max_depth }
    }

    /// Populate one attempt; the caller owns acquisition, revalidation and retry.
    /// 填充单次规划；调用方负责获取锁、持锁重验与重试。
    pub(super) async fn discover(
        &self,
        project: &str,
        operation: &Operation<'_>,
        plan: &mut LockPlan,
    ) -> Result<(), Status> {
        plan.add(Resource::Policy, false);
        match operation {
            Operation::Begin(path, id, mode) => {
                plan.add(Resource::WriteQuota, true);
                plan.add(Resource::Session((*id).into()), true);
                plan.add(Resource::Content((*id).into()), true);
                // Retry binds the stored identity, even after a namespace change.
                // 重试绑定已保存身份，即使命名空间已经改变。
                if self.repo.write_session(project, id).await?.is_none() {
                    self.trace_path(project, path, *mode == WriteMode::Create, false, plan)
                        .await?;
                    if *mode == WriteMode::Append {
                        if let Some(node) = self.repo.resolve(project, path).await? {
                            if let Entry::File { content_key, .. } = node.entry {
                                plan.add(Resource::Content(content_key), true);
                            }
                        }
                    }
                }
            }
            Operation::Session(id) | Operation::MaintainSession(id) | Operation::Publish(id) => {
                if matches!(operation, Operation::MaintainSession(_)) {
                    plan.add(Resource::WriteQuota, true);
                }
                plan.add(Resource::Session((*id).into()), true);
                if let Some(session) = self.repo.write_session(project, id).await? {
                    for content in session.pinned_content() {
                        plan.add(Resource::Content(content.into()), true);
                    }
                    if matches!(operation, Operation::Publish(_)) && session.state.active() {
                        let create = session.mode == WriteMode::Create;
                        plan.add(Resource::Node(session.node.id.clone()), true);
                        let current = self.repo.node(project, &session.node.id).await?;
                        let target = current.as_ref().unwrap_or(&session.node);
                        plan.node(target, true);
                        plan.add(
                            Resource::Name(target.parent_id.clone(), target.name.clone()),
                            create,
                        );
                        if create {
                            plan.add(Resource::NodeQuota, true);
                        }
                        // Missing ancestry is a durable conflict, not a discovery failure.
                        // 祖先缺失应保存为持久冲突，不作为发现阶段失败。
                        match self.trace_ancestors(project, &target.parent_id, plan).await {
                            Err(error)
                                if matches!(
                                    error.code(),
                                    tonic::Code::Aborted | tonic::Code::FailedPrecondition
                                ) => {}
                            result => result?,
                        }
                    }
                }
            }
            Operation::Read(path) | Operation::List(path) => {
                self.trace_path(
                    project,
                    path,
                    false,
                    matches!(operation, Operation::List(_)),
                    plan,
                )
                .await?;
            }
            Operation::Create(path) => {
                plan.add(Resource::NodeQuota, true);
                self.trace_path(project, path, true, true, plan).await?;
            }
            Operation::Move(source, destination) => {
                self.trace_path(project, source, false, true, plan).await?;
                self.trace_path(project, destination, true, true, plan)
                    .await?;
            }
            Operation::Remove(path) => {
                plan.add(Resource::NodeQuota, true);
                self.trace_path(project, path, false, true, plan).await?;
            }
            Operation::Node(id) => {
                plan.add(Resource::Node((*id).into()), false);
                if let Some(node) = self.repo.node(project, id).await? {
                    plan.node(&node, false);
                }
            }
        }
        Ok(())
    }

    async fn trace_path(
        &self,
        project: &str,
        path: &str,
        destination: bool,
        exclusive: bool,
        plan: &mut LockPlan,
    ) -> Result<(), Status> {
        let parts = components(path)?;
        let mut parent = String::new();
        for (index, name) in parts.iter().enumerate() {
            let last = index + 1 == parts.len();
            plan.add(Resource::Directory(parent.clone()), false);
            plan.add(
                Resource::Name(parent.clone(), (*name).into()),
                last && exclusive,
            );
            let Some(node) = self.repo.child(project, &parent, name).await? else {
                return if last && destination {
                    Ok(())
                } else {
                    Err(Status::not_found("Filesystem entry not found"))
                };
            };
            if last {
                plan.node(&node, exclusive);
                if path.ends_with('/') && !node.is_directory() {
                    return Err(fs_error("ENOTDIR"));
                }
            } else if !node.is_directory() {
                return Err(fs_error("ENOTDIR"));
            }
            parent = node.id;
        }
        if parts.is_empty() {
            plan.add(Resource::Directory(String::new()), exclusive);
        }
        Ok(())
    }

    async fn trace_ancestors(
        &self,
        project: &str,
        parent: &str,
        plan: &mut LockPlan,
    ) -> Result<(), Status> {
        let mut parent = parent.to_owned();
        for _ in 0..self.max_depth {
            plan.add(Resource::Directory(parent.clone()), false);
            if parent.is_empty() {
                return Ok(());
            }
            let node = self
                .repo
                .node(project, &parent)
                .await?
                .ok_or_else(|| Status::aborted("Parent directory was removed"))?;
            if !node.is_directory() {
                return Err(fs_error("ENOTDIR"));
            }
            parent = node.parent_id;
        }
        Err(Status::aborted("Filesystem directory depth exceeded"))
    }
}

#[cfg(test)]
#[path = "lock_plan_session_tests.rs"]
mod session_tests;
#[cfg(test)]
#[path = "lock_plan_tests.rs"]
mod tests;
