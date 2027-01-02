//! Wasmi-specific runtime tests.
//! Wasmi 专属运行时测试。

use super::super::*;
use crate::spearlet::execution::host_api::clear_wasm_logs_by_execution;
use crate::spearlet::execution::instance::{
    InstanceConfig, InstanceResourceLimits, NetworkConfig, TaskInstance,
};
use crate::spearlet::execution::runtime::{RuntimeConfig, RuntimeType};
use crate::spearlet::execution::ExecutionError;
use std::collections::HashMap;
use std::sync::Arc;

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

fn rt_cfg_with_stub_backend() -> RuntimeConfig {
    let mut cfg = crate::spearlet::config::SpearletConfig::default();
    cfg.ai.enable_stub_backend = true;
    cfg.ai
        .backends
        .push(crate::spearlet::config::AiBackendConfig {
            name: "stub".to_string(),
            api_profile: crate::spearlet::execution::ai::backends::API_PROFILE_INTERNAL_STUB
                .to_string(),
            base_url: String::new(),
            hosting: Some("local".to_string()),
            model: None,
            credential_ref: None,
            provider_name: Some("internal".to_string()),
            origin: None,
            deployment_id: None,
            weight: 100,
            priority: 0,
            ops: vec!["chat_completions".to_string()],
            features: vec![
                "supports_tools".to_string(),
                "supports_json_schema".to_string(),
                "supports_stream".to_string(),
            ],
            transports: vec!["memory".to_string()],
        });

    RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: Some(cfg),
        project_files: Default::default(),
        resource_pool: super::super::super::ResourcePoolConfig::default(),
    }
}

fn wat_data_bytes(value: &str) -> String {
    value
        .as_bytes()
        .iter()
        .map(|byte| format!("\\{:02x}", byte))
        .collect::<String>()
}

fn dummy_instance_config() -> InstanceConfig {
    InstanceConfig {
        task_id: "task-1".to_string(),
        artifact_id: "art-1".to_string(),
        runtime_type: RuntimeType::Wasm,
        runtime_config: HashMap::new(),
        task_config: HashMap::new(),
        artifact: None,
        environment: HashMap::new(),
        resource_limits: InstanceResourceLimits::default(),
        network_config: NetworkConfig::default(),
        max_concurrent_requests: 1,
        request_timeout_ms: 1000,
    }
}

fn make_wasmi_handle(
    module_name: &str,
    exports: Vec<String>,
    module_bytes: Vec<u8>,
    fuel_remaining: u64,
) -> WasmInstanceHandle {
    let state = WasmInstanceState {
        initialized: true,
        memory_usage: 0,
        fuel_remaining,
        last_execution_time: None,
        is_running: false,
        current_function: None,
    };
    let (tx, _rx) = std::sync::mpsc::channel::<WasmWorkerRequest>();
    WasmInstanceHandle {
        instance_id: uuid::Uuid::new_v4().to_string(),
        module_handle: WasmModuleHandle {
            module_id: uuid::Uuid::new_v4().to_string(),
            module_name: module_name.to_string(),
            module_size: 0,
            module_hash: "h".to_string(),
            compilation_time: std::time::SystemTime::now(),
            exported_functions: exports,
            memory_usage: 0,
            module_bytes,
        },
        state: Arc::new(Mutex::new(state)),
        execution_stats: Arc::new(Mutex::new(WasmExecutionStats::default())),
        req_tx: tx,
        req_rx: Arc::new(Mutex::new(None)),
        exec_lock: Arc::new(tokio::sync::Mutex::new(())),
    }
}

#[test]
fn test_wasmi_precheck_accepts_supported_spear_imports() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "spear" "time_now_ms" (func $time_now_ms (result i64)))
            (import "spear" "random_bytes" (func $random_bytes (param i32 i32) (result i32)))
            (memory (export "memory") 1)
            (func (export "main")
                call $time_now_ms
                drop
                i32.const 0
                i32.const 8
                call $random_bytes
                drop
            )
        )
        "#,
    )
    .expect("valid wat");

    rt.precheck_selected_backend_host_abi(&module)
        .expect("supported imports");
}

