//! Persistent node identity is independent of user paths / 持久化节点身份与用户路径独立。
use serde::{Deserialize, Serialize};
use tonic::Status;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Entry {
    Directory,
    File {
        content_key: String,
        size: u64,
        content_type: String,
        content_revision: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Node {
    pub schema_version: u32,
    pub id: String,
    pub parent_id: String,
    pub name: String,
    pub revision: u64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub entry: Entry,
    pub last_commit_id: String,
}

impl Node {
    pub(crate) fn new(parent_id: String, name: String, entry: Entry) -> Self {
        let now = chrono::Utc::now().timestamp_millis();
        Self {
            schema_version: 1,
            id: uuid::Uuid::new_v4().to_string(),
            parent_id,
            name,
            revision: 1,
            created_at_ms: now,
            updated_at_ms: now,
            entry,
            last_commit_id: String::new(),
        }
    }

    pub(crate) fn is_directory(&self) -> bool {
        matches!(self.entry, Entry::Directory)
    }

    pub(crate) fn bump(&mut self) -> Result<(), Status> {
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| Status::out_of_range("File version exhausted"))?;
        self.updated_at_ms = chrono::Utc::now()
            .timestamp_millis()
            .max(self.updated_at_ms);
        Ok(())
    }
}

/// Names are validated before indexing, never treated as host paths / 索引前校验名称，绝不当作宿主路径。
pub(crate) fn validate_name(name: &str) -> Result<(), Status> {
    if name.is_empty()
        || name.len() > 128
        || name == "."
        || name == ".."
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(Status::invalid_argument("Invalid filesystem name"));
    }
    Ok(())
}

pub(crate) fn components(path: &str) -> Result<Vec<&str>, Status> {
    if !path.starts_with('/') || path.len() > 4096 || path.contains("//") {
        return Err(Status::invalid_argument(
            "Expected a canonical absolute filesystem path",
        ));
    }
    if path == "/" {
        return Ok(Vec::new());
    }
    let parts: Vec<_> = path[1..]
        .strip_suffix('/')
        .unwrap_or(&path[1..])
        .split('/')
        .collect();
    for part in &parts {
        validate_name(part)?;
    }
    Ok(parts)
}

/// Stable machine-readable filesystem errors cross both transports / 两种传输共用稳定可识别的文件系统错误。
pub(crate) fn fs_error(errno: &str) -> Status {
    Status::failed_precondition(errno.to_string())
}
