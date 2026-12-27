//! Backend-neutral hostcall contract tests.
//! 后端无关的 hostcall 契约测试。

mod chat_tool_loop;
mod execution_cancellation;
mod file_asr;
mod project_files;
#[cfg(feature = "wasmedge")]
mod realtime_lifetime;

use super::super::*;
use crate::spearlet::execution::host_api::user_stream::{
    map_ws_close_to_channels, ws_pop_any_outbound, ws_push_frame, ExecutionUserStreamHub,
};
use crate::spearlet::execution::host_api::{
    clear_wasm_logs_by_execution, get_wasm_logs_by_execution,
};
use crate::spearlet::execution::instance::{
    InstanceConfig, InstanceResourceLimits, NetworkConfig, TaskInstance,
};
use crate::spearlet::execution::runtime::{RuntimeConfig, RuntimeType};
use std::collections::HashMap;
use std::sync::Arc;
#[cfg(feature = "wasmedge")]
use std::sync::{Mutex, OnceLock};

fn rt_cfg() -> RuntimeConfig {
    super::super::test_rt_cfg_with_wasm_settings(serde_json::json!({
        "execution_config": {
            "enable_wasi": false,
            "wasi_allowed_dirs": [],
            "wasi_env_vars": {},
        }
    }))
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

    // A JSON error response must not disguise an invalid backend fixture.
    // 不能让 JSON 错误响应掩盖无效的 backend 测试配置。
    cfg.ai.backends[0]
        .typed_view()
        .expect("valid stub backend fixture");
    let mut runtime_cfg = rt_cfg();
    runtime_cfg.spearlet_config = Some(cfg);
    runtime_cfg
}

fn dummy_instance_config() -> InstanceConfig {
    InstanceConfig {
        task_id: "task-phase5-contract".to_string(),
        artifact_id: "art-phase5-contract".to_string(),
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

fn compile_wat_bytes(wat: &str) -> Vec<u8> {
    wat::parse_str(wat).expect("valid contract wat")
}

fn wat_data_bytes(value: &[u8]) -> String {
    value
        .iter()
        .map(|byte| format!("\\{:02x}", byte))
        .collect::<String>()
}

fn build_ssf_v1_frame(stream_id: u32, msg_type: u16, meta: &[u8], data: &[u8]) -> Vec<u8> {
    let header_len: u16 = 32;
    let mut out = Vec::with_capacity(header_len as usize + meta.len() + data.len());
    out.extend_from_slice(b"SPST");
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&header_len.to_le_bytes());
    out.extend_from_slice(&msg_type.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&stream_id.to_le_bytes());
    out.extend_from_slice(&1_u64.to_le_bytes());
    out.extend_from_slice(&(meta.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(meta);
    out.extend_from_slice(data);
    out
}

fn cleanup_execution_state(execution_id: &str) {
    clear_wasm_logs_by_execution(execution_id);
    map_ws_close_to_channels(execution_id);
}

/// Cleanup guard for one synthetic execution ID.
/// 一个 synthetic execution ID 的清理守卫。
struct ExecutionContractGuard {
    execution_id: String,
}

impl ExecutionContractGuard {
    fn new(prefix: &str) -> Self {
        let execution_id: String = format!("{}-{}", prefix, uuid::Uuid::new_v4());
        cleanup_execution_state(&execution_id);
        Self { execution_id }
    }

    fn execution_id(&self) -> &str {
        &self.execution_id
    }
}

impl Drop for ExecutionContractGuard {
    fn drop(&mut self) {
        cleanup_execution_state(&self.execution_id);
    }
}

struct ContractBackendNoiseGuard {
    #[cfg(feature = "wasmedge")]
    _serial_guard: std::sync::MutexGuard<'static, ()>,
}

impl ContractBackendNoiseGuard {
    fn new() -> Self {
        #[cfg(feature = "wasmedge")]
        {
            static WASMEDGE_TEST_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
            let serial_guard = WASMEDGE_TEST_LOG_LOCK
                .get_or_init(|| Mutex::new(()))
                .lock()
                .expect("wasmedge test log lock poisoned");
            wasmedge_sdk::LogManager::log_off();
            Self {
                _serial_guard: serial_guard,
            }
        }
        #[cfg(not(feature = "wasmedge"))]
        {
            Self {}
        }
    }
}

impl Drop for ContractBackendNoiseGuard {
    fn drop(&mut self) {
        #[cfg(feature = "wasmedge")]
        {
            wasmedge_sdk::LogManager::log_error_info();
        }
    }
}

/// Run one contract module through the real selected backend path.
/// 通过真实选中的 backend 路径执行一个契约模块。
async fn run_contract_module(
    runtime: &WasmRuntime,
    execution_id: &str,
    wat: &str,
) -> crate::spearlet::execution::ExecutionResult<Vec<u8>> {
    let _backend_noise_guard = ContractBackendNoiseGuard::new();
    let instance_config = dummy_instance_config();
    let module_bytes = compile_wat_bytes(wat);
    runtime.precheck_selected_backend_host_abi(&module_bytes)?;
    let module_handle = runtime.load_wasm_module(&module_bytes).await?;
    let wasm_handle = Arc::new(
        runtime
            .create_wasm_instance(module_handle, &instance_config)
            .await?,
    );
    let instance = Arc::new(TaskInstance::new(
        instance_config.task_id.clone(),
        instance_config,
    ));
    instance.set_runtime_handle(wasm_handle.clone());
    runtime.start_instance(&instance).await?;
    let exec_result = runtime
        .execute_wasm_function(
            &instance,
            &wasm_handle,
            execution_id,
            "main",
            Some(1000),
            &HashMap::new(),
            &[],
        )
        .await;
    let stop_result = runtime.stop_instance(&instance).await;
    stop_result?;
    exec_result
}

/// Assert that a synthetic execution wrote the expected success marker.
/// 断言 synthetic execution 已经写入了预期的成功标记日志。
fn assert_contract_log_contains(execution_id: &str, marker: &str) {
    let logs = get_wasm_logs_by_execution(execution_id, None, 16);
    assert!(
        logs.iter().any(|entry| entry.message.contains(marker)),
        "expected contract marker `{marker}` to be visible through shared host API"
    );
}

#[tokio::test]
async fn test_hostcall_contract_log_roundtrip() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-log");
    let message = "phase5-log-ok";
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message}")
            (func (export "main")
                (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                drop
            )
        )"#,
        message = message,
        message_len = message.len(),
    );

    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}

