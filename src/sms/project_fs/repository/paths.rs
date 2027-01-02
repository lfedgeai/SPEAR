//! Point lookups and bounded directory pages / 点查询与有界目录分页。
use super::*;

impl ProjectFsRepository {
    pub(crate) async fn child(
        &self,
        project: &str,
        parent: &str,
        name: &str,
    ) -> Result<Option<Node>, Status> {
        let Some(id) = self.value(&child_key(project, parent, name)).await? else {
            return Ok(None);
        };
        let id = std::str::from_utf8(&id)
            .map_err(|_| Status::data_loss("Invalid filesystem child index"))?;
        let node = self
            .node(project, id)
            .await?
            .ok_or_else(|| Status::data_loss("Dangling filesystem child index"))?;
        if node.parent_id != parent || node.name != name {
            return Err(Status::data_loss("Mismatched filesystem child index"));
        }
        Ok(Some(node))
    }

    /// None is the implicit root; absent named entries return NotFound.
    /// None 表示隐式根；不存在的命名条目返回 NotFound。
    pub(crate) async fn resolve(&self, project: &str, path: &str) -> Result<Option<Node>, Status> {
        let parts = components(path)?;
        let mut result: Option<Node> = None;
        for part in parts {
            if result.as_ref().is_some_and(|n| !n.is_directory()) {
                return Err(fs_error("ENOTDIR"));
            }
            let parent = result.as_ref().map_or("", |n| n.id.as_str());
            result = Some(
                self.child(project, parent, part)
                    .await?
                    .ok_or_else(|| Status::not_found("Filesystem entry not found"))?,
            );
        }
        if path.ends_with('/') && result.as_ref().is_some_and(|n| !n.is_directory()) {
            return Err(fs_error("ENOTDIR"));
        }
        Ok(result)
    }

    pub(crate) async fn destination(
        &self,
        project: &str,
        path: &str,
    ) -> Result<(String, String), Status> {
        let parts = components(path)?;
        let name = parts.last().ok_or_else(|| fs_error("EBUSY"))?.to_string();
        let parent_path = format!("/{}", parts[..parts.len() - 1].join("/"));
        let parent = self.resolve(project, &parent_path).await?;
        if parent.as_ref().is_some_and(|n| !n.is_directory()) {
            return Err(fs_error("ENOTDIR"));
        }
        Ok((parent.map(|n| n.id).unwrap_or_default(), name))
    }

    pub(crate) async fn children(
        &self,
        project: &str,
        parent: &str,
        after: &str,
        limit: usize,
    ) -> Result<Vec<Node>, Status> {
        let prefix = child_key(project, parent, "");
        let cursor = (!after.is_empty()).then(|| format!("{prefix}{after}"));
        let pairs = self.page(&prefix, cursor.as_deref(), limit).await?;
        let mut nodes = Vec::with_capacity(pairs.len());
        for pair in pairs {
            let name = &pair.key[prefix.len()..];
            validate_name(name).map_err(|_| Status::data_loss("Invalid filesystem child name"))?;
            nodes.push(
                self.child(project, parent, name)
                    .await?
                    .ok_or_else(|| Status::data_loss("Missing filesystem child index"))?,
            );
        }
        Ok(nodes)
    }

    pub(crate) async fn path(&self, project: &str, node: &Node) -> Result<String, Status> {
        self.path_with(project, node, None).await
    }

    /// A hypothetical rename validates ancestry without rewriting descendants.
    /// 用假定重命名校验祖先关系，无需重写后代。
    pub(super) async fn path_with(
        &self,
        project: &str,
        node: &Node,
        replacement: Option<&Node>,
    ) -> Result<String, Status> {
        let mut names = vec![node.name.clone()];
        let mut parent = node.parent_id.clone();
        while !parent.is_empty() {
            if names.len() >= self.config.max_depth {
                return Err(Status::data_loss("Filesystem cycle or depth exceeded"));
            }
            let ancestor = match replacement.filter(|n| n.id == parent) {
                Some(node) => node.clone(),
                None => self
                    .node(project, &parent)
                    .await?
                    .ok_or_else(|| Status::data_loss("Invalid filesystem parent"))?,
            };
            if !ancestor.is_directory() {
                return Err(Status::data_loss("Invalid filesystem parent"));
            }
            names.push(ancestor.name);
            parent = ancestor.parent_id;
        }
        names.reverse();
        let path = format!("/{}", names.join("/"));
        if names.len() > self.config.max_depth || path.len() > 4096 {
            return Err(Status::data_loss("Filesystem path or depth exceeded"));
        }
        Ok(path)
    }

    pub(crate) async fn validate_move(&self, project: &str, node: &Node) -> Result<(), Status> {
        self.path_with(project, node, Some(node)).await?;
        if node.is_directory() {
            self.validate_descendants(project, node, node).await?;
        }
        Ok(())
    }

    /// The moved directory guard freezes its subtree, not unrelated Projects/nodes.
    /// 被移动目录的守卫固定其子树，不扫描无关 Project 或节点。
    fn validate_descendants<'a>(
        &'a self,
        project: &'a str,
        parent: &'a Node,
        replacement: &'a Node,
    ) -> futures::future::BoxFuture<'a, Result<(), Status>> {
        Box::pin(async move {
            let mut cursor = None;
            loop {
                let page = self
                    .children(
                        project,
                        &parent.id,
                        cursor.as_deref().unwrap_or(""),
                        PAGE_SIZE,
                    )
                    .await?;
                if page.is_empty() {
                    break;
                }
                cursor = page.last().map(|node| node.name.clone());
                for descendant in page {
                    self.path_with(project, &descendant, Some(replacement))
                        .await?;
                    if descendant.is_directory() {
                        self.validate_descendants(project, &descendant, replacement)
                            .await?;
                    }
                }
            }
            Ok(())
        })
    }
}
