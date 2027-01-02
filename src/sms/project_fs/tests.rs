//! Filesystem foundation contracts using real KV and isolated disk / 真实 KV 与隔离磁盘验证文件系统基础契约。
use super::{
    config::{ContentStorage, ProjectFsConfig},
    content::ContentStore,
    model::*,
    repository::*,
};
use crate::storage::kv::{KvStore, MemoryKvStore};
use bytes::Bytes;
use std::sync::Arc;
use tonic::Code;

fn directory(parent: &str, name: &str) -> Node {
    Node::new(parent.into(), name.into(), Entry::Directory)
}

fn file(parent: &str, name: &str) -> Node {
    Node::new(
        parent.into(),
        name.into(),
        Entry::File {
            content_key: uuid::Uuid::new_v4().to_string(),
            size: 6,
            content_type: "application/octet-stream".into(),
            content_revision: 1,
        },
    )
}

/// Inject persisted rows independently, then validate through the real repository.
/// 独立注入持久化记录，再通过真实仓储校验。
async fn tree(nodes: Vec<Node>, depth: usize) -> Result<ProjectFsRepository, tonic::Status> {
    let kv = Arc::new(MemoryKvStore::new());
    kv.put(
        &"project:fs:layout".into(),
        &b"distributed-write-v1".to_vec(),
    )
    .await
    .unwrap();
    kv.put(
        &"project:fs:stats:p1".into(),
        &nodes.len().to_string().into_bytes(),
    )
    .await
    .unwrap();
    for node in nodes {
        kv.put(
            &format!("project:fs:node:p1:{}", node.id),
            &serde_json::to_vec(&node).unwrap(),
        )
        .await
        .unwrap();
        kv.put(
            &format!("project:fs:child:p1:{}:{}", node.parent_id, node.name),
            &node.id.as_bytes().to_vec(),
        )
        .await
        .unwrap();
        if let Entry::File { content_key, .. } = &node.entry {
            kv.put(
                &format!("project:fs:content_ref:p1:{content_key}"),
                &node.id.as_bytes().to_vec(),
            )
            .await
            .unwrap();
        }
    }
    let repo = ProjectFsRepository::new(
        kv,
        ProjectFsConfig {
            max_depth: depth,
            ..Default::default()
        },
    );
    repo.initialize().await?;
    Ok(repo)
}

async fn guards() -> PublicationGuards {
    PublicationGuards {
        _membership: Arc::new(tokio::sync::RwLock::new(())).read_owned().await,
        _domains: super::domain_locks::DomainLocks::default()
            .acquire("p1", &Default::default())
            .await,
        _task_access: None,
    }
}

#[test]
fn project_fs_config_rejects_invalid_limits_and_storage() {
    let defaults = ProjectFsConfig::default();
    defaults.validate().unwrap();
    assert_eq!(defaults.max_write_buffer_bytes, 16 * 1024 * 1024);
    let mut invalid = defaults.clone();
    // Limits must be nonzero and representable by byte collections.
    // 限额必须非零，且可由字节集合表示。
    for limit in [0, isize::MAX as usize + 1] {
        invalid.max_write_buffer_bytes = limit;
        assert_eq!(
            invalid.validate().unwrap_err().code(),
            Code::InvalidArgument
        );
    }
    invalid.max_write_buffer_bytes = isize::MAX as usize;
    invalid.validate().unwrap();
    assert!(
        serde_json::from_value::<ProjectFsConfig>(serde_json::json!({
            "max_total_buffer_bytes": 128
        }))
        .is_err()
    );
    for depth in [0, 33] {
        invalid = defaults.clone();
        invalid.max_depth = depth;
        assert_eq!(
            invalid.validate().unwrap_err().code(),
            Code::InvalidArgument
        );
    }
    invalid = defaults;
    invalid.storage = ContentStorage::S3 {
        bucket: "files".into(),
        prefix: "../objects".into(),
        region: "us-east-1".into(),
        endpoint: None,
        allow_http: false,
    };
    assert_eq!(
        invalid.validate().unwrap_err().code(),
        Code::InvalidArgument
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-34", "status":"not_applicable",
            "source":"src/sms/project_fs/config.rs:ProjectFsConfig",
            "reason":"Only scalar size/count/deadline declarations change; the removed total-buffer setting performs no allocation. Runtime buffers are separately measured against actual payload bytes."
        })
    );
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-35", "status":"not_applicable",
            "source":"src/sms/project_fs/config.rs:ProjectFsConfig::default/validate",
            "reason":"Default limits and validation compare scalar integers; they never allocate or reserve buffers from those values. The unchanged default storage root is a fixed string. Byte collection capacity is measured in the Spearlet buffer tests."
        })
    );
    // Cargo declarations do not size runtime collections / Cargo 声明不是运行时集合容量计算。
    for (id, source) in [
        ("cargo-declarations-32", "Cargo.toml:16"),
        ("cargo-declarations-33", "Cargo.toml:100"),
        ("cargo-declarations-34", "Cargo.toml:143"),
    ] {
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id": id, "status": "not_applicable", "source": source,
                "reason": "Dependency and feature declarations only; no executable allocation or capacity expression. Actual filesystem allocations are tested separately."
            })
        );
    }
}

