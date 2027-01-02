//! Guard direct dependencies, not comments or historical size. / 检查直接依赖，不检查注释或历史文件大小。
use std::path::Path;
use syn::visit::{self, Visit};
use syn::{ItemUse, UseTree};

#[path = "common/project_fs_layers.rs"]
mod project_fs_layers;

struct Boundary<'a> {
    module: &'a str,
    violations: Vec<String>,
}

impl Boundary<'_> {
    fn pure_domain(&self) -> bool {
        matches!(
            self.module,
            "crate::sms::project_fs::write_session" | "crate::sms::project_fs::types"
        )
    }

    fn check(&mut self, path: &[String]) {
        let mut parts = path.iter().map(String::as_str).peekable();
        let mut resolved = match parts.peek() {
            Some(&"self" | &"super") => self.module.split("::").collect::<Vec<_>>(),
            _ => vec![],
        };
        while let Some(&part) = parts.peek() {
            match part {
                "self" => {}
                "super" => {
                    resolved.pop();
                }
                _ => break,
            }
            parts.next();
        }
        resolved.extend(parts);
        let forbidden = match resolved.as_slice() {
            // Planning retains existing status errors, but cannot use the facade.
            // 规划暂保留原有状态错误，但不能依赖门面。
            ["tonic", "Status" | "Code"]
                if self.module == "crate::sms::project_fs::lock_plan"
                    || self.module == "crate::sms::project_fs::write_session" =>
            {
                false
            }
            // State rules receive time and metadata; no clock or IO dependency.
            // 状态规则显式接收时间与元数据，不依赖时钟或 IO。
            ["chrono" | "tokio", ..]
            | ["std", "fs" | "net" | "time", ..]
            | ["crate", "storage", ..]
                if self.pure_domain() =>
            {
                true
            }
            ["crate", "sms", "project_fs", "model" | "types" | "write_session", ..]
                if self.pure_domain() =>
            {
                false
            }
            ["crate", "sms", ..] if self.pure_domain() => true,
            ["crate", "sms", "project_fs", "service" | "coordination" | "upload_backend" | "writes" | "reads" | "directories"
            | "maintenance" | "rpc", ..]
                if self.module == "crate::sms::project_fs::lock_plan" =>
            {
                true
            }
            ["crate", "sms", "project_fs", "domain_locks", ..]
                if self.module == "crate::sms::project_fs::domain_locks" =>
            {
                false
            }
            ["crate", "sms", "project_fs", ..]
                if self.module == "crate::sms::project_fs::domain_locks" =>
            {
                true
            }
            ["tonic" | "axum", ..] | ["crate", "network", ..] => true,
            ["crate", "proto", rest @ ..] => rest
                .iter()
                .any(|part| part.ends_with("_service_client") || part.ends_with("_service_server")),
            ["crate", "sms" | "spearlet", ..] if self.module.starts_with("crate::storage") => true,
            ["crate", "sms", "tasks", "transport", ..]
            | ["crate", "sms", "grpc_server" | "http_gateway" | "web_admin", ..] => true,
            _ => false,
        };
        if forbidden {
            self.violations.push(resolved.join("::"));
        }
    }

    fn import(&mut self, prefix: &mut Vec<String>, tree: &UseTree) {
        match tree {
            UseTree::Path(p) => {
                prefix.push(p.ident.to_string());
                self.import(prefix, &p.tree);
                prefix.pop();
            }
            UseTree::Group(g) => g.items.iter().for_each(|t| self.import(prefix, t)),
            leaf => {
                let mut path = prefix.clone();
                match leaf {
                    UseTree::Name(n) => path.push(n.ident.to_string()),
                    UseTree::Rename(n) => path.push(n.ident.to_string()),
                    _ => {}
                }
                self.check(&path);
            }
        }
    }
}

impl<'ast> Visit<'ast> for Boundary<'_> {
    // Visibility scopes name access boundaries, not code dependencies.
    // 可见性范围表达访问边界，不构成代码依赖。
    fn visit_visibility(&mut self, _: &'ast syn::Visibility) {}

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        // Out-of-line modules are scanned by file; inline modules shift `super`.
        // 独立文件由目录扫描覆盖；内联模块会改变 `super` 的起点。
        if let Some((_, items)) = &item.content {
            let module = format!("{}::{}", self.module, item.ident);
            let mut nested = Boundary {
                module: &module,
                violations: vec![],
            };
            for item in items {
                nested.visit_item(item);
            }
            self.violations.extend(nested.violations);
        }
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        self.import(&mut vec![], &item.tree);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.check(
            &path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>(),
        );
        visit::visit_path(self, path);
    }
}

