//! Exercise native WASI bindings, not just module creation.
//! 验证原生 WASI 绑定，而不仅是模块创建。

use super::{build_wasi_module, precheck_host_abi};
use crate::spearlet::execution::ExecutionError;
use std::collections::HashMap;
use std::path::Path;
use wasmedge_sdk::{
    params, vm::SyncInst, wasi::WasiModule, wat2wasm, AsInstance, Module, Store, Vm,
};

// Preview1 ABI: preopen fd 3; fd_read uses an iovec and returns the byte count.
// Preview1 ABI：预打开描述符为 3；fd_read 使用 iovec 并返回字节数。
const READ_PROBE: &str = r#"(module
  (import "wasi_snapshot_preview1" "fd_prestat_get" (func $stat (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_prestat_dir_name" (func $name (param i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "path_open" (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_read" (func $read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_close" (func $close (param i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 32) "probe.txt")
  (func $check (param $errno i32)
    (if (local.get $errno) (then unreachable)))
  (func (export "probe") (result i32)
    (call $check (call $stat (i32.const 3) (i32.const 16)))
    (call $check (call $name (i32.const 3) (i32.const 128) (i32.load (i32.const 20))))
    (call $check (call $open (i32.const 3) (i32.const 0) (i32.const 32)
      (i32.const 9) (i32.const 0) (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 8)))
    (i32.store (i32.const 0) (i32.const 64))
    (i32.store (i32.const 4) (i32.const 32))
    (call $check (call $read (i32.load (i32.const 8)) (i32.const 0) (i32.const 1) (i32.const 12)))
    (call $check (call $close (i32.load (i32.const 8))))
    (i32.load (i32.const 12)))
)"#;

/// Check the guest-visible name and exact bytes, including the trailing newline.
/// 检查 guest 可见名称和完整字节，包括末尾换行。
fn assert_guest_read(configured: &str, guest: &str) {
    // The unchanged SDK is the name-format oracle, including its leading-slash normalization.
    // 未修改的 SDK 是名称格式依据，包括它对前导斜杠的规范化行为。
    let host = configured
        .split_once(':')
        .map_or(configured, |(_, host)| host);
    let baseline_mapping = format!(
        "{guest}:{}",
        Path::new(host).canonicalize().unwrap().display()
    );
    let baseline = WasiModule::create(None, None, Some(vec![&baseline_mapping])).unwrap();
    let expected_name = read_probe(baseline);
    let wasi = build_wasi_module(&[configured.to_owned()], &HashMap::new()).unwrap();
    assert_eq!(read_probe(wasi), expected_name);
}

/// Read exact bytes and return the complete native guest name without normalization.
/// 读取完整字节，返回未经归一化的完整原生 guest 名称。
fn read_probe(mut wasi: WasiModule) -> Vec<u8> {
    let mut imports: HashMap<String, &mut dyn SyncInst> = HashMap::new();
    imports.insert(wasi.name().to_owned(), wasi.as_mut());
    let store = Store::new(None, imports).unwrap();
    let mut vm = Vm::new(store);
    let module = Module::from_bytes(None, wat2wasm(READ_PROBE.as_bytes()).unwrap()).unwrap();
    vm.register_module(None, module).unwrap();
    let result = vm.run_func(None, "probe", params!()).unwrap();
    assert_eq!(result[0].to_i32(), 5);
    let memory = vm
        .active_module()
        .unwrap()
        .get_memory_ref("memory")
        .unwrap();
    assert_eq!(memory.get_data(64, 5).unwrap(), b"wasi\n");
    let name_len = u32::from_le_bytes(memory.get_data(20, 4).unwrap().try_into().unwrap());
    memory.get_data(128, name_len).unwrap()
}

fn assert_invalid(path: &Path) {
    let configured = path.to_str().unwrap().to_owned();
    let result = build_wasi_module(&[configured.clone()], &HashMap::new());
    assert!(matches!(
        result,
        Err(ExecutionError::InvalidConfiguration { .. })
    ));
    // The public preflight must retain the configuration error, not wrap it as a VM error.
    // 公共预检必须保留配置错误，不能包装成 VM 错误。
    let bytes = wat2wasm(b"(module)").unwrap();
    assert!(matches!(
        precheck_host_abi(&bytes, true, &[configured], &HashMap::new()),
        Err(ExecutionError::InvalidConfiguration { .. })
    ));
}

#[test]
fn wasi_reads_regular_directory() {
    let temp = tempfile::tempdir().unwrap();
    let host = temp.path().canonicalize().unwrap();
    std::fs::write(host.join("probe.txt"), b"wasi\n").unwrap();
    let path = host.to_str().unwrap();
    assert_guest_read(path, path);
}

#[cfg(unix)]
#[test]
fn wasi_reads_symlink_preserving_guest_name() {
    let temp = tempfile::tempdir().unwrap();
    let host = temp.path().join("real");
    let link = temp.path().join("guest");
    std::fs::create_dir(&host).unwrap();
    std::fs::write(host.join("probe.txt"), b"wasi\n").unwrap();
    std::os::unix::fs::symlink(&host, &link).unwrap();
    let path = link.to_str().unwrap();
    assert_guest_read(path, path);
}

#[test]
fn wasi_preserves_explicit_guest_host_mapping() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("probe.txt"), b"wasi\n").unwrap();
    assert_guest_read(&format!("/sandbox:{}", temp.path().display()), "/sandbox");
}

#[test]
fn wasi_rejects_missing_directory() {
    let temp = tempfile::tempdir().unwrap();
    assert_invalid(&temp.path().join("missing"));
}

#[test]
fn wasi_rejects_regular_file() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("file");
    std::fs::write(&file, b"not a directory").unwrap();
    assert_invalid(&file);
}

#[cfg(unix)]
#[test]
fn wasi_rejects_dangling_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let link = temp.path().join("dangling");
    std::os::unix::fs::symlink(temp.path().join("missing"), &link).unwrap();
    assert_invalid(&link);
}

#[test]
fn wasi_accepts_empty_directory_list() {
    let wasi = build_wasi_module(&[], &HashMap::new()).unwrap();
    assert!(wasi.get_native_handler(3).is_err());
}

#[test]
fn wasi_rejects_unrepresentable_mappings() {
    for value in ["", ":/tmp", "/guest:", "/guest:/tmp:extra", "/tmp\0ignored"] {
        assert!(matches!(
            build_wasi_module(&[value.to_owned()], &HashMap::new()),
            Err(ExecutionError::InvalidConfiguration { .. })
        ));
    }
}
