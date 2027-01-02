//! Validate compiled sample artifacts against the current backend contract.
//! 校验编译后的 sample 产物是否满足当前 backend 契约。

use super::super::WasmRuntime;
use crate::spearlet::execution::runtime::{RuntimeConfig, RuntimeType};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use wasmparser::{ExternalKind, Parser, Payload};

/// Runtime config used by sample artifact validation tests.
/// sample 产物校验测试使用的运行时配置。
fn rt_cfg() -> RuntimeConfig {
    RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: super::super::super::ResourcePoolConfig::default(),
    }
}

/// Minimal import/export metadata extracted from one compiled wasm artifact.
/// 从单个已编译 wasm 制品中提取的最小 import/export 元数据。
#[derive(Debug, Default)]
struct SampleArtifactSymbols {
    spear_imports: Vec<String>,
    exports: Vec<(String, ExternalKind)>,
}

// Validate the shipped examples, independently of local builds.
// 校验随仓发布的示例，不依赖本地构建输出。
fn prebuilt_guest_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/guests/prebuilt")
}

fn collect_sample_artifacts(root: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(root).unwrap_or_else(|error| {
        panic!(
            "failed to read prebuilt guest directory {}: {}",
            root.display(),
            error
        )
    });
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| {
            panic!(
                "failed to read directory entry under {}: {}",
                root.display(),
                error
            )
        });
        let path = entry.path();
        if path.is_dir() {
            collect_sample_artifacts(&path, out);
            continue;
        }
        if path.extension().and_then(|item| item.to_str()) == Some("wasm") {
            out.push(path);
        }
    }
}

fn sample_artifact_paths() -> Vec<PathBuf> {
    let root = prebuilt_guest_root();
    assert!(
        root.is_dir(),
        "prebuilt guest directory is missing: {}",
        root.display()
    );

    let mut paths = Vec::new();
    collect_sample_artifacts(&root, &mut paths);
    paths.sort();
    assert!(
        !paths.is_empty(),
        "no compiled sample wasm artifacts found under {}",
        root.display()
    );
    paths
}

fn inspect_sample_symbols(module_bytes: &[u8]) -> SampleArtifactSymbols {
    let mut symbols = SampleArtifactSymbols::default();

    for payload in Parser::new(0).parse_all(module_bytes) {
        match payload.expect("valid sample wasm payload") {
            Payload::ImportSection(section) => {
                for import in section {
                    let import = import.expect("valid sample import");
                    if import.module == "spear" {
                        symbols.spear_imports.push(import.name.to_string());
                    }
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export.expect("valid sample export");
                    symbols.exports.push((export.name.to_string(), export.kind));
                }
            }
            _ => {}
        }
    }

    symbols
}

fn exports_runtime_entry(symbols: &SampleArtifactSymbols) -> bool {
    symbols.exports.iter().any(|(name, kind)| {
        *kind == ExternalKind::Func && matches!(name.as_str(), "main" | "_start")
    })
}

fn exports_tool_callback_table(symbols: &SampleArtifactSymbols) -> bool {
    symbols.exports.iter().any(|(name, kind)| {
        *kind == ExternalKind::Table
            && matches!(name.as_str(), "__indirect_function_table" | "table")
    })
}

fn sample_requires_tool_callback_table(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .and_then(|item| item.to_str())
        .unwrap_or("");
    file_name.contains("tool_sum") || file_name == "mcp_fs.wasm"
}

#[test]
fn test_sample_artifacts_pass_selected_backend_precheck() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");

    for artifact in sample_artifact_paths() {
        let module_bytes = fs::read(&artifact).unwrap_or_else(|error| {
            panic!(
                "failed to read sample artifact {}: {}",
                artifact.display(),
                error
            )
        });
        runtime
            .precheck_selected_backend_host_abi(&module_bytes)
            .unwrap_or_else(|error| {
                panic!(
                    "sample artifact {} failed backend precheck: {}",
                    artifact.display(),
                    error
                )
            });
    }
}

#[test]
fn test_sample_artifacts_export_runtime_entry_symbol() {
    for artifact in sample_artifact_paths() {
        let module_bytes = fs::read(&artifact).unwrap_or_else(|error| {
            panic!(
                "failed to read sample artifact {}: {}",
                artifact.display(),
                error
            )
        });
        let symbols = inspect_sample_symbols(&module_bytes);
        assert!(
            exports_runtime_entry(&symbols),
            "sample artifact {} must export `main` or `_start` for the wasm runtime",
            artifact.display()
        );
    }
}

#[test]
fn test_sample_artifacts_requiring_tool_callbacks_export_callback_table() {
    for artifact in sample_artifact_paths() {
        if !sample_requires_tool_callback_table(&artifact) {
            continue;
        }

        let module_bytes = fs::read(&artifact).unwrap_or_else(|error| {
            panic!(
                "failed to read sample artifact {}: {}",
                artifact.display(),
                error
            )
        });
        let symbols = inspect_sample_symbols(&module_bytes);
        assert!(
            exports_tool_callback_table(&symbols),
            "sample artifact {} requires tool callbacks but does not export `table` or `__indirect_function_table`",
            artifact.display()
        );
    }
}