#[test]
fn test_wasmi_precheck_accepts_supported_user_stream_imports() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "spear" "user_stream_ctl_open" (func $user_stream_ctl_open (result i32)))
            (import "spear" "user_stream_close" (func $user_stream_close (param i32) (result i32)))
            (func (export "main") (result i32)
                call $user_stream_ctl_open
                call $user_stream_close
            )
        )
        "#,
    )
    .expect("valid wat");

    rt.precheck_selected_backend_host_abi(&module)
        .expect("supported imports");
}

#[test]
fn test_wasmi_precheck_accepts_supported_cchat_imports() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "spear" "cchat_create" (func $cchat_create (result i32)))
            (import "spear" "cchat_write_json_msg" (func $cchat_write_json_msg (param i32 i32 i32 i32 i32) (result i32)))
            (import "spear" "cchat_close" (func $cchat_close (param i32) (result i32)))
            (func (export "main") (result i32)
                (local $handle i32)
                call $cchat_create
                local.set $handle
                local.get $handle
                i32.const 0
                i32.const 0
                i32.const 0
                i32.const 0
                call $cchat_write_json_msg
                drop
                local.get $handle
                call $cchat_close
            )
        )
        "#,
    )
    .expect("valid wat");

    rt.precheck_selected_backend_host_abi(&module)
        .expect("supported imports");
}

#[test]
fn test_wasmi_precheck_accepts_supported_epoll_imports() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "spear" "spear_epoll_create" (func $ep_create (result i32)))
            (import "spear" "spear_epoll_close" (func $ep_close (param i32) (result i32)))
            (func (export "main") (result i32)
                call $ep_create
                call $ep_close
            )
        )
        "#,
    )
    .expect("valid wat");

    rt.precheck_selected_backend_host_abi(&module)
        .expect("supported imports");
}

#[test]
fn test_wasmi_precheck_accepts_supported_rtasr_and_mic_imports() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let module = wat::parse_str(
        r#"
        (module
            (import "spear" "rtasr_create" (func $rtasr_create (result i32)))
            (import "spear" "rtasr_close" (func $rtasr_close (param i32) (result i32)))
            (import "spear" "mic_create" (func $mic_create (result i32)))
            (import "spear" "mic_close" (func $mic_close (param i32) (result i32)))
            (func (export "main") (result i32)
                (local $rtasr_handle i32)
                (local $mic_handle i32)
                call $rtasr_create
                local.set $rtasr_handle
                call $mic_create
                local.set $mic_handle
                local.get $rtasr_handle
                call $rtasr_close
                drop
                local.get $mic_handle
                call $mic_close
            )
        )
        "#,
    )
    .expect("valid wat");

    rt.precheck_selected_backend_host_abi(&module)
        .expect("supported imports");
}

#[test]
fn test_wasmi_precheck_accepts_wasi_imports_when_enabled() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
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
        .expect("wasi should be accepted for wasmi when enabled");
}

#[test]
fn test_wasmi_precheck_rejects_wasi_imports_when_disabled() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "execution_config": {
                "enable_wasi": false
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
        .expect_err("wasi should be rejected for wasmi when disabled");
    assert!(error.to_string().contains("enable_wasi"));
}

#[test]
fn test_wasmi_precheck_rejects_unsupported_non_spear_imports() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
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

