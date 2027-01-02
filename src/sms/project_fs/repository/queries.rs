//! Metadata queries share the repository's publication admission.
//! 元数据查询共用仓储的发布准入屏障。
use super::*;

impl ProjectFsRepository {
    pub(crate) async fn node(&self, project: &str, id: &str) -> Result<Option<Node>, Status> {
        let key = node_key(project, id);
        self.value(&key)
            .await?
            .map(|bytes| decode_node(&key, project, &bytes))
            .transpose()
    }

    pub(crate) async fn count(&self, project: &str) -> Result<usize, Status> {
        match self.value(&stats_key(project)).await? {
            None => Ok(0),
            Some(bytes) => {
                let count: usize = serde_json::from_slice(&bytes)
                    .map_err(|_| Status::data_loss("Invalid filesystem node count"))?;
                if count > self.config.max_nodes {
                    return Err(Status::resource_exhausted("Filesystem node limit exceeded"));
                }
                Ok(count)
            }
        }
    }

    pub(crate) async fn has_content(&self, project: &str, content: &str) -> Result<bool, Status> {
        let Some(id) = self.value(&content_key(project, content)).await? else {
            return Ok(false);
        };
        let id = std::str::from_utf8(&id)
            .map_err(|_| Status::data_loss("Invalid filesystem content index"))?;
        let node = self
            .node(project, id)
            .await?
            .ok_or_else(|| Status::data_loss("Dangling filesystem content index"))?;
        if node_content(&node) != Some(content) {
            return Err(Status::data_loss("Mismatched filesystem content index"));
        }
        Ok(true)
    }

    pub(crate) async fn writable(&self, project: &str) -> Result<bool, Status> {
        match self.value(&format!("project:fs:write:{project}")).await? {
            None => Ok(false),
            Some(value) if value == b"true" => Ok(true),
            Some(value) if value == b"false" => Ok(false),
            _ => Err(Status::data_loss("Invalid filesystem access mode")),
        }
    }

    /// Epoch changes share the policy batch, preventing revoke/regrant resurrection.
    /// epoch 与策略同批变更，防止撤权再授权复活旧会话。
    pub(in crate::sms::project_fs) async fn write_epoch(
        &self,
        project: &str,
    ) -> Result<u64, Status> {
        match self
            .value(&format!("project:fs:write_epoch:{project}"))
            .await?
        {
            None => Ok(0),
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| Status::data_loss("Invalid filesystem write epoch")),
        }
    }
}