#[test]
fn project_fs_paths_reject_traversal_and_preserve_exact_names() {
    assert_eq!(components("/").unwrap(), Vec::<&str>::new());
    assert_eq!(
        components("/docs/intro.md").unwrap(),
        vec!["docs", "intro.md"]
    );
    assert_eq!(components("/docs/").unwrap(), vec!["docs"]);
    for path in [
        "",
        "docs",
        "//",
        "/a//b",
        "/a/..",
        "/./a",
        "/a/%2e%2e",
        "/a\0b",
        "/a\\b",
    ] {
        assert_eq!(
            components(path).unwrap_err().code(),
            Code::InvalidArgument,
            "{path:?}"
        );
    }
    validate_name(&"a".repeat(128)).unwrap();
    assert_eq!(
        validate_name(&"a".repeat(129)).unwrap_err().code(),
        Code::InvalidArgument
    );
}

#[tokio::test]
async fn project_fs_tree_resolves_root_and_directory_types() {
    let dir = directory("", "docs");
    let leaf = file(&dir.id, "intro.md");
    let tree = tree(vec![dir.clone(), leaf.clone()], 2).await.unwrap();
    assert!(tree.resolve("p1", "/").await.unwrap().is_none());
    assert_eq!(
        tree.resolve("p1", "/docs/").await.unwrap(),
        Some(dir.clone())
    );
    assert_eq!(
        tree.resolve("p1", "/docs/intro.md").await.unwrap(),
        Some(leaf.clone())
    );
    assert_eq!(
        tree.resolve("p1", "/docs/intro.md/")
            .await
            .unwrap_err()
            .message(),
        "ENOTDIR"
    );
    assert_eq!(
        tree.resolve("p1", "/docs/intro.md/child")
            .await
            .unwrap_err()
            .message(),
        "ENOTDIR"
    );
    assert_eq!(
        tree.resolve("p1", "/unknown").await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        tree.destination("p1", "/docs/new").await.unwrap(),
        (dir.id.clone(), "new".into())
    );
    assert!(tree
        .child("p1", &dir.id, "intro.md")
        .await
        .unwrap()
        .is_some());
    assert_eq!(tree.path("p1", &leaf).await.unwrap(), "/docs/intro.md");
}

#[tokio::test]
async fn project_fs_tree_rejects_duplicate_orphan_cycle_and_excess_depth() {
    let dir = directory("", "docs");
    let leaf = file(&dir.id, "intro.md");
    assert!(
        matches!(tree(vec![dir.clone(), directory("", "docs")], 2).await, Err(e) if e.code() == Code::DataLoss)
    );
    assert!(matches!(tree(vec![leaf.clone()], 2).await, Err(e) if e.code() == Code::DataLoss));
    assert!(matches!(tree(vec![dir.clone(), leaf], 1).await, Err(e) if e.code() == Code::DataLoss));
    let mut cycle = dir;
    cycle.parent_id = cycle.id.clone();
    assert!(matches!(tree(vec![cycle], 16).await, Err(e) if e.code() == Code::DataLoss));
}

#[test]
fn project_fs_node_revision_overflow_is_an_error() {
    let mut node = directory("", "docs");
    node.bump().unwrap();
    assert_eq!(node.revision, 2);
    node.revision = u64::MAX;
    assert_eq!(node.bump().unwrap_err().code(), Code::OutOfRange);
    assert_eq!(node.revision, u64::MAX);
}