#[tokio::test]
async fn test_wasmi_execute_wasi_environ_sizes_get() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "execution_config": {
                "enable_wasi": true,
                "wasi_env_vars": {
                    "SPEAR_WASI_TEST": "1"
                }
            }
        }),
    ))
    .unwrap();
    let handle = make_wasmi_handle(
        "wasi_environ_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "wasi_snapshot_preview1" "environ_sizes_get"
                    (func $environ_sizes_get (param i32 i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "main") (result i32)
                    (local $rc i32)
                    i32.const 0
                    i32.const 4
                    call $environ_sizes_get
                    local.set $rc
                    local.get $rc
                    i32.eqz
                    i32.const 0
                    i32.load
                    i32.const 1
                    i32.ge_s
                    i32.and
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[1]");
}

#[tokio::test]
async fn test_wasmi_capture_wasi_stdout_and_stderr_into_wasm_logs() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "execution_config": {
                "enable_wasi": true,
                "wasi_stdio_mode": "capture"
            }
        }),
    ))
    .unwrap();
    let execution_id = "exec-wasi-stdio-capture";
    clear_wasm_logs_by_execution(execution_id);
    let handle = make_wasmi_handle(
        "wasi_stdio_capture_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "wasi_snapshot_preview1" "fd_write"
                    (func $fd_write (param i32 i32 i32 i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 0)
                    "\20\00\00\00\0d\00\00\00\30\00\00\00\0d\00\00\00")
                (data (i32.const 32) "hello stdout\n")
                (data (i32.const 48) "hello stderr\n")
                (func (export "main") (result i32)
                    i32.const 1
                    i32.const 0
                    i32.const 1
                    i32.const 64
                    call $fd_write
                    drop
                    i32.const 2
                    i32.const 8
                    i32.const 1
                    i32.const 68
                    call $fd_write
                    drop
                    i32.const 0
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            execution_id,
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[0]");

    let logs =
        crate::spearlet::execution::host_api::get_wasm_logs_by_execution(execution_id, None, 16);
    assert!(logs
        .iter()
        .any(|entry| entry.message.contains("[wasi stdout] hello stdout")));
    assert!(logs
        .iter()
        .any(|entry| entry.message.contains("[wasi stderr] hello stderr")));

    clear_wasm_logs_by_execution(execution_id);
}

#[tokio::test]
async fn test_wasmi_execute_zero_arg_i32_export() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "user_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (func (export "main") (result i32)
                    i32.const 7
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[7]");
}

#[tokio::test]
async fn test_wasmi_execute_random_bytes_writes_guest_memory() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "random_bytes_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "random_bytes" (func $random_bytes (param i32 i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "main") (result i32)
                    (local $rc i32)
                    i32.const 0
                    i32.const 16
                    call $random_bytes
                    local.set $rc
                    local.get $rc
                    i32.eqz
                    i32.const 0
                    i32.load
                    i32.const 4
                    i32.load
                    i32.or
                    i32.const 8
                    i32.load
                    i32.or
                    i32.const 12
                    i32.load
                    i32.or
                    i32.const 0
                    i32.ne
                    i32.and
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[1]");
}

#[tokio::test]
async fn test_wasmi_execute_user_stream_ctl_open_and_close() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "user_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "user_stream_ctl_open" (func $user_stream_ctl_open (result i32)))
                (import "spear" "user_stream_close" (func $user_stream_close (param i32) (result i32)))
                (func (export "main") (result i32)
                    call $user_stream_ctl_open
                    call $user_stream_close
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[0]");
}

