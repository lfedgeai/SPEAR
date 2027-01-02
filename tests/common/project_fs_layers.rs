//! Verify responsibility ownership and the single native-KV access boundary.
//! 验证职责归属及唯一原生 KV 访问边界。
use std::{collections::BTreeSet, path::Path};
use syn::{
    visit::{self, Visit},
    Expr, ImplItem, Item, Member, Type,
};

fn methods(source: &str) -> BTreeSet<String> {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .flat_map(|item| {
            let Item::Impl(block) = item else {
                return vec![];
            };
            let Type::Path(ty) = block.self_ty.as_ref() else {
                return vec![];
            };
            if !ty.path.segments.last().is_some_and(|segment| {
                segment.ident == "ProjectFileSystem" || segment.ident == "ProjectFsRepository"
            }) {
                return vec![];
            }
            block
                .items
                .into_iter()
                .filter_map(|item| match item {
                    ImplItem::Fn(function) => Some(function.sig.ident.to_string()),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

#[test]
fn filesystem_use_cases_and_repository_methods_have_single_owners() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sms/project_fs");
    for (file, expected) in [
        (
            "service.rs",
            &[
                "new",
                "resolve_access_context",
                "authorize",
                "task_access",
                "settings",
                "ensure_empty",
            ][..],
        ),
        (
            "reads.rs",
            &[
                "open",
                "read",
                "touch",
                "abort",
                "close_read",
                "expire_handles",
            ],
        ),
        (
            "directories.rs",
            &["stat", "list", "mkdir", "move_entry", "remove_entry"],
        ),
        (
            "writes/mod.rs",
            &[
                "begin_write",
                "write_target",
                "change_write",
                "write_status",
                "read_write_base",
            ],
        ),
        ("writes/commit.rs", &["commit_write", "publication_target"]),
        (
            "writes/maintenance.rs",
            &["expire_writes", "abort_write_owner"],
        ),
        (
            "writes/uploads.rs",
            &["require_direct_uploads", "prepare_upload", "verify_upload"],
        ),
        ("upload_backend.rs", &[]),
        (
            "maintenance.rs",
            &["maintenance_interval", "collect_garbage"],
        ),
        (
            "repository/queries.rs",
            &["node", "count", "has_content", "writable", "write_epoch"],
        ),
        (
            "repository/mutations.rs",
            &[
                "create_node",
                "create_mutations",
                "replace_mutations",
                "move_node",
                "encode_node",
                "add_content",
                "remove",
                "set_writable",
            ],
        ),
        (
            "repository/publication.rs",
            &["sync", "value", "page", "publish", "apply"],
        ),
    ] {
        assert_eq!(
            methods(&std::fs::read_to_string(root.join(file)).unwrap()),
            expected.iter().map(|name| (*name).to_owned()).collect(),
            "{file} owns only its declared responsibility"
        );
    }
    assert_eq!(
        methods("impl ProjectFileSystem { fn retained(&self) {} } impl Other { fn ignored() {} }"),
        BTreeSet::from(["retained".to_owned()])
    );
}

#[derive(Default)]
struct NativeKvAccess(usize);

impl<'ast> Visit<'ast> for NativeKvAccess {
    fn visit_expr_field(&mut self, field: &'ast syn::ExprField) {
        if matches!(&field.member, Member::Named(name) if name == "kv")
            && matches!(field.base.as_ref(), Expr::Path(base) if base.path.is_ident("self"))
        {
            self.0 += 1;
        }
        visit::visit_expr_field(self, field);
    }
}

#[test]
fn repository_native_kv_access_stays_in_shared_publication() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sms/project_fs");
    let paths = std::iter::once(root.join("repository.rs")).chain(
        std::fs::read_dir(root.join("repository"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "rs")),
    );
    for path in paths {
        let syntax = syn::parse_file(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut access = NativeKvAccess::default();
        access.visit_file(&syntax);
        if path.ends_with("repository/publication.rs") {
            assert!(access.0 > 0);
        } else {
            assert_eq!(
                access.0,
                0,
                "{} bypasses publication admission",
                path.display()
            );
        }
    }
    let mut access = NativeKvAccess::default();
    access.visit_file(
        &syn::parse_file(
            "impl Repository { fn invalid(&self) { self.kv.get(); self.other.get(); } }",
        )
        .unwrap(),
    );
    assert_eq!(access.0, 1);
}
