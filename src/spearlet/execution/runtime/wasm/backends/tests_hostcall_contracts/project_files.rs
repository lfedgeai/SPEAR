//! Exercise all file imports through the selected real engine / 通过所选真实引擎验证全部文件 imports
use super::{rt_cfg, run_contract_module, ExecutionContractGuard, WasmRuntime};
use crate::sms::project_fs::test_support::Fixture;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_files_wasm_abi_reads_and_preserves_cursor_on_guest_fault() {
    let (_fixture, config, server) = Fixture::runtime().await;
    let mut runtime_config = rt_cfg();
    runtime_config.spearlet_config = Some(config);
    let runtime = WasmRuntime::new(&runtime_config).unwrap();
    let execution = ExecutionContractGuard::new("project-files-abi");
    let wat = r#"(module
      (import "spear" "log" (func $log (param i32 i32 i32) (result i32)))
      (import "spear" "fs_list" (func $list (param i32 i32 i32 i32 i32 i32 i32) (result i32)))
      (import "spear" "fs_stat" (func $stat (param i32 i32 i32 i32) (result i32)))
      (import "spear" "fs_open" (func $open (param i32 i32 i32) (result i32)))
      (import "spear" "fs_read" (func $read (param i32 i32 i32) (result i32)))
      (import "spear" "fs_pread" (func $pread (param i32 i32 i32 i64) (result i32)))
      (import "spear" "fs_seek" (func $seek (param i32 i64 i32) (result i64)))
      (import "spear" "fs_close" (func $close (param i32) (result i32)))
      (global $step (mut i32) (i32.const 0))
      (memory (export "memory") 1)
      (data (i32.const 128) "/input.bin")
      (data (i32.const 160) "/")
      (func (export "main") (local $fd i32)
        (if (i32.ne (call $open (i32.const 128) (i32.const 10) (i32.const 1)) (i32.const -30)) (then unreachable))
        (local.set $fd (call $open (i32.const 128) (i32.const 10) (i32.const 0)))
        (if (i32.lt_s (local.get $fd) (i32.const 0)) (then unreachable))
        ;; Failed guest copy must not advance the file position / guest 复制失败不得推进文件位置
        (if (i32.ne (call $read (local.get $fd) (i32.const 65535) (i32.const 2)) (i32.const -14)) (then unreachable))
        (if (i32.ne (call $read (local.get $fd) (i32.const 1024) (i32.const 2)) (i32.const 2)) (then unreachable))
        (if (i32.ne (i32.load16_u (i32.const 1024)) (i32.const 97)) (then unreachable))
        (if (i32.ne (call $pread (local.get $fd) (i32.const 1024) (i32.const 1) (i64.const 5)) (i32.const 1)) (then unreachable))
        (if (i32.ne (i32.load8_u (i32.const 1024)) (i32.const 122)) (then unreachable))
        (if (i64.ne (call $seek (local.get $fd) (i64.const 0) (i32.const 1)) (i64.const 2)) (then unreachable))
        (if (i64.ne (call $seek (local.get $fd) (i64.const 0) (i32.const 2)) (i64.const 6)) (then unreachable))
        (if (i32.ne (call $read (local.get $fd) (i32.const 1024) (i32.const 10)) (i32.const 0)) (then unreachable))
        (i32.store (i32.const 1000) (i32.const 0))
        (if (i32.ne (call $stat (i32.const 128) (i32.const 10) (i32.const 2048) (i32.const 1000)) (i32.const -28)) (then unreachable))
        (i32.store (i32.const 1000) (i32.const 4096))
        (if (i32.lt_s (call $stat (i32.const 128) (i32.const 10) (i32.const 2048) (i32.const 1000)) (i32.const 0)) (then unreachable))
        (if (i32.ne (i32.load8_u (i32.const 2048)) (i32.const 123)) (then unreachable))
        (i32.store (i32.const 1000) (i32.const 4096))
        (if (i32.lt_s (call $list (i32.const 160) (i32.const 1) (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 2048) (i32.const 1000)) (i32.const 0)) (then unreachable))
        (if (i32.ne (call $close (local.get $fd)) (i32.const 0)) (then unreachable))
        (if (i32.ne (call $read (local.get $fd) (i32.const 1024) (i32.const 1)) (i32.const -9)) (then unreachable))
      ))"#;
    // Report the failing assertion index from inside the VM / 从 VM 内报告失败断言序号。
    let wat = wat.replace("(if ", "(global.set $step (i32.add (global.get $step) (i32.const 1))) (if ")
        .replace("(then unreachable)", "(then (i32.store8 (i32.const 64) (i32.add (global.get $step) (i32.const 64))) (drop (call $log (i32.const 2) (i32.const 64) (i32.const 1))) unreachable)");
    let result = run_contract_module(&runtime, execution.execution_id(), &wat).await;
    assert!(
        result.is_ok(),
        "{result:?}; assertion A=1: {:?}",
        super::get_wasm_logs_by_execution(execution.execution_id(), None, 16)
    );
    server.abort();
}