#[tokio::test]
async fn test_wasmi_execute_cchat_create_write_msg_and_close() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "cchat_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "cchat_create" (func $cchat_create (result i32)))
                (import "spear" "cchat_write_msg" (func $cchat_write_msg (param i32 i32 i32 i32 i32) (result i32)))
                (import "spear" "cchat_close" (func $cchat_close (param i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 0) "user")
                (data (i32.const 16) "hello")
                (func (export "main") (result i32)
                    (local $fd i32)
                    call $cchat_create
                    local.set $fd
                    local.get $fd
                    i32.const 0
                    i32.const 4
                    i32.const 16
                    i32.const 5
                    call $cchat_write_msg
                    drop
                    local.get $fd
                    call $cchat_close
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[0]");
}

#[tokio::test]
async fn test_wasmi_execute_cchat_write_json_msg_and_close() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "cchat_json_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "cchat_create" (func $cchat_create (result i32)))
                (import "spear" "cchat_write_json_msg" (func $cchat_write_json_msg (param i32 i32 i32 i32 i32) (result i32)))
                (import "spear" "cchat_close" (func $cchat_close (param i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 0) "user")
                (data (i32.const 16) "{\"type\":\"text\",\"text\":\"hello\"}")
                (func (export "main") (result i32)
                    (local $fd i32)
                    call $cchat_create
                    local.set $fd
                    local.get $fd
                    i32.const 0
                    i32.const 4
                    i32.const 16
                    i32.const 30
                    call $cchat_write_json_msg
                    drop
                    local.get $fd
                    call $cchat_close
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[0]");
}

#[tokio::test]
async fn test_wasmi_execute_cchat_auto_tool_call_with_exported_table() {
    let role = "user";
    let prompt = "sum 7 35";
    let tool_output = "tool_ok";
    let tool_schema = serde_json::json!({
        "type": "function",
        "function": {"name": "sum", "parameters": {"type": "object"}}
    })
    .to_string();
    let arena_ptr_json = serde_json::json!({
        "key": crate::spearlet::param_keys::chat::TOOL_ARENA_PTR,
        "value": 512
    })
    .to_string();
    let arena_len_json = serde_json::json!({
        "key": crate::spearlet::param_keys::chat::TOOL_ARENA_LEN,
        "value": 256
    })
    .to_string();
    let role_data = wat_data_bytes(role);
    let prompt_data = wat_data_bytes(prompt);
    let tool_schema_data = wat_data_bytes(&tool_schema);
    let tool_output_data = wat_data_bytes(tool_output);
    let arena_ptr_data = wat_data_bytes(&arena_ptr_json);
    let arena_len_data = wat_data_bytes(&arena_len_json);
    let wat = format!(
        r#"
        (module
            (type $write_msg_t (func (param i32 i32 i32 i32 i32) (result i32)))
            (type $write_fn_t (func (param i32 i32 i32 i32) (result i32)))
            (type $ctl_t (func (param i32 i32 i32 i32) (result i32)))
            (type $send_t (func (param i32 i32) (result i32)))
            (type $recv_t (func (param i32 i32 i32) (result i32)))
            (type $close_t (func (param i32) (result i32)))
            (type $tool_t (func (param i32 i32 i32 i32) (result i32)))
            (import "spear" "cchat_create" (func $cchat_create (result i32)))
            (import "spear" "cchat_write_msg" (func $cchat_write_msg (type $write_msg_t)))
            (import "spear" "cchat_write_fn" (func $cchat_write_fn (type $write_fn_t)))
            (import "spear" "cchat_ctl" (func $cchat_ctl (type $ctl_t)))
            (import "spear" "cchat_send" (func $cchat_send (type $send_t)))
            (import "spear" "cchat_recv" (func $cchat_recv (type $recv_t)))
            (import "spear" "cchat_close" (func $cchat_close (type $close_t)))
            (memory (export "memory") 1)
            (table (export "__indirect_function_table") 1 funcref)
            (global $tool_called (mut i32) (i32.const 0))
            (data (i32.const 0) "{role_data}")
            (data (i32.const 32) "{prompt_data}")
            (data (i32.const 96) "{tool_schema_data}")
            (data (i32.const 256) "{tool_output_data}")
            (data (i32.const 320) "{arena_ptr_data}")
            (data (i32.const 384) "{arena_len_data}")
            (elem (i32.const 0) $sum)
            (func $sum (type $tool_t) (param $args_ptr i32) (param $args_len i32) (param $out_ptr i32) (param $out_len_ptr i32) (result i32)
                i32.const 1
                global.set $tool_called
                local.get $out_len_ptr
                i32.const 7
                i32.store
                local.get $out_ptr
                i32.const 256
                i32.const 7
                memory.copy
                i32.const 0
            )
            (func (export "main") (result i32)
                (local $fd i32)
                (local $resp_fd i32)
                call $cchat_create
                local.set $fd
                i32.const 640
                i32.const {arena_ptr_len}
                i32.store
                i32.const 644
                i32.const {arena_len_len}
                i32.store
                local.get $fd
                i32.const 1
                i32.const 320
                i32.const 640
                call $cchat_ctl
                drop
                local.get $fd
                i32.const 1
                i32.const 384
                i32.const 644
                call $cchat_ctl
                drop
                local.get $fd
                i32.const 0
                i32.const {role_len}
                i32.const 32
                i32.const {prompt_len}
                call $cchat_write_msg
                drop
                local.get $fd
                i32.const 0
                i32.const 96
                i32.const {tool_schema_len}
                call $cchat_write_fn
                drop
                local.get $fd
                i32.const 2
                call $cchat_send
                local.set $resp_fd
                i32.const 1400
                i32.const 512
                i32.store
                local.get $resp_fd
                i32.const 1024
                i32.const 1400
                call $cchat_recv
                drop
                local.get $fd
                call $cchat_close
                drop
                global.get $tool_called
            )
        )
        "#,
        role_data = role_data,
        role_len = role.len(),
        prompt_data = prompt_data,
        prompt_len = prompt.len(),
        tool_schema_len = tool_schema.len(),
        tool_schema_data = tool_schema_data,
        tool_output_data = tool_output_data,
        arena_ptr_data = arena_ptr_data,
        arena_ptr_len = arena_ptr_json.len(),
        arena_len_data = arena_len_data,
        arena_len_len = arena_len_json.len(),
    );
    let rt = WasmRuntime::new(&rt_cfg_with_stub_backend()).unwrap();
    let handle = make_wasmi_handle(
        "cchat_auto_tool_module",
        vec!["main".to_string()],
        wat::parse_str(&wat).expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[1]");
}

#[tokio::test]
async fn test_wasmi_execute_epoll_wait_and_fd_ctl() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "epoll_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "spear_epoll_create" (func $ep_create (result i32)))
                (import "spear" "spear_epoll_wait" (func $ep_wait (param i32 i32 i32 i32) (result i32)))
                (import "spear" "spear_fd_ctl" (func $fd_ctl (param i32 i32 i32 i32) (result i32)))
                (import "spear" "spear_epoll_close" (func $ep_close (param i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "main") (result i32)
                    (local $epfd i32)
                    (local $wait_rc i32)
                    (local $fd_ctl_rc i32)
                    (local $close_rc i32)
                    call $ep_create
                    local.set $epfd
                    i32.const 68
                    i32.const 8
                    i32.store
                    local.get $epfd
                    i32.const 64
                    i32.const 68
                    i32.const 0
                    call $ep_wait
                    local.set $wait_rc
                    i32.const 132
                    i32.const 64
                    i32.store
                    local.get $epfd
                    i32.const 3
                    i32.const 96
                    i32.const 132
                    call $fd_ctl
                    local.set $fd_ctl_rc
                    local.get $epfd
                    call $ep_close
                    local.set $close_rc
                    local.get $wait_rc
                    i32.eqz
                    local.get $fd_ctl_rc
                    i32.const 0
                    i32.gt_s
                    i32.and
                    local.get $close_rc
                    i32.eqz
                    i32.and
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[1]");
}

#[tokio::test]
async fn test_wasmi_execute_rtasr_and_mic_status_roundtrip() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "rtasr_mic_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "rtasr_create" (func $rtasr_create (result i32)))
                (import "spear" "rtasr_ctl" (func $rtasr_ctl (param i32 i32 i32 i32) (result i32)))
                (import "spear" "rtasr_close" (func $rtasr_close (param i32) (result i32)))
                (import "spear" "mic_create" (func $mic_create (result i32)))
                (import "spear" "mic_ctl" (func $mic_ctl (param i32 i32 i32 i32) (result i32)))
                (import "spear" "mic_close" (func $mic_close (param i32) (result i32)))
                (memory (export "memory") 1)
                (func (export "main") (result i32)
                    (local $rt_fd i32)
                    (local $mic_fd i32)
                    (local $rt_rc i32)
                    (local $mic_rc i32)
                    (local $rt_close i32)
                    (local $mic_close i32)
                    call $rtasr_create
                    local.set $rt_fd
                    i32.const 68
                    i32.const 512
                    i32.store
                    local.get $rt_fd
                    i32.const 3
                    i32.const 64
                    i32.const 68
                    call $rtasr_ctl
                    local.set $rt_rc
                    local.get $rt_fd
                    call $rtasr_close
                    local.set $rt_close
                    call $mic_create
                    local.set $mic_fd
                    i32.const 644
                    i32.const 512
                    i32.store
                    local.get $mic_fd
                    i32.const 2
                    i32.const 640
                    i32.const 644
                    call $mic_ctl
                    local.set $mic_rc
                    local.get $mic_fd
                    call $mic_close
                    local.set $mic_close
                    local.get $rt_rc
                    i32.const 0
                    i32.gt_s
                    local.get $mic_rc
                    i32.const 0
                    i32.gt_s
                    i32.and
                    local.get $rt_close
                    i32.eqz
                    i32.and
                    local.get $mic_close
                    i32.eqz
                    i32.and
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[1]");
}

#[tokio::test]
async fn test_wasmi_execute_rtasr_stub_event_read() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "rtasr_read_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "spear_epoll_create" (func $ep_create (result i32)))
                (import "spear" "spear_epoll_ctl" (func $ep_ctl (param i32 i32 i32 i32) (result i32)))
                (import "spear" "spear_epoll_wait" (func $ep_wait (param i32 i32 i32 i32) (result i32)))
                (import "spear" "spear_epoll_close" (func $ep_close (param i32) (result i32)))
                (import "spear" "rtasr_create" (func $rtasr_create (result i32)))
                (import "spear" "rtasr_ctl" (func $rtasr_ctl (param i32 i32 i32 i32) (result i32)))
                (import "spear" "rtasr_read" (func $rtasr_read (param i32 i32 i32) (result i32)))
                (import "spear" "rtasr_close" (func $rtasr_close (param i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 256) "{\"key\":\"stub_event_interval_ms\",\"value\":20}")
                (func (export "main") (result i32)
                    (local $epfd i32)
                    (local $fd i32)
                    (local $wait_rc i32)
                    (local $read_rc i32)
                    (local $close_rc i32)
                    (local $ep_close_rc i32)
                    call $ep_create
                    local.set $epfd
                    call $rtasr_create
                    local.set $fd
                    i32.const 240
                    i32.const 38
                    i32.store
                    local.get $fd
                    i32.const 1
                    i32.const 256
                    i32.const 240
                    call $rtasr_ctl
                    drop
                    local.get $epfd
                    i32.const 1
                    local.get $fd
                    i32.const 1
                    call $ep_ctl
                    drop
                    local.get $fd
                    i32.const 2
                    i32.const 0
                    i32.const 0
                    call $rtasr_ctl
                    drop
                    i32.const 520
                    i32.const 8
                    i32.store
                    local.get $epfd
                    i32.const 512
                    i32.const 520
                    i32.const 500
                    call $ep_wait
                    local.set $wait_rc
                    i32.const 772
                    i32.const 512
                    i32.store
                    local.get $fd
                    i32.const 768
                    i32.const 772
                    call $rtasr_read
                    local.set $read_rc
                    local.get $fd
                    call $rtasr_close
                    local.set $close_rc
                    local.get $epfd
                    call $ep_close
                    local.set $ep_close_rc
                    local.get $wait_rc
                    i32.const 0
                    i32.gt_s
                    local.get $read_rc
                    i32.const 0
                    i32.gt_s
                    i32.and
                    local.get $close_rc
                    i32.eqz
                    i32.and
                    local.get $ep_close_rc
                    i32.eqz
                    i32.and
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[1]");
}

#[tokio::test]
async fn test_wasmi_execute_mic_stub_read() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "mic_read_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (import "spear" "sleep_ms" (func $sleep_ms (param i32)))
                (import "spear" "mic_create" (func $mic_create (result i32)))
                (import "spear" "mic_ctl" (func $mic_ctl (param i32 i32 i32 i32) (result i32)))
                (import "spear" "mic_read" (func $mic_read (param i32 i32 i32) (result i32)))
                (import "spear" "mic_close" (func $mic_close (param i32) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 256) "{\"sample_rate_hz\":1000,\"channels\":1,\"format\":\"pcm16\",\"frame_ms\":10,\"source\":\"stub\",\"stub_pcm16_base64\":\"AQACAAMABAA=\"}")
                (func (export "main") (result i32)
                    (local $fd i32)
                    (local $ctl_rc i32)
                    (local $read_rc i32)
                    (local $close_rc i32)
                    call $mic_create
                    local.set $fd
                    i32.const 240
                    i32.const 118
                    i32.store
                    local.get $fd
                    i32.const 1
                    i32.const 256
                    i32.const 240
                    call $mic_ctl
                    local.set $ctl_rc
                    i32.const 20
                    call $sleep_ms
                    i32.const 772
                    i32.const 512
                    i32.store
                    local.get $fd
                    i32.const 768
                    i32.const 772
                    call $mic_read
                    local.set $read_rc
                    local.get $fd
                    call $mic_close
                    local.set $close_rc
                    local.get $ctl_rc
                    i32.eqz
                    local.get $read_rc
                    i32.const 0
                    i32.gt_s
                    i32.and
                    local.get $close_rc
                    i32.eqz
                    i32.and
                )
            )
            "#,
        )
        .expect("valid wat"),
        1000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[1]");
}

#[tokio::test]
async fn test_wasmi_resumes_across_fuel_slices() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "security_config": {
                "fuel_limit": 5_000_000
            }
        }),
    ))
    .unwrap();
    let handle = make_wasmi_handle(
        "user_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (func (export "main") (result i32)
                    (local $i i32)
                    (loop $work
                        local.get $i
                        i32.const 30000
                        i32.lt_s
                        if
                            local.get $i
                            i32.const 1
                            i32.add
                            local.set $i
                            br $work
                        end
                    )
                    local.get $i
                )
            )
            "#,
        )
        .expect("valid wat"),
        5_000_000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let out = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(out, b"[30000]");
}