fn scan(path: &Path) {
    if path.is_dir() {
        for entry in path.read_dir().unwrap() {
            scan(&entry.unwrap().path());
        }
        return;
    }
    if path.extension().is_none_or(|ext| ext != "rs") {
        return;
    }
    let path = path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap();
    // RPC fixtures and the actual SMS transport adapters are not domain rules.
    // RPC 测试夹具和 SMS 传输适配器本身不是领域规则。
    if path.starts_with("src/sms/tasks")
        && (path.components().any(|c| c.as_os_str() == "tests")
            || [
                "src/sms/tasks/transport.rs",
                "src/sms/tasks/placement.rs",
                "src/sms/tasks/test_support.rs",
            ]
            .iter()
            .any(|p| path == Path::new(p)))
    {
        return;
    }
    let module = format!(
        "crate::{}",
        path.strip_prefix("src")
            .unwrap()
            .with_extension("")
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "::")
    );
    let module = module.trim_end_matches("::mod");
    let mut guard = Boundary {
        module,
        violations: vec![],
    };
    let source = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
    guard.visit_file(&syn::parse_file(&source).unwrap());
    assert!(
        guard.violations.is_empty(),
        "{}: {:?}",
        path.display(),
        guard.violations
    );
}

#[test]
fn migrated_modules_keep_direct_dependencies_inward() {
    for path in [
        "src/storage",
        "src/sms/tasks",
        "src/spearlet/execution/manager/state.rs",
        "src/spearlet/execution/manager/completion.rs",
        "src/spearlet/execution/manager/outcome.rs",
    ] {
        scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join(path));
    }
}

#[test]
fn lock_layers_do_not_depend_on_the_filesystem_facade() {
    for path in [
        "src/sms/project_fs/lock_plan.rs",
        "src/sms/project_fs/domain_locks.rs",
    ] {
        scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join(path));
    }
    let mut planner = Boundary {
        module: "crate::sms::project_fs::lock_plan",
        violations: vec![],
    };
    planner.visit_file(
        &syn::parse_file(
            "use super::{service::ProjectFileSystem as Fs, repository::ProjectFsRepository};
             fn result() -> Option<tonic::Status> { None }",
        )
        .unwrap(),
    );
    assert_eq!(
        planner.violations,
        ["crate::sms::project_fs::service::ProjectFileSystem"]
    );
    let mut locks = Boundary {
        module: "crate::sms::project_fs::domain_locks",
        violations: vec![],
    };
    locks.visit_file(
        &syn::parse_file(
            "pub(super) struct Locks;
             impl Locks { pub(super) fn local(&self) { let _ = self; } }
             use super::{repository::ProjectFsRepository, service::ProjectFileSystem};
             use self::Locks as LocalLocks;",
        )
        .unwrap(),
    );
    assert_eq!(
        locks.violations,
        [
            "crate::sms::project_fs::repository::ProjectFsRepository",
            "crate::sms::project_fs::service::ProjectFileSystem",
        ]
    );
}

#[test]
fn write_session_rules_and_shared_types_have_no_io_dependencies() {
    for name in ["write_session", "types"] {
        scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("src/sms/project_fs/{name}.rs")));
        let module = format!("crate::sms::project_fs::{name}");
        let mut guard = Boundary {
            module: &module,
            violations: vec![],
        };
        guard.visit_file(
            &syn::parse_file(
                "use super::{model::Node, types::FsAccessContext, service::ProjectFileSystem,
                    repository::ProjectFsRepository};
                 use chrono::Utc;
                 use std::{fs, time::SystemTime};
                 use crate::storage::kv::KvStore;",
            )
            .unwrap(),
        );
        assert_eq!(
            guard.violations,
            [
                "crate::sms::project_fs::service::ProjectFileSystem",
                "crate::sms::project_fs::repository::ProjectFsRepository",
                "chrono::Utc",
                "std::fs",
                "std::time::SystemTime",
                "crate::storage::kv::KvStore",
            ]
        );
    }
}

#[test]
fn catches_grouped_renamed_and_relative_paths_but_not_strings() {
    let mut guard = Boundary {
        module: "crate::sms::tasks::registration",
        violations: vec![],
    };
    guard.visit_file(
        &syn::parse_file(
            r#"
        use super::{transport as wire, TaskRegistry};
        mod nested {
            use super::super::transport;
            use crate::proto::sms::{Task, task_service_client as rpc};
        }
        fn run() -> Option<tonic::Status> { let _ = "axum::body"; None }
    "#,
        )
        .unwrap(),
    );
    assert_eq!(
        guard.violations,
        [
            "crate::sms::tasks::transport",
            "crate::sms::tasks::transport",
            "crate::proto::sms::task_service_client",
            "tonic::Status"
        ]
    );
    let mut storage = Boundary {
        module: "crate::storage::kv",
        violations: vec![],
    };
    storage.visit_file(&syn::parse_file("use crate::{sms as app, storage::kv};").unwrap());
    assert_eq!(storage.violations, ["crate::sms"]);
}
