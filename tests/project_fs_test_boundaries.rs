//! Check test-only registrations, not names or comments alone.
//! 检查测试专用模块的注册，不仅依赖名称或注释。
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use syn::{punctuated::Punctuated, Expr, Item, ItemMod, Lit, Meta, Token};

type ModuleSpec = (&'static str, &'static str, &'static [&'static str]);

const FIXTURES: &[ModuleSpec] = &[
    ("test_support", "test_support/mod.rs", &[]),
    ("write_fixture", "test_support/write_driver.rs", &[]),
    ("transport_test_support", "test_support/http.rs", &[]),
    (
        "process_backend",
        "test_support/process_backend.rs",
        &["rocksdb", "sms-rustfs"],
    ),
    (
        "process_support",
        "test_support/process.rs",
        &["rocksdb", "sms-rustfs"],
    ),
];

const REPOSITORY_TESTS: &[ModuleSpec] = &[
    (
        "commit_test_support",
        "repository/test_support/upload_server.rs",
        &["sms-rustfs"],
    ),
    ("test_kv", "repository/test_support/observed_kv.rs", &[]),
    (
        "coordination_tests",
        "repository/tests/coordination_tests.rs",
        &[],
    ),
    (
        "layout_tests",
        "repository/tests/layout_tests.rs",
        &["rocksdb"],
    ),
    (
        "control_tests",
        "repository/tests/control_tests.rs",
        &["sms-rustfs"],
    ),
    (
        "project_deletion_tests",
        "repository/tests/project_deletion_tests.rs",
        &[],
    ),
    (
        "publication_tests",
        "repository/tests/publication_tests.rs",
        &[],
    ),
    (
        "runtime_lifecycle_tests",
        "repository/tests/runtime_lifecycle.rs",
        &["sms-rustfs"],
    ),
    (
        "session_commit_tests",
        "repository/tests/session_commit_tests.rs",
        &["sms-rustfs"],
    ),
    ("session_tests", "repository/tests/session_tests.rs", &[]),
    (
        "session_transition_tests",
        "repository/tests/session_transitions.rs",
        &[],
    ),
    ("tests", "repository/tests/nodes.rs", &[]),
    (
        "read_lifecycle_tests",
        "repository/tests/read_lifecycle.rs",
        &[],
    ),
];

fn string_value(meta: &Meta) -> Option<String> {
    match meta {
        Meta::NameValue(value) => match &value.value {
            Expr::Lit(value) => match &value.lit {
                Lit::Str(value) => Some(value.value()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// Accept only the explicit test/all gates used by this module inventory.
/// 仅接受该模块清单使用的显式 test/all gate。
fn test_features(meta: &Meta) -> Option<BTreeSet<String>> {
    if let Meta::Path(path) = meta {
        return path.is_ident("test").then(BTreeSet::new);
    }
    let Meta::List(list) = meta else {
        return None;
    };
    if !list.path.is_ident("all") {
        return None;
    }
    let terms = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .ok()?;
    let mut test = false;
    let mut features = BTreeSet::new();
    for term in terms {
        if term.path().is_ident("test") && matches!(term, Meta::Path(_)) {
            test = true;
        } else if term.path().is_ident("feature") {
            features.insert(string_value(&term)?);
        } else {
            return None;
        }
    }
    test.then_some(features)
}

fn gate(module: &ItemMod) -> Option<BTreeSet<String>> {
    module.attrs.iter().find_map(|attr| {
        attr.path()
            .is_ident("cfg")
            .then(|| test_features(&attr.parse_args::<Meta>().ok()?))
            .flatten()
    })
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sms/project_fs")
}

fn check_modules(parent: &str, specs: &[ModuleSpec]) -> BTreeSet<PathBuf> {
    let parent = root().join(parent);
    let source = std::fs::read_to_string(&parent).unwrap();
    let syntax = syn::parse_file(&source).unwrap();
    specs
        .iter()
        .map(|(name, relative, features)| {
            let module = syntax
                .items
                .iter()
                .find_map(|item| match item {
                    Item::Mod(module) if module.ident == *name => Some(module),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing logical module {name}"));
            assert!(module.content.is_none(), "{name} must stay out-of-line");
            assert_eq!(
                gate(module),
                Some(features.iter().map(|f| (*f).to_owned()).collect()),
                "{name} must retain its test and feature gates"
            );
            let explicit = module
                .attrs
                .iter()
                .find(|attr| attr.path().is_ident("path"))
                .and_then(|attr| string_value(&attr.meta));
            let expected = parent.parent().unwrap().join(relative);
            let actual = match explicit {
                Some(path) => parent.parent().unwrap().join(path),
                None => {
                    let file = parent.parent().unwrap().join(format!("{name}.rs"));
                    if file.is_file() {
                        file
                    } else {
                        parent.parent().unwrap().join(name).join("mod.rs")
                    }
                }
            };
            assert_eq!(actual, expected, "{name} changed its physical mapping");
            assert!(actual.is_file(), "Missing {}", actual.display());
            actual
        })
        .collect()
}

fn rust_files(directory: &Path) -> BTreeSet<PathBuf> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .flat_map(|path| {
            if path.is_dir() {
                rust_files(&path)
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                BTreeSet::from([path])
            } else {
                BTreeSet::new()
            }
        })
        .collect()
}

#[test]
fn project_fs_fixtures_are_registered_only_for_tests() {
    assert_eq!(
        check_modules("mod.rs", FIXTURES),
        rust_files(&root().join("test_support")),
        "Every physical fixture must have its original test-gated module"
    );
}

#[test]
fn repository_private_suites_are_registered_only_for_tests() {
    let mut files = rust_files(&root().join("repository/test_support"));
    files.extend(rust_files(&root().join("repository/tests")));
    assert_eq!(check_modules("repository.rs", REPOSITORY_TESTS), files);
}

#[test]
fn test_gate_rejects_optional_test_or_feature_only_conditions() {
    for predicate in [
        "feature = \"sms-rustfs\"",
        "any(test, feature = \"sms-rustfs\")",
        "not(test)",
        "all(feature = \"rocksdb\", feature = \"sms-rustfs\")",
    ] {
        let meta = syn::parse_str(predicate).unwrap();
        assert_eq!(test_features(&meta), None, "{predicate}");
    }
    let meta = syn::parse_str("all(test, feature = \"sms-rustfs\")").unwrap();
    assert_eq!(
        test_features(&meta),
        Some(BTreeSet::from(["sms-rustfs".to_owned()]))
    );
}

#[test]
fn subprocess_restart_selector_matches_the_original_test_module() {
    check_modules(
        "mod.rs",
        &[(
            "process_tests",
            "process_tests.rs",
            &["rocksdb", "sms-rustfs"],
        )],
    );
    let source = std::fs::read_to_string(root().join("process_tests.rs")).unwrap();
    let syntax = syn::parse_file(&source).unwrap();
    let selector = syntax
        .items
        .iter()
        .find_map(|item| match item {
            Item::Const(item) if item.ident == "TEST" => match item.expr.as_ref() {
                Expr::Lit(value) => match &value.lit {
                    Lit::Str(value) => Some(value.value()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    assert_eq!(
        selector,
        "sms::project_fs::process_tests::distributed_writes_across_processes"
    );
    assert!(syntax.items.iter().any(|item| matches!(
        item,
        Item::Fn(function)
            if function.sig.ident == "distributed_writes_across_processes"
    )));
}