#[tokio::test]
async fn project_fs_repository_reopens_and_renames_without_rewriting_children() {
    let kv: Arc<dyn KvStore> = Arc::new(MemoryKvStore::new());
    let repo = ProjectFsRepository::new(kv.clone(), ProjectFsConfig::default());
    repo.initialize().await.unwrap();
    let mut parent = directory("", "docs");
    let child = file(&parent.id, "intro.md");
    repo.create_node("p1", &parent, guards().await)
        .await
        .unwrap();
    repo.create_node("p1", &child, guards().await)
        .await
        .unwrap();
    let key = format!("project:fs:node:p1:{}", child.id);
    let child_before = kv.get(&key).await.unwrap();
    parent.name = "manuals".into();
    parent.bump().unwrap();
    repo.move_node("p1", &parent, guards().await).await.unwrap();
    assert_eq!(kv.get(&key).await.unwrap(), child_before);
    let reopened = ProjectFsRepository::new(kv, ProjectFsConfig::default());
    reopened.initialize().await.unwrap();
    assert_eq!(
        reopened.resolve("p1", "/manuals/intro.md").await.unwrap(),
        Some(child.clone())
    );
    assert_eq!(reopened.count("p2").await.unwrap(), 0);
    assert!(!reopened.writable("p1").await.unwrap());
    reopened
        .set_writable("p1", true, guards().await)
        .await
        .unwrap();
    assert!(reopened.writable("p1").await.unwrap());
    reopened.remove("p1", &child, guards().await).await.unwrap();
    assert_eq!(reopened.count("p1").await.unwrap(), 1);
}

#[tokio::test]
async fn project_fs_repository_fails_closed_on_corruption_and_node_limit() {
    let kv: Arc<dyn KvStore> = Arc::new(MemoryKvStore::new());
    let config = ProjectFsConfig {
        max_nodes: 1,
        ..Default::default()
    };
    let repo = ProjectFsRepository::new(kv.clone(), config);
    repo.initialize().await.unwrap();
    repo.create_node("p1", &directory("", "a"), guards().await)
        .await
        .unwrap();
    // Enforce quota before publication, then separately reject corrupt persisted counts.
    // 发布前执行配额限制，再独立验证损坏的持久化计数会被拒绝。
    assert_eq!(
        repo.create_node("p1", &directory("", "b"), guards().await)
            .await
            .unwrap_err()
            .code(),
        Code::ResourceExhausted
    );
    kv.put(&"project:fs:stats:p1".into(), &b"2".to_vec())
        .await
        .unwrap();
    assert_eq!(
        repo.initialize().await.unwrap_err().code(),
        Code::ResourceExhausted
    );
    kv.put(&"project:fs:stats:p1".into(), &b"1".to_vec())
        .await
        .unwrap();
    kv.put(&"project:fs:node:p2:bad".into(), &b"invalid".to_vec())
        .await
        .unwrap();
    assert_eq!(repo.initialize().await.unwrap_err().code(), Code::DataLoss);
    kv.put(&"project:fs:write:p2".into(), &b"invalid".to_vec())
        .await
        .unwrap();
    assert_eq!(
        repo.writable("p2").await.unwrap_err().code(),
        Code::DataLoss
    );
}

#[tokio::test]
async fn project_fs_content_round_trips_binary_ranges_in_independent_namespace() {
    let temp = tempfile::tempdir().unwrap();
    let config = ContentStorage::Local {
        root: temp.path().display().to_string(),
    };
    let store = ContentStore::new(&config).await.unwrap();
    let content = uuid::Uuid::new_v4().to_string();
    store
        .put("p1", &content, Bytes::from_static(b"a\0b\n\xffz"))
        .await
        .unwrap();
    assert_eq!(
        store.read("p1", &content, 0, 6).await.unwrap().as_ref(),
        b"a\0b\n\xffz"
    );
    assert_eq!(
        store.read("p1", &content, 3, 2).await.unwrap().as_ref(),
        b"\n\xff"
    );
    assert_eq!(
        store
            .read("p1", &content, u64::MAX, 2)
            .await
            .unwrap_err()
            .code(),
        Code::OutOfRange
    );
    assert_eq!(
        store.read("p2", &content, 0, 1).await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(store.keys("p1").await.unwrap(), vec![content.clone()]);
    store.delete("p1", &content).await.unwrap();
    store.delete("p1", &content).await.unwrap();
    assert_eq!(store.keys("p1").await.unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn project_fs_tree_rejects_invalid_persisted_content_key() {
    let mut node = file("", "notes.txt");
    if let Entry::File { content_key, .. } = &mut node.entry {
        *content_key = "../objects".into();
    }
    assert!(matches!(tree(vec![node], 16).await, Err(e) if e.code() == Code::DataLoss));
}
