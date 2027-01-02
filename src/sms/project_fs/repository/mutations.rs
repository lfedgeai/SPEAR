//! Namespace/content batches delegate execution to the shared publication boundary.
//! 命名空间与内容批次交给共享发布边界执行。
use super::*;

impl ProjectFsRepository {
    pub(crate) async fn create_node(
        &self,
        project: &str,
        node: &Node,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let mutations = self.create_mutations(project, node).await?;
        self.publish(mutations, guards).await
    }

    /// Both durable sessions and namespace operations use the same domain batch.
    /// 持久会话与命名空间操作复用同一领域批次构造逻辑。
    pub(super) async fn create_mutations(
        &self,
        project: &str,
        node: &Node,
    ) -> Result<Vec<KvMutation>, Status> {
        let bytes = self.encode_node(project, node).await?;
        if self.node(project, &node.id).await?.is_some()
            || self
                .child(project, &node.parent_id, &node.name)
                .await?
                .is_some()
        {
            return Err(Status::already_exists("Filesystem entry exists"));
        }
        let count = self
            .count(project)
            .await?
            .checked_add(1)
            .filter(|n| *n <= self.config.max_nodes)
            .ok_or_else(|| Status::resource_exhausted("Filesystem node limit exceeded"))?;
        let mut mutations = vec![
            KvMutation::Put(stats_key(project), count.to_string().into_bytes()),
            KvMutation::Put(
                child_key(project, &node.parent_id, &node.name),
                node.id.as_bytes().to_vec(),
            ),
            KvMutation::Put(node_key(project, &node.id), bytes),
        ];
        self.add_content(project, node, &mut mutations).await?;
        Ok(mutations)
    }

    /// Content publication cannot change namespace or quota keys.
    /// 内容发布不能修改命名空间或配额键。
    pub(super) async fn replace_mutations(
        &self,
        project: &str,
        node: &Node,
    ) -> Result<Vec<KvMutation>, Status> {
        let bytes = self.encode_node(project, node).await?;
        let old = self
            .node(project, &node.id)
            .await?
            .ok_or_else(|| Status::aborted("File was deleted"))?;
        if old.parent_id != node.parent_id || old.name != node.name {
            return Err(Status::aborted("Filesystem namespace changed"));
        }
        let Some(previous) = node_content(&old) else {
            return Err(fs_error("EISDIR"));
        };
        if node_content(node).is_none_or(|content| content == previous) {
            return Err(Status::failed_precondition(
                "Expected a new content identity",
            ));
        }
        let mut mutations = vec![
            KvMutation::Delete(content_key(project, previous)),
            KvMutation::Put(node_key(project, &node.id), bytes),
        ];
        self.add_content(project, node, &mut mutations).await?;
        Ok(mutations)
    }

    /// Rename retains content references and the exact node count.
    /// 改名保留内容引用以及精确节点计数。
    pub(crate) async fn move_node(
        &self,
        project: &str,
        node: &Node,
        guards: PublicationGuards,
    ) -> Result<(), Status> {
        let bytes = self.encode_node(project, node).await?;
        let old = self
            .node(project, &node.id)
            .await?
            .ok_or_else(|| Status::aborted("Filesystem entry was deleted"))?;
        if old.entry != node.entry || old.last_commit_id != node.last_commit_id {
            return Err(Status::aborted("Filesystem content changed"));
        }
        if self
            .child(project, &node.parent_id, &node.name)
            .await?
            .is_some_and(|existing| existing.id != node.id)
        {
            return Err(Status::already_exists("Filesystem entry exists"));
        }
        self.publish(
            vec![
                KvMutation::Delete(child_key(project, &old.parent_id, &old.name)),
                KvMutation::Put(
                    child_key(project, &node.parent_id, &node.name),
                    node.id.as_bytes().to_vec(),
                ),
                KvMutation::Put(node_key(project, &node.id), bytes),
            ],
            guards,
        )
        .await
    }

    async fn encode_node(&self, project: &str, node: &Node) -> Result<Vec<u8>, Status> {
        let bytes = serde_json::to_vec(node)
            .map_err(|_| Status::internal("Cannot encode filesystem node"))?;
        decode_node(&node_key(project, &node.id), project, &bytes)?;
        self.path(project, node).await?;
        Ok(bytes)
    }

    async fn add_content(
        &self,
        project: &str,
        node: &Node,
        mutations: &mut Vec<KvMutation>,
    ) -> Result<(), Status> {
        if let Some(content) = node_content(node) {
            if self.content_state(project, content).await? == Some(ContentState::Deleting) {
                return Err(Status::aborted("Content is being deleted"));
            }
            if self.value(&content_key(project, content)).await?.is_some() {
                return Err(Status::data_loss("Duplicate filesystem content identity"));
            }
            mutations.push(KvMutation::Put(
                content_key(project, content),
                node.id.as_bytes().to_vec(),
            ));
        }
        Ok(())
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
        let epoch = self
            .write_epoch(project)
            .await?
            .checked_add(1)
            .ok_or_else(|| Status::out_of_range("Write permission epoch exhausted"))?;
        self.publish(
            vec![
                KvMutation::Put(
                    format!("project:fs:write:{project}"),
                    value.to_string().into_bytes(),
                ),
                KvMutation::Put(
                    format!("project:fs:write_epoch:{project}"),
                    epoch.to_string().into_bytes(),
                ),
            ],
            guards,
        )
        .await
    }
}