#[tokio::test]
async fn test_wasmi_reports_resource_exhausted_when_total_fuel_budget_is_spent() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "security_config": {
                "fuel_limit": 1_000
            }
        }),
    ))
    .unwrap();
    let handle = make_wasmi_handle(
        "user_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (func (export "main") (result i32)
                    (loop $work
                        br $work
                    )
                    i32.const 0
                )
            )
            "#,
        )
        .expect("valid wat"),
        1_000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let error = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap_err();
    match error {
        ExecutionError::ResourceExhausted { message } => {
            assert!(message.contains("fuel budget"));
        }
        other => panic!("expected ResourceExhausted error, got {:?}", other),
    }
}

#[tokio::test]
async fn test_wasmi_budget_loop_respects_timeout() {
    let rt = WasmRuntime::new(&rt_cfg()).unwrap();
    let handle = make_wasmi_handle(
        "user_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (func (export "main") (result i32)
                    (loop $work
                        br $work
                    )
                    i32.const 0
                )
            )
            "#,
        )
        .expect("valid wat"),
        1_000_000,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let error = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(5),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap_err();
    match error {
        // The surfaced timeout should preserve the caller-supplied execution budget even though
        // the internal wasmi loop may advance in smaller scheduling quanta.
        // 对外暴露的 timeout 应保留调用方提供的执行预算，即使内部 wasmi 循环可能以更小的调度
        // 时间片推进。
        ExecutionError::ExecutionTimeout { timeout_ms } => assert_eq!(timeout_ms, 5),
        other => panic!("expected timeout error, got {:?}", other),
    }
}

