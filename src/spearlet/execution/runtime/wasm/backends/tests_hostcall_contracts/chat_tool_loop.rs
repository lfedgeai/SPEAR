//! Real guest indirect calls must survive the borrowed async orchestration on both engines.
//! 两种引擎上的真实 guest 间接调用必须在借用式异步编排中保持有效。

use super::*;

#[tokio::test]
async fn test_hostcall_contract_cchat_auto_tool_guest_callback() {
    let runtime = WasmRuntime::new(&rt_cfg_with_stub_backend()).unwrap();
    let execution = ExecutionContractGuard::new("chat-tool-guest");
    let tool = serde_json::json!({
        "type":"function", "function":{"name":"sum","parameters":{"type":"object"}}
    })
    .to_string();
    let arena_ptr = r#"{"key":"tool_arena_ptr","value":4096}"#;
    let arena_len = r#"{"key":"tool_arena_len","value":4096}"#;
    let wat = format!(
        r#"(module
        (import "spear" "log" (func $log (param i32 i32 i32) (result i32)))
        (import "spear" "cchat_create" (func $create (result i32)))
        (import "spear" "cchat_write_msg" (func $write (param i32 i32 i32 i32 i32) (result i32)))
        (import "spear" "cchat_write_fn" (func $tool (param i32 i32 i32 i32) (result i32)))
        (import "spear" "cchat_ctl" (func $ctl (param i32 i32 i32 i32) (result i32)))
        (import "spear" "cchat_send" (func $send (param i32 i32) (result i32)))
        (import "spear" "cchat_recv" (func $recv (param i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (table (export "__indirect_function_table") 1 funcref)
        (elem (i32.const 0) $sum)
        (global $called (mut i32) (i32.const 0))
        (data (i32.const 128) "user")
        (data (i32.const 256) "sum 7 35")
        (data (i32.const 512) "{tool_data}")
        (data (i32.const 1024) "{arena_ptr_data}")
        (data (i32.const 1536) "{arena_len_data}")
        (func $sum (param $args i32) (param $len i32) (param $out i32) (param $out_len i32) (result i32)
            (if (i32.ne (i32.load8_u (local.get $args)) (i32.const 123)) (then unreachable))
            (if (i32.le_s (local.get $len) (i32.const 0)) (then unreachable))
            (global.set $called (i32.add (global.get $called) (i32.const 1)))
            (i32.store16 (local.get $out) (i32.const 12852))
            (i32.store (local.get $out_len) (i32.const 2))
            (i32.const 0))
        (func (export "main") (local $fd i32) (local $response i32) (local $n i32)
            (local.set $fd (call $create))
            (if (call $write (local.get $fd) (i32.const 128) (i32.const 4) (i32.const 256) (i32.const 8)) (then unreachable))
            (if (call $tool (local.get $fd) (i32.const 0) (i32.const 512) (i32.const {tool_len})) (then unreachable))
            (i32.store (i32.const 1900) (i32.const {arena_ptr_len}))
            (if (call $ctl (local.get $fd) (i32.const 1) (i32.const 1024) (i32.const 1900)) (then unreachable))
            (i32.store (i32.const 1900) (i32.const {arena_len_len}))
            (if (call $ctl (local.get $fd) (i32.const 1) (i32.const 1536) (i32.const 1900)) (then unreachable))
            (local.set $response (call $send (local.get $fd) (i32.const 2)))
            (if (i32.ne (global.get $called) (i32.const 1)) (then unreachable))
            (i32.store (i32.const 1900) (i32.const 4096))
            (local.set $n (call $recv (local.get $response) (i32.const 12288) (i32.const 1900)))
            (if (i32.le_s (local.get $n) (i32.const 0)) (then unreachable))
            (drop (call $log (i32.const 2) (i32.const 12288) (local.get $n))))
        )
    "#,
        tool_data = wat_data_bytes(tool.as_bytes()),
        tool_len = tool.len(),
        arena_ptr_data = wat_data_bytes(arena_ptr.as_bytes()),
        arena_ptr_len = arena_ptr.len(),
        arena_len_data = wat_data_bytes(arena_len.as_bytes()),
        arena_len_len = arena_len.len(),
    );
    run_contract_module(&runtime, execution.execution_id(), &wat)
        .await
        .unwrap();
    assert_contract_log_contains(execution.execution_id(), "after tool");
}