/// Run identical write imports on both engines, including return and trap cleanup.
/// 两个引擎运行同一组写 imports，同时覆盖正常返回与 trap 清理。
async fn write_contract(trap: bool) {
    let (fixture, config, server) = Fixture::runtime().await;
    fixture
        .fs
        .settings(&fixture.admin, Some(true))
        .await
        .unwrap();
    let mut runtime_config = rt_cfg();
    runtime_config.spearlet_config = Some(config);
    let runtime = WasmRuntime::new(&runtime_config).unwrap();
    let execution = ExecutionContractGuard::new(if trap {
        "project-fs-write-trap"
    } else {
        "project-fs-write-return"
    });
    // Keep the full write contract in the lane with a real upload fixture.
    // 具有真实上传夹具的通道保留完整写入契约。
    #[cfg(feature = "sms-rustfs")]
    let wat = r#"(module
      (import "spear" "fs_open" (func $open (param i32 i32 i32) (result i32)))
      (import "spear" "fs_write" (func $write (param i32 i32 i32) (result i32)))
      (import "spear" "fs_close" (func $close (param i32) (result i32)))
      (import "spear" "fs_abort" (func $abort (param i32) (result i32)))
      (import "spear" "fs_mkdir" (func $mkdir (param i32 i32) (result i32)))
      (import "spear" "fs_remove" (func $remove (param i32 i32) (result i32)))
      (import "spear" "fs_move" (func $move (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 100) "/made")
      (data (i32.const 120) "/made/out")
      (data (i32.const 140) "/kept")
      (data (i32.const 160) "/never")
      (data (i32.const 180) "/aborted")
      (data (i32.const 200) "\00\ff\0a!")
      (data (i32.const 220) "/done")
      (func (export "main") (local $fd i32)
        (if (call $mkdir (i32.const 100) (i32.const 5)) (then unreachable))
        (local.set $fd (call $open (i32.const 120) (i32.const 9) (i32.const 1)))
        (if (i32.lt_s (local.get $fd) (i32.const 0)) (then unreachable))
        (if (i32.ne (call $write (local.get $fd) (i32.const 65535) (i32.const 3)) (i32.const -14)) (then unreachable))
        (if (i32.ne (call $write (local.get $fd) (i32.const 200) (i32.const 3)) (i32.const 3)) (then unreachable))
        (if (call $close (local.get $fd)) (then unreachable))
        (if (call $move (i32.const 120) (i32.const 9) (i32.const 140) (i32.const 5)) (then unreachable))
        (if (call $remove (i32.const 100) (i32.const 5)) (then unreachable))
        (local.set $fd (call $open (i32.const 140) (i32.const 5) (i32.const 3)))
        (if (i32.ne (call $write (local.get $fd) (i32.const 203) (i32.const 1)) (i32.const 1)) (then unreachable))
        (if (call $close (local.get $fd)) (then unreachable))
        (local.set $fd (call $open (i32.const 180) (i32.const 8) (i32.const 1)))
        (if (i32.ne (call $write (local.get $fd) (i32.const 200) (i32.const 3)) (i32.const 3)) (then unreachable))
        (if (call $abort (local.get $fd)) (then unreachable))
        (local.set $fd (call $open (i32.const 160) (i32.const 6) (i32.const 1)))
        (if (i32.ne (call $write (local.get $fd) (i32.const 200) (i32.const 3)) (i32.const 3)) (then unreachable))
        (if (call $mkdir (i32.const 220) (i32.const 5)) (then unreachable))
        ;; END / 结束
      ))"#;
    // Without sms-rustfs, Begin is FailedPrecondition and the existing ABI maps it to EIO.
    // 未启用 sms-rustfs 时 Begin 返回 FailedPrecondition，既有 ABI 映射为 EIO。
    #[cfg(not(feature = "sms-rustfs"))]
    let wat = r#"(module
      (import "spear" "fs_open" (func $open (param i32 i32 i32) (result i32)))
      (import "spear" "fs_read" (func $read (param i32 i32 i32) (result i32)))
      (import "spear" "fs_abort" (func $abort (param i32) (result i32)))
      (import "spear" "fs_mkdir" (func $mkdir (param i32 i32) (result i32)))
      (import "spear" "fs_remove" (func $remove (param i32 i32) (result i32)))
      (import "spear" "fs_move" (func $move (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 100) "/made")
      (data (i32.const 120) "/input.bin")
      (data (i32.const 140) "/kept")
      (data (i32.const 160) "/never")
      (data (i32.const 220) "/done")
      (func (export "main") (local $fd i32)
        (if (i32.ne (call $open (i32.const 160) (i32.const 6) (i32.const 1)) (i32.const -5)) (then unreachable))
        (if (i32.ne (call $open (i32.const 120) (i32.const 10) (i32.const 2)) (i32.const -5)) (then unreachable))
        (if (i32.ne (call $open (i32.const 120) (i32.const 10) (i32.const 3)) (i32.const -5)) (then unreachable))
        (if (call $mkdir (i32.const 100) (i32.const 5)) (then unreachable))
        (if (call $move (i32.const 100) (i32.const 5) (i32.const 140) (i32.const 5)) (then unreachable))
        (if (call $remove (i32.const 140) (i32.const 5)) (then unreachable))
        (local.set $fd (call $open (i32.const 120) (i32.const 10) (i32.const 0)))
        (if (i32.lt_s (local.get $fd) (i32.const 0)) (then unreachable))
        (if (i32.ne (call $read (local.get $fd) (i32.const 1024) (i32.const 6)) (i32.const 6)) (then unreachable))
        (if (i32.ne (i32.load (i32.const 1024)) (i32.const 0x0a620061)) (then unreachable))
        (if (i32.ne (i32.load16_u (i32.const 1028)) (i32.const 0x7aff)) (then unreachable))
        (if (call $abort (local.get $fd)) (then unreachable))
        ;; Leave one read open for execution cleanup / 留一个读句柄验证 execution 清理
        (local.set $fd (call $open (i32.const 120) (i32.const 10) (i32.const 0)))
        (if (i32.lt_s (local.get $fd) (i32.const 0)) (then unreachable))
        (if (call $mkdir (i32.const 220) (i32.const 5)) (then unreachable))
        ;; END / 结束
      ))"#;
    let wat = wat.replace(";; END / 结束", if trap { "unreachable" } else { "" });
    let result = run_contract_module(&runtime, execution.execution_id(), &wat).await;
    assert_eq!(result.is_err(), trap, "{result:?}");
    // The marker proves that an earlier assertion trap cannot satisfy the trap case.
    // 完成标记确保前序断言 trap 不会被误认为预期的末尾 trap。
    fixture.fs.stat(&fixture.admin, "/done").await.unwrap();
    fixture
        .fs
        .remove_entry(&fixture.admin, "/done")
        .await
        .unwrap();
    #[cfg(feature = "sms-rustfs")]
    {
        assert_eq!(fixture.bytes("/kept").await, [0, 255, 10, 33]);
        fixture
            .fs
            .remove_entry(&fixture.admin, "/kept")
            .await
            .unwrap();
    }
    assert_eq!(fixture.bytes("/input.bin").await, b"a\0b\n\xffz");
    for path in ["/never", "/aborted"] {
        assert_eq!(
            fixture
                .fs
                .stat(&fixture.admin, path)
                .await
                .unwrap_err()
                .code(),
            tonic::Code::NotFound
        );
    }
    fixture
        .fs
        .remove_entry(&fixture.admin, "/input.bin")
        .await
        .unwrap();
    assert!(fixture
        .fs
        .ensure_empty(&fixture.admin.project)
        .await
        .is_ok());
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_files_wasm_abi_writes_and_return_only_aborts_unclosed_files() {
    write_contract(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_files_wasm_abi_trap_only_aborts_unclosed_files() {
    write_contract(true).await;
}
