//! Small atomic metadata publications retain domain locks until completion.
//! 小型原子元数据提交持锁至完成。
use super::*;

impl ProjectFsRepository {
    pub(crate) async fn save(
        &self,
        project: &str,
        node: &Node,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let bytes = serde_json::to_vec(node)
            .map_err(|_| Status::internal("Cannot encode filesystem node"))?;
        decode_node(&node_key(project, &node.id), project, &bytes)?;
        self.path(project, node).await?;
        let old = self.node(project, &node.id).await?;
        if self
            .child(project, &node.parent_id, &node.name)
            .await?
            .is_some_and(|existing| existing.id != node.id)
        {
            return Err(Status::already_exists("Filesystem entry exists"));
        }
        let mut count = self.count(project).await?;
        if old.is_none() {
            count = count
                .checked_add(1)
                .filter(|n| *n <= self.config.max_nodes)
                .ok_or_else(|| Status::resource_exhausted("Filesystem node limit exceeded"))?;
        }
        let mut mutations = Vec::with_capacity(6);
        if let Some(old) = old {
            mutations.push(KvMutation::Delete(child_key(
                project,
                &old.parent_id,
                &old.name,
            )));
            if let Some(content) = node_content(&old) {
                mutations.push(KvMutation::Delete(content_key(project, content)));
            }
        }
        if let Some(content) = node_content(node) {
            if self
                .value(&content_key(project, content))
                .await?
                .is_some_and(|id| id != node.id.as_bytes())
            {
                return Err(Status::data_loss("Duplicate filesystem content identity"));
            }
            mutations.push(KvMutation::Put(
                content_key(project, content),
                node.id.as_bytes().to_vec(),
            ));
        }
        mutations.push(KvMutation::Put(node_key(project, &node.id), bytes));
        mutations.push(KvMutation::Put(
            child_key(project, &node.parent_id, &node.name),
            node.id.as_bytes().to_vec(),
        ));
        mutations.push(KvMutation::Put(
            stats_key(project),
            count.to_string().into_bytes(),
        ));
        self.publish(mutations, guards).await
    }

    pub(crate) async fn remove(
        &self,
        project: &str,
        node: &Node,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let count = self
            .count(project)
            .await?
            .checked_sub(1)
            .ok_or_else(|| Status::data_loss("Missing filesystem node count"))?;
        let mut mutations = vec![
            KvMutation::Delete(node_key(project, &node.id)),
            KvMutation::Delete(child_key(project, &node.parent_id, &node.name)),
            if count == 0 {
                KvMutation::Delete(stats_key(project))
            } else {
                KvMutation::Put(stats_key(project), count.to_string().into_bytes())
            },
        ];
        if let Some(content) = node_content(node) {
            mutations.push(KvMutation::Delete(content_key(project, content)));
        }
        self.publish(mutations, guards).await
    }

    pub(crate) async fn set_writable(
        &self,
        project: &str,
        value: bool,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        self.publish(
            vec![KvMutation::Put(
                format!("project:fs:write:{project}"),
                value.to_string().into_bytes(),
            )],
            guards,
        )
        .await
    }

    async fn publish(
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
        let mut uncertain = self.uncertain.lock().await;
        if *uncertain {
            self.kv
                .sync()
                .await
                .map_err(crate::sms::services::error::SmsError::from)
                .map_err(Status::from)?;
            *uncertain = false;
        }
        // Set before awaiting so unexpected cancellation also forces a barrier.
        // 等待前标记，意外取消也会要求持久化屏障。
        *uncertain = true;
        match self.kv.apply_atomic(mutations).await {
            Ok(()) => {
                *uncertain = false;
                Ok(())
            }
            Err(AtomicWriteError::Rejected(error)) => {
                *uncertain = false;
                Err(Status::failed_precondition(error))
            }
            Err(AtomicWriteError::Unknown(error)) => Err(Status::unavailable(error)),
        }
    }
}
