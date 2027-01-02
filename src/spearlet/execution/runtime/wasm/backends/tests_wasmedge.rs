//! WasmEdge-specific runtime tests.
//! WasmEdge 专属运行时测试。

use super::super::*;
use crate::spearlet::execution::runtime::{RuntimeConfig, RuntimeType};
use crate::spearlet::execution::ExecutionError;
use std::collections::HashMap;
use wasmedge_sdk::{wat2wasm, Module};

fn wat_bytes(wat: &str) -> Vec<u8> {
    wat2wasm(wat.as_bytes()).expect("compile wat").to_vec()
}

fn link_wat(wat: &str) {
    use super::wasmedge_hostcalls_impl::build_spear_import;
    use wasmedge_sdk::config::{CommonConfigOptions, ConfigBuilder};
    use wasmedge_sdk::{Store, Vm};

    let bytes = wat2wasm(wat.as_bytes()).unwrap();
    let c = ConfigBuilder::new(CommonConfigOptions::default())
        .build()
        .unwrap();
    let spear_import = build_spear_import().unwrap();
    let mut imports = HashMap::new();
    let spear_static = Box::leak(Box::new(spear_import));
    imports.insert("spear".to_string(), spear_static);
    let store = Store::new(Some(&c), imports).unwrap();
    let mut vm = Vm::new(store);

    // In wasmedge-sdk 0.14, ImportObject registration needs to be handled differently.
    // 在 wasmedge-sdk 0.14 中，ImportObject 注册方式与旧版本不同。
    let module = Module::from_bytes(None, bytes).unwrap();
    let _vm = vm.register_module(Some("extern"), module).unwrap();
}

#[test]
fn test_precheck_accepts_supported_spear_imports() {
    let runtime = WasmRuntime::new(&RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: super::super::super::ResourcePoolConfig::default(),
    })
    .unwrap();
    let bytes = wat_bytes(
        r#"(module
            (type $random_bytes_t (func (param i32 i32) (result i32)))
            (type $create_t (func (result i32)))
            (import "spear" "random_bytes" (func $random_bytes (type $random_bytes_t)))
            (import "spear" "cchat_create" (func $cchat_create (type $create_t)))
            (memory (export "memory") 1)
            (func $dummy (result i32) i32.const 0)
            (export "dummy" (func $dummy))
        )"#,
    );

    runtime.precheck_selected_backend_host_abi(&bytes).unwrap();
}

#[test]
fn test_precheck_rejects_unsupported_spear_imports() {
    let runtime = WasmRuntime::new(&RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: super::super::super::ResourcePoolConfig::default(),
    })
    .unwrap();
    let bytes = wat_bytes(
        r#"(module
            (type $write_json_t (func (param i32 i32 i32 i32 i32) (result i32)))
            (import "spear" "cchat_write_json_msg_v2" (func $cchat_write_json_msg_v2 (type $write_json_t)))
            (func $dummy (result i32) i32.const 0)
            (export "dummy" (func $dummy))
        )"#,
    );

    let error = runtime
        .precheck_selected_backend_host_abi(&bytes)
        .unwrap_err();
    match error {
        ExecutionError::InvalidConfiguration { message } => {
            assert!(message.contains("WASM host ABI precheck failed"));
            assert!(message.contains("cchat_write_json_msg_v2"));
        }
        other => panic!("expected InvalidConfiguration error, got {:?}", other),
    }
}