#[tokio::test]
async fn test_hostcall_contract_log_invalid_ptr_errno() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-log-invalid-ptr");
    let message = "invalid-ptr-ok";
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message}")
            (func (export "main")
                (if
                    (i32.eq
                        (call $log (i32.const 2) (i32.const 65536) (i32.const 4))
                        (i32.const -14)
                    )
                    (then
                        (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                        drop
                    )
                )
            )
        )"#,
        message = message,
        message_len = message.len(),
    );

    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}

#[tokio::test]
async fn test_hostcall_contract_user_stream_write_roundtrip() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-user-stream");
    let frame = build_ssf_v1_frame(7, 1, b"", b"phase5-user-stream");
    let wat = format!(
        r#"(module
            (type $us_open_t (func (param i32 i32) (result i32)))
            (type $us_write_t (func (param i32 i32 i32) (result i32)))
            (import "spear" "user_stream_open" (func $user_stream_open (type $us_open_t)))
            (import "spear" "user_stream_write" (func $user_stream_write (type $us_write_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{frame_bytes}")
            (func (export "main")
                (local $fd i32)
                (local.set $fd (call $user_stream_open (i32.const 7) (i32.const 2)))
                (call $user_stream_write (local.get $fd) (i32.const 0) (i32.const {frame_len}))
                drop
            )
        )"#,
        frame_bytes = wat_data_bytes(&frame),
        frame_len = frame.len(),
    );

    ExecutionUserStreamHub::get_or_create(execution.execution_id()).mark_connected(7);
    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");

    let outbound = ws_pop_any_outbound(execution.execution_id())
        .expect("shared host API should expose one outbound frame");
    assert_eq!(outbound, frame);
}

#[tokio::test]
async fn test_hostcall_contract_user_stream_read_roundtrip() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-user-stream-read");
    let message = "phase5-user-stream-read-ok";
    let frame = build_ssf_v1_frame(9, 2, b"", b"hello");
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (type $us_open_t (func (param i32 i32) (result i32)))
            (type $us_read_t (func (param i32 i32 i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (import "spear" "user_stream_open" (func $user_stream_open (type $us_open_t)))
            (import "spear" "user_stream_read" (func $user_stream_read (type $us_read_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message}")
            (func (export "main")
                (local $fd i32)
                (local $rc i32)
                (i32.store (i32.const 508) (i32.const {frame_len}))
                (local.set $fd (call $user_stream_open (i32.const 9) (i32.const 1)))
                (local.set $rc (call $user_stream_read (local.get $fd) (i32.const 512) (i32.const 508)))
                (if
                    (i32.and
                        (i32.and
                            (i32.eq (local.get $rc) (i32.const {frame_len}))
                            (i32.eq (i32.load (i32.const 508)) (i32.const {frame_len}))
                        )
                        (i32.and
                            (i32.eq (i32.load (i32.const 512)) (i32.const 0x54535053))
                            (i32.and
                                (i32.eq (i32.load (i32.const 544)) (i32.const 0x6c6c6568))
                                (i32.eq (i32.load8_u (i32.const 548)) (i32.const 111))
                            )
                        )
                    )
                    (then
                        (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                        drop
                    )
                )
            )
        )"#,
        message = message,
        message_len = message.len(),
        frame_len = frame.len(),
    );

    ExecutionUserStreamHub::get_or_create(execution.execution_id()).mark_connected(9);
    let rc = ws_push_frame(execution.execution_id(), frame);
    assert_eq!(rc, 0, "inbound frame should be queued before guest read");
    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}

#[tokio::test]
async fn test_hostcall_contract_user_stream_read_buffer_too_small_errno() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-user-stream-small-buffer");
    let message = "phase5-user-stream-small-buffer-ok";
    let frame = build_ssf_v1_frame(9, 2, b"", b"hello");
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (type $us_open_t (func (param i32 i32) (result i32)))
            (type $us_read_t (func (param i32 i32 i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (import "spear" "user_stream_open" (func $user_stream_open (type $us_open_t)))
            (import "spear" "user_stream_read" (func $user_stream_read (type $us_read_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message}")
            (func (export "main")
                (local $fd i32)
                (local $rc i32)
                (i32.store (i32.const 508) (i32.const 8))
                (local.set $fd (call $user_stream_open (i32.const 9) (i32.const 1)))
                (local.set $rc (call $user_stream_read (local.get $fd) (i32.const 512) (i32.const 508)))
                (if
                    (i32.and
                        (i32.eq (local.get $rc) (i32.const -28))
                        (i32.eq (i32.load (i32.const 508)) (i32.const {frame_len}))
                    )
                    (then
                        (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                        drop
                    )
                )
            )
        )"#,
        message = message,
        message_len = message.len(),
        frame_len = frame.len(),
    );

    ExecutionUserStreamHub::get_or_create(execution.execution_id()).mark_connected(9);
    let rc = ws_push_frame(execution.execution_id(), frame);
    assert_eq!(rc, 0, "inbound frame should be queued before guest read");
    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}

#[tokio::test]
async fn test_hostcall_contract_epoll_wait_and_fd_ctl_roundtrip() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-epoll-fdctl");
    let message = "phase5-epoll-fdctl-ok";
    let frame = build_ssf_v1_frame(5, 2, b"", b"ready");
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (type $ep_create_t (func (result i32)))
            (type $ep_ctl_t (func (param i32 i32 i32 i32) (result i32)))
            (type $ep_wait_t (func (param i32 i32 i32 i32) (result i32)))
            (type $ep_close_t (func (param i32) (result i32)))
            (type $us_open_t (func (param i32 i32) (result i32)))
            (type $fd_ctl_t (func (param i32 i32 i32 i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (import "spear" "spear_epoll_create" (func $ep_create (type $ep_create_t)))
            (import "spear" "spear_epoll_ctl" (func $ep_ctl (type $ep_ctl_t)))
            (import "spear" "spear_epoll_wait" (func $ep_wait (type $ep_wait_t)))
            (import "spear" "spear_epoll_close" (func $ep_close (type $ep_close_t)))
            (import "spear" "user_stream_open" (func $user_stream_open (type $us_open_t)))
            (import "spear" "spear_fd_ctl" (func $fd_ctl (type $fd_ctl_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message}")
            (func (export "main")
                (local $epfd i32)
                (local $fd i32)
                (local $ep_ctl_rc i32)
                (local $wait_rc i32)
                (local $kind_rc i32)
                (local $close_rc i32)
                (local.set $epfd (call $ep_create))
                (local.set $fd (call $user_stream_open (i32.const 5) (i32.const 1)))
                (local.set $ep_ctl_rc
                    (call $ep_ctl (local.get $epfd) (i32.const 1) (local.get $fd) (i32.const 1))
                )
                (i32.store (i32.const 1000) (i32.const 8))
                (local.set $wait_rc
                    (call $ep_wait (local.get $epfd) (i32.const 1004) (i32.const 1000) (i32.const 0))
                )
                (i32.store (i32.const 2000) (i32.const 64))
                (local.set $kind_rc
                    (call $fd_ctl (local.get $fd) (i32.const 3) (i32.const 2004) (i32.const 2000))
                )
                (local.set $close_rc (call $ep_close (local.get $epfd)))
                (if
                    (i32.and
                        (i32.and
                            (i32.and
                                (i32.eqz (local.get $ep_ctl_rc))
                                (i32.eq (local.get $wait_rc) (i32.const 1))
                            )
                            (i32.and
                                (i32.eq (i32.load (i32.const 1004)) (local.get $fd))
                                (i32.ne
                                    (i32.and (i32.load (i32.const 1008)) (i32.const 1))
                                    (i32.const 0)
                                )
                            )
                        )
                        (i32.and
                            (i32.and
                                (i32.eq (i32.load (i32.const 2000)) (local.get $kind_rc))
                                (i32.eq (i32.load (i32.const 2013)) (i32.const 0x72657355))
                            )
                            (i32.eqz (local.get $close_rc))
                        )
                    )
                    (then
                        (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                        drop
                    )
                )
            )
        )"#,
        message = message,
        message_len = message.len(),
    );

    ExecutionUserStreamHub::get_or_create(execution.execution_id()).mark_connected(5);
    let rc = ws_push_frame(execution.execution_id(), frame);
    assert_eq!(rc, 0, "ready frame should make epoll observe EPOLLIN");
    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}

#[tokio::test]
async fn test_hostcall_contract_cchat_write_json_msg_invalid_json_errno() {
    let runtime = WasmRuntime::new(&rt_cfg()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-cchat-invalid-json");
    let message = "phase5-cchat-invalid-json-ok";
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (type $create_t (func (result i32)))
            (type $write_json_t (func (param i32 i32 i32 i32 i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (import "spear" "cchat_create" (func $cchat_create (type $create_t)))
            (import "spear" "cchat_write_json_msg" (func $cchat_write_json_msg (type $write_json_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message}")
            (data (i32.const 128) "user")
            (data (i32.const 160) "{{bad json")
            (func (export "main")
                (local $fd i32)
                (local $rc i32)
                (local.set $fd (call $cchat_create))
                (local.set $rc
                    (call $cchat_write_json_msg
                        (local.get $fd)
                        (i32.const 128)
                        (i32.const 4)
                        (i32.const 160)
                        (i32.const 9)
                    )
                )
                (if
                    (i32.eq (local.get $rc) (i32.const -5))
                    (then
                        (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                        drop
                    )
                )
            )
        )"#,
        message = message,
        message_len = message.len(),
    );

    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}

#[tokio::test]
async fn test_hostcall_contract_cchat_recv_buffer_too_small_errno() {
    let runtime = WasmRuntime::new(&rt_cfg_with_stub_backend()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-cchat-recv-small-buffer");
    let message = "phase5-cchat-recv-small-buffer-ok";
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (type $create_t (func (result i32)))
            (type $write_msg_t (func (param i32 i32 i32 i32 i32) (result i32)))
            (type $send_t (func (param i32 i32) (result i32)))
            (type $recv_t (func (param i32 i32 i32) (result i32)))
            (type $close_t (func (param i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (import "spear" "cchat_create" (func $cchat_create (type $create_t)))
            (import "spear" "cchat_write_msg" (func $cchat_write_msg (type $write_msg_t)))
            (import "spear" "cchat_send" (func $cchat_send (type $send_t)))
            (import "spear" "cchat_recv" (func $cchat_recv (type $recv_t)))
            (import "spear" "cchat_close" (func $cchat_close (type $close_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message}")
            (data (i32.const 128) "user")
            (data (i32.const 160) "sum 7 35")
            (func (export "main")
                (local $fd i32)
                (local $resp_fd i32)
                (local $recv_rc i32)
                (local.set $fd (call $cchat_create))
                (call $cchat_write_msg
                    (local.get $fd)
                    (i32.const 128)
                    (i32.const 4)
                    (i32.const 160)
                    (i32.const 8)
                )
                drop
                (local.set $resp_fd (call $cchat_send (local.get $fd) (i32.const 0)))
                (i32.store (i32.const 508) (i32.const 8))
                (local.set $recv_rc (call $cchat_recv (local.get $resp_fd) (i32.const 512) (i32.const 508)))
                (local.get $fd)
                call $cchat_close
                drop
                (if
                    (i32.and
                        (i32.eq (local.get $recv_rc) (i32.const -28))
                        (i32.gt_s (i32.load (i32.const 508)) (i32.const 8))
                    )
                    (then
                        (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                        drop
                    )
                )
            )
        )"#,
        message = message,
        message_len = message.len(),
    );

    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}

#[tokio::test]
async fn test_hostcall_contract_cchat_send_recv_roundtrip() {
    let runtime = WasmRuntime::new(&rt_cfg_with_stub_backend()).expect("runtime");
    let execution = ExecutionContractGuard::new("phase5-cchat-send-recv");
    let message = "phase5-cchat-send-recv-ok";
    let role = "user";
    let prompt = "sum 7 35";
    let wat = format!(
        r#"(module
            (type $log_t (func (param i32 i32 i32) (result i32)))
            (type $write_msg_t (func (param i32 i32 i32 i32 i32) (result i32)))
            (type $send_t (func (param i32 i32) (result i32)))
            (type $recv_t (func (param i32 i32 i32) (result i32)))
            (type $close_t (func (param i32) (result i32)))
            (import "spear" "log" (func $log (type $log_t)))
            (import "spear" "cchat_create" (func $cchat_create (result i32)))
            (import "spear" "cchat_write_msg" (func $cchat_write_msg (type $write_msg_t)))
            (import "spear" "cchat_send" (func $cchat_send (type $send_t)))
            (import "spear" "cchat_recv" (func $cchat_recv (type $recv_t)))
            (import "spear" "cchat_close" (func $cchat_close (type $close_t)))
            (memory (export "memory") 1)
            (data (i32.const 0) "{message_data}")
            (data (i32.const 128) "{role_data}")
            (data (i32.const 256) "{prompt_data}")
            (func (export "main")
                (local $fd i32)
                (local $resp_fd i32)
                (local $recv_rc i32)
                (local.set $fd (call $cchat_create))
                (call $cchat_write_msg
                    (local.get $fd)
                    (i32.const 128)
                    (i32.const {role_len})
                    (i32.const 256)
                    (i32.const {prompt_len})
                )
                drop
                (local.set $resp_fd (call $cchat_send (local.get $fd) (i32.const 0)))
                (i32.store (i32.const 1900) (i32.const 512))
                (local.set $recv_rc (call $cchat_recv (local.get $resp_fd) (i32.const 1536) (i32.const 1900)))
                (local.get $fd)
                call $cchat_close
                drop
                (if
                    (i32.and
                        (i32.gt_s (local.get $recv_rc) (i32.const 0))
                        (i32.eq (i32.load8_u (i32.const 1536)) (i32.const 123))
                    )
                    (then
                        (call $log (i32.const 2) (i32.const 0) (i32.const {message_len}))
                        drop
                    )
                )
            )
        )"#,
        message_data = wat_data_bytes(message.as_bytes()),
        message_len = message.len(),
        role_data = wat_data_bytes(role.as_bytes()),
        role_len = role.len(),
        prompt_data = wat_data_bytes(prompt.as_bytes()),
        prompt_len = prompt.len(),
    );

    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .expect("contract execution should succeed");
    assert_contract_log_contains(execution.execution_id(), message);
}
