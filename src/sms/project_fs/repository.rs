//! Authoritative nodes and atomic indexes, without resident trees.
//! 权威节点与原子索引，不常驻整棵目录树。
use super::{
    config::ProjectFsConfig,
    model::{components, fs_error, validate_name, Entry, Node},
};
use crate::storage::kv::{AtomicWriteError, KvMutation, KvPair, KvStore};
use std::sync::Arc;
use tokio::sync::OwnedRwLockReadGuard;
use tonic::Status;

mod barrier;
#[cfg(test)]
#[path = "repository/tests/coordination_tests.rs"]
mod coordination_tests;
mod layout;
#[cfg(all(test, feature = "rocksdb"))]
#[path = "repository/tests/layout_tests.rs"]
mod layout_tests;
mod paths;
mod protections;
// Domain batches and guarded KV access share this repository, not separate stores.
// 领域批次与受屏障保护的 KV 访问共用本仓储，不拆分独立存储。
mod mutations;
mod publication;
mod queries;
#[cfg(test)]
#[path = "repository/tests/read_lifecycle.rs"]
mod read_lifecycle_tests;
mod sessions;
pub(super) use protections::ContentState;
// Keep test-only modules as repository children for private access.
// 测试专用模块仍作为仓储子模块，以保留私有访问边界。
#[cfg(all(test, feature = "sms-rustfs"))]
#[path = "repository/test_support/upload_server.rs"]
pub(super) mod commit_test_support;
#[cfg(all(test, feature = "sms-rustfs"))]
#[path = "repository/tests/control_tests.rs"]
mod control_tests;
#[cfg(test)]
#[path = "repository/tests/project_deletion_tests.rs"]
mod project_deletion_tests;
#[cfg(test)]
#[path = "repository/tests/publication_tests.rs"]
mod publication_tests;
#[cfg(all(test, feature = "sms-rustfs"))]
#[path = "repository/tests/runtime_lifecycle.rs"]
mod runtime_lifecycle_tests;
#[cfg(all(test, feature = "sms-rustfs"))]
#[path = "repository/tests/session_commit_tests.rs"]
mod session_commit_tests;
#[cfg(test)]
#[path = "repository/tests/session_tests.rs"]
mod session_tests;
#[cfg(test)]
#[path = "repository/tests/session_transitions.rs"]
mod session_transition_tests;
mod session_validation;
#[cfg(test)]
#[path = "repository/test_support/observed_kv.rs"]
mod test_kv;
#[cfg(test)]
#[path = "repository/tests/nodes.rs"]
mod tests;

const PAGE_SIZE: usize = 128;
const MAX_NODE_BYTES: usize = 8192;
const LAYOUT_KEY: &str = "project:fs:layout";
// Durable sessions and content protections are required, without legacy migration.
// 必须使用持久会话与内容保护，不迁移旧布局。
const LAYOUT: &[u8] = b"distributed-write-v1";

/// Guards travel with native publication even if the request is cancelled.
/// 原生提交始终携带锁守卫，即使请求被取消也不提前释放。
/// Field order preserves the previous tuple's release order; none is extracted early.
/// 字段顺序保留原元组的释放顺序；任何守卫都不提前取出。
pub(super) struct PublicationGuards {
    pub(super) _membership: OwnedRwLockReadGuard<()>,
    pub(super) _domains: super::domain_locks::MutationGuards,
    pub(super) _task_access: Option<crate::sms::task_repository::TaskAccessLease>,
}

#[derive(Clone)]
pub(crate) struct ProjectFsRepository {
    kv: Arc<dyn KvStore>,
    config: ProjectFsConfig,
    // Healthy reads/writes share admission; recovery alone requires exclusion.
    // 健康读写共享准入；仅恢复需要排他屏障。
    publication: Arc<barrier::PublicationBarrier>,
}

impl ProjectFsRepository {
    pub(crate) fn new(kv: Arc<dyn KvStore>, config: ProjectFsConfig) -> Self {
        Self {
            kv,
            config,
            publication: Arc::new(barrier::PublicationBarrier::default()),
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