#[test]
fn test_link_cchat_write_json_msg() {
    let wat = r#"(module
        (type $create_t (func (result i32)))
        (type $write_json_t (func (param i32 i32 i32 i32 i32) (result i32)))
        (import "spear" "cchat_create" (func $cchat_create (type $create_t)))
        (import "spear" "cchat_write_json_msg" (func $cchat_write_json_msg (type $write_json_t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_time_now_ms() {
    let wat = r#"(module
        (type $t (func (result i64)))
        (import "spear" "time_now_ms" (func $time_now_ms (type $t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_wall_time_s() {
    let wat = r#"(module
        (type $t (func (result i64)))
        (import "spear" "wall_time_s" (func $wall_time_s (type $t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_random_i64() {
    let wat = r#"(module
        (type $t (func (result i64)))
        (import "spear" "random_i64" (func $random_i64 (type $t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_random_bytes() {
    let wat = r#"(module
        (type $t (func (param i32 i32) (result i32)))
        (import "spear" "random_bytes" (func $random_bytes (type $t)))
        (memory (export "memory") 1)
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_sleep_ms() {
    let wat = r#"(module
        (type $t (func (param i32)))
        (import "spear" "sleep_ms" (func $sleep_ms (type $t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_cchat_hostcalls() {
    let wat = r#"(module
        (type $create_t (func (result i32)))
        (type $write_msg_t (func (param i32 i32 i32 i32 i32) (result i32)))
        (type $write_fn_t (func (param i32 i32 i32 i32) (result i32)))
        (type $ctl_t (func (param i32 i32 i32 i32) (result i32)))
        (type $send_t (func (param i32 i32) (result i32)))
        (type $recv_t (func (param i32 i32 i32) (result i32)))
        (type $close_t (func (param i32) (result i32)))
        (import "spear" "cchat_create" (func $cchat_create (type $create_t)))
        (import "spear" "cchat_write_msg" (func $cchat_write_msg (type $write_msg_t)))
        (import "spear" "cchat_write_fn" (func $cchat_write_fn (type $write_fn_t)))
        (import "spear" "cchat_ctl" (func $cchat_ctl (type $ctl_t)))
        (import "spear" "cchat_send" (func $cchat_send (type $send_t)))
        (import "spear" "cchat_recv" (func $cchat_recv (type $recv_t)))
        (import "spear" "cchat_close" (func $cchat_close (type $close_t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_rtasr_mic_hostcalls() {
    let wat = r#"(module
        (type $create_t (func (result i32)))
        (type $ctl_t (func (param i32 i32 i32 i32) (result i32)))
        (type $write_t (func (param i32 i32 i32) (result i32)))
        (type $read_t (func (param i32 i32 i32) (result i32)))
        (type $close_t (func (param i32) (result i32)))
        (import "spear" "rtasr_create" (func $rtasr_create (type $create_t)))
        (import "spear" "rtasr_ctl" (func $rtasr_ctl (type $ctl_t)))
        (import "spear" "rtasr_write" (func $rtasr_write (type $write_t)))
        (import "spear" "rtasr_read" (func $rtasr_read (type $read_t)))
        (import "spear" "rtasr_close" (func $rtasr_close (type $close_t)))
        (import "spear" "mic_create" (func $mic_create (type $create_t)))
        (import "spear" "mic_ctl" (func $mic_ctl (type $ctl_t)))
        (import "spear" "mic_read" (func $mic_read (type $read_t)))
        (import "spear" "mic_close" (func $mic_close (type $close_t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_link_fd_epoll_fullname_hostcalls() {
    let wat = r#"(module
        (type $ep_create_t (func (result i32)))
        (type $ep_ctl_t (func (param i32 i32 i32 i32) (result i32)))
        (type $ep_wait_t (func (param i32 i32 i32 i32) (result i32)))
        (type $ep_close_t (func (param i32) (result i32)))
        (type $fd_ctl_t (func (param i32 i32 i32 i32) (result i32)))
        (import "spear" "spear_epoll_create" (func $ep_create (type $ep_create_t)))
        (import "spear" "spear_epoll_ctl" (func $ep_ctl (type $ep_ctl_t)))
        (import "spear" "spear_epoll_wait" (func $ep_wait (type $ep_wait_t)))
        (import "spear" "spear_epoll_close" (func $ep_close (type $ep_close_t)))
        (import "spear" "spear_fd_ctl" (func $fd_ctl (type $fd_ctl_t)))
        (func $dummy (result i32) i32.const 0)
        (export "dummy" (func $dummy))
    )"#;
    link_wat(wat);
}

#[test]
fn test_wasmedge_precheck_accepts_wasi_imports_when_enabled() {
    let rt = WasmRuntime::new(&RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: super::super::super::ResourcePoolConfig::default(),
    })
    .unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "wasi_snapshot_preview1" "proc_exit" (func $proc_exit (param i32)))
            (func (export "_start")
                i32.const 0
                call $proc_exit
            )
        )
        "#,
    )
    .expect("valid wat");

    rt.precheck_selected_backend_host_abi(&module)
        .expect("wasi should be accepted for wasmedge when enabled");
}

#[test]
fn test_wasmedge_precheck_rejects_wasi_imports_when_disabled() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "execution_config": {
                "enable_wasi": false,
            }
        }),
    ))
    .unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "wasi_snapshot_preview1" "proc_exit" (func $proc_exit (param i32)))
            (func (export "_start")
                i32.const 0
                call $proc_exit
            )
        )
        "#,
    )
    .expect("valid wat");

    let error = rt
        .precheck_selected_backend_host_abi(&module)
        .expect_err("wasi should be rejected when disabled");
    assert!(error.to_string().contains("enable_wasi"));
}

#[test]
fn test_wasmedge_precheck_rejects_unsupported_non_spear_imports() {
    let rt = WasmRuntime::new(&RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: super::super::super::ResourcePoolConfig::default(),
    })
    .unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "env" "mystery" (func $mystery))
            (func (export "main")
                call $mystery
            )
        )
        "#,
    )
    .expect("valid wat");

    let error = rt
        .precheck_selected_backend_host_abi(&module)
        .expect_err("non-spear imports should be rejected");
    assert!(error
        .to_string()
        .contains("unsupported non-`spear` imports"));
    assert!(error.to_string().contains("env::mystery"));
}
