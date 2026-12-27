//! Explicit layout activation and bounded consistency validation.
//! 显式布局激活与有界一致性校验。
use super::*;

impl ProjectFsRepository {
    /// Read-only preflight; callers verify the content namespace before activation.
    /// 只读预检；调用方在激活前验证内容命名空间。
    pub(crate) async fn requires_activation(&self) -> Result<bool, Status> {
        Ok(self.value(LAYOUT_KEY).await?.is_none())
    }

    pub(crate) async fn initialize(&self) -> Result<(), Status> {
        self.sync().await?;
        match self.value(LAYOUT_KEY).await? {
            Some(value) if value == LAYOUT => {}
            Some(_) => {
                return Err(Status::failed_precondition(
                    "Unsupported ProjectFS metadata layout",
                ))
            }
            None => {
                if !self.page("project:fs:", None, 1).await?.is_empty() {
                    return Err(Status::failed_precondition(
                        "Existing ProjectFS metadata requires offline migration",
                    ));
                }
                // Do not adopt legacy nodes or write a marker before checking the namespace.
                // 先检查命名空间，绝不接管旧节点或提前写入标记。
                self.apply(&[KvMutation::Put(LAYOUT_KEY.into(), LAYOUT.to_vec())])
                    .await?;
            }
        }
        self.validate().await
    }

    /// Startup does not retain nodes, project lists or derived trees.
    /// 启动不保留节点集合、项目列表或派生目录树。
    async fn validate(&self) -> Result<(), Status> {
        let mut cursor = None;
        loop {
            let page = self
                .page("project:fs:", cursor.as_deref(), PAGE_SIZE)
                .await?;
            if page.is_empty() {
                return Ok(());
            }
            cursor = page.last().map(|p| p.key.clone());
            for pair in page {
                if pair.key == LAYOUT_KEY {
                    continue;
                }
                let parts: Vec<_> = pair.key.split(':').collect();
                match parts.as_slice() {
                    ["project", "fs", "node", project, _id] => {
                        let node = decode_node(&pair.key, project, &pair.value)?;
                        self.path(project, &node).await?;
                        if self
                            .child(project, &node.parent_id, &node.name)
                            .await?
                            .as_ref()
                            != Some(&node)
                            || self.count(project).await? == 0
                        {
                            return Err(Status::data_loss("Missing filesystem node indexes"));
                        }
                        if let Some(content) = node_content(&node) {
                            if !self.has_content(project, content).await? {
                                return Err(Status::data_loss("Missing filesystem content index"));
                            }
                        }
                    }
                    ["project", "fs", "child", project, parent, name] => {
                        self.child(project, parent, name).await?;
                    }
                    ["project", "fs", "content_ref", project, content] => {
                        self.has_content(project, content).await?;
                    }
                    ["project", "fs", "stats", project] => {
                        self.validate_count(project).await?;
                    }
                    ["project", "fs", "write", project] => {
                        self.writable(project).await?;
                    }
                    _ => return Err(Status::data_loss("Unknown ProjectFS metadata key")),
                }
            }
        }
    }

    async fn validate_count(&self, project: &str) -> Result<(), Status> {
        let expected = self.count(project).await?;
        let prefix = node_key(project, "");
        let mut cursor = None;
        let mut actual = 0usize;
        loop {
            let page = self.page(&prefix, cursor.as_deref(), PAGE_SIZE).await?;
            if page.is_empty() {
                break;
            }
            actual += page.len();
            if actual > self.config.max_nodes {
                return Err(Status::resource_exhausted("Filesystem node limit exceeded"));
            }
            cursor = page.last().map(|p| p.key.clone());
        }
        if actual != expected {
            return Err(Status::data_loss("Mismatched filesystem node count"));
        }
        Ok(())
    }
}
