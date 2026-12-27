//! Authoritative nodes and atomic indexes, without resident trees.
//! 权威节点与原子索引，不常驻整棵目录树。
use super::{
    config::ProjectFsConfig,
    model::{components, fs_error, validate_name, Entry, Node},
};
use crate::storage::kv::{AtomicWriteError, KvMutation, KvPair, KvStore};
use std::sync::Arc;
use tokio::sync::{Mutex, OwnedMutexGuard, OwnedRwLockReadGuard};
use tonic::Status;

mod layout;
mod paths;
mod publication;
#[cfg(test)]
mod test_kv;
#[cfg(test)]
mod tests;

const PAGE_SIZE: usize = 128;
const MAX_NODE_BYTES: usize = 8192;
const LAYOUT_KEY: &str = "project:fs:layout";
const LAYOUT: &[u8] = b"indexed-v1";

/// Guards travel with native publication even if the request is cancelled.
/// 原生提交始终携带锁守卫，即使请求被取消也不提前释放。
pub(super) type PublicationGuards = (OwnedRwLockReadGuard<()>, OwnedMutexGuard<()>);

#[derive(Clone)]
pub(crate) struct ProjectFsRepository {
    kv: Arc<dyn KvStore>,
    config: ProjectFsConfig,
    // Serialize barriers with commits; true means acknowledgement is uncertain.
    // 将持久化屏障与提交串行化；true 表示提交确认未知。
    uncertain: Arc<Mutex<bool>>,
}

impl ProjectFsRepository {
    pub(crate) fn new(kv: Arc<dyn KvStore>, config: ProjectFsConfig) -> Self {
        Self {
            kv,
            config,
            uncertain: Arc::new(Mutex::new(false)),
        }
    }

    async fn ready(&self) -> Result<(), Status> {
        let mut uncertain = self.uncertain.lock().await;
        if *uncertain {
            self.kv
                .sync()
                .await
                .map_err(crate::sms::services::error::SmsError::from)
                .map_err(Status::from)?;
            *uncertain = false;
        }
        Ok(())
    }

    /// Failed barriers leave recovery pending and prohibit reclamation.
    /// 屏障失败时保留待恢复状态，禁止内容回收。
    pub(crate) async fn sync(&self) -> Result<(), Status> {
        let mut uncertain = self.uncertain.lock().await;
        *uncertain = true;
        self.kv
            .sync()
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)?;
        *uncertain = false;
        Ok(())
    }

    async fn value(&self, key: &str) -> Result<Option<Vec<u8>>, Status> {
        self.ready().await?;
        self.kv
            .get(&key.to_owned())
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)
    }

    async fn page(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<KvPair>, Status> {
        self.ready().await?;
        self.kv
            .scan_prefix_page(prefix, after, limit, false)
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)
    }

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
}

fn node_key(project: &str, id: &str) -> String {
    format!("project:fs:node:{project}:{id}")
}
fn child_key(project: &str, parent: &str, name: &str) -> String {
    format!("project:fs:child:{project}:{parent}:{name}")
}
fn content_key(project: &str, content: &str) -> String {
    format!("project:fs:content_ref:{project}:{content}")
}
fn stats_key(project: &str) -> String {
    format!("project:fs:stats:{project}")
}
fn node_content(node: &Node) -> Option<&str> {
    match &node.entry {
        Entry::File { content_key, .. } => Some(content_key),
        Entry::Directory => None,
    }
}
fn canonical_uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}
fn decode_node(key: &str, project: &str, bytes: &[u8]) -> Result<Node, Status> {
    if bytes.len() > MAX_NODE_BYTES {
        return Err(Status::data_loss("Filesystem node exceeds metadata limit"));
    }
    let node: Node =
        serde_json::from_slice(bytes).map_err(|_| Status::data_loss("Invalid filesystem node"))?;
    if key != node_key(project, &node.id)
        || node.schema_version != 1
        || node.revision == 0
        || !canonical_uuid(&node.id)
        || (!node.parent_id.is_empty() && !canonical_uuid(&node.parent_id))
        || validate_name(&node.name).is_err()
    {
        return Err(Status::data_loss("Invalid filesystem node identity"));
    }
    if let Entry::File {
        content_key,
        content_revision,
        ..
    } = &node.entry
    {
        if !canonical_uuid(content_key) || *content_revision == 0 {
            return Err(Status::data_loss("Invalid filesystem content reference"));
        }
    }
    Ok(node)
}
