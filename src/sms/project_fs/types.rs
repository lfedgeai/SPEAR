//! Shared identities and results without filesystem orchestration dependencies.
//! 不依赖文件系统编排的共享身份与返回类型。
use super::model::{Entry, Node};
use serde::{Deserialize, Serialize};

/// Resolved caller identity for ownership matching, not a lasting grant.
/// 用于归属匹配的已解析调用方身份，不是长期授权。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FsAccessContext {
    pub project: String,
    pub owner: String,
    pub task: Option<String>,
}

/// File metadata shared by read, namespace and write results.
/// 读取、命名空间与写入结果共用的文件元数据。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct FileInfo {
    pub id: String,
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub revision: u64,
    pub content_revision: u64,
    pub content_type: String,
}

/// A bounded directory result and its exclusive continuation name.
/// 有界目录结果及用于继续查询的排他起始名称。
#[derive(Serialize)]
pub(crate) struct DirectoryPage {
    pub entries: Vec<FileInfo>,
    pub next_name: String,
}

/// Opening captures metadata once; later close returns this exact snapshot.
/// 打开时捕获一次元数据，后续关闭返回同一快照。
#[derive(Debug, Serialize)]
pub(crate) struct OpenFile {
    pub handle_id: String,
    pub offset: u64,
    pub entry: FileInfo,
}

/// Map a node or the implicit root to the shared transport-neutral result.
/// 将节点或隐式根目录映射为传输无关的共享结果。
pub(super) fn info(path: &str, node: Option<&Node>) -> FileInfo {
    match node {
        None => FileInfo {
            id: String::new(),
            path: "/".into(),
            kind: "directory",
            size: 0,
            revision: 0,
            content_revision: 0,
            content_type: String::new(),
        },
        Some(node) => {
            let (kind, size, content_type, content_revision) = match &node.entry {
                Entry::Directory => ("directory", 0, String::new(), 0),
                Entry::File {
                    size,
                    content_type,
                    content_revision,
                    ..
                } => ("file", *size, content_type.clone(), *content_revision),
            };
            FileInfo {
                id: node.id.clone(),
                path: path.into(),
                kind,
                size,
                revision: node.revision,
                content_revision,
                content_type,
            }
        }
    }
}