#[tokio::test]
async fn test_wasmi_unlimited_total_fuel_budget_still_respects_timeout() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "security_config": {
                "fuel_limit": 0
            }
        }),
    ))
    .unwrap();
    let handle = make_wasmi_handle(
        "user_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (func (export "main") (result i32)
                    (loop $work
                        br $work
                    )
                    i32.const 0
                )
            )
            "#,
        )
        .expect("valid wat"),
        0,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let error = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(1),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap_err();

    match error {
        ExecutionError::ExecutionTimeout { timeout_ms } => assert_eq!(timeout_ms, 1),
        other => panic!("expected timeout error, got {:?}", other),
    }
}

#[tokio::test]
async fn test_wasmi_honors_configured_resume_step_limit() {
    let rt = WasmRuntime::new(&super::super::test_rt_cfg_with_wasm_settings(
        serde_json::json!({
            "security_config": {
                "fuel_limit": 0,
                "max_resume_steps": 1
            }
        }),
    ))
    .unwrap();
    let handle = make_wasmi_handle(
        "user_module",
        vec!["main".to_string()],
        wat::parse_str(
            r#"
            (module
                (func (export "main") (result i32)
                    (loop $work
                        br $work
                    )
                    i32.const 0
                )
            )
            "#,
        )
        .expect("valid wat"),
        0,
    );
    let instance = Arc::new(TaskInstance::new(
        "task-1".to_string(),
        dummy_instance_config(),
    ));

    let error = rt
        .execute_wasm_function(
            &instance,
            &handle,
            "exec-test",
            "main",
            Some(30_000),
            &std::collections::HashMap::new(),
            &[],
        )
        .await
        .unwrap_err();

    match error {
        ExecutionError::ResourceExhausted { message } => {
            assert!(message.contains("resumable slice limit"));
        }
        other => panic!("expected ResourceExhausted error, got {:?}", other),
    }
}
