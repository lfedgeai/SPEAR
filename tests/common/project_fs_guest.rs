//! Small guests exercise the public file ABI; markers synchronize actual open sessions.
//! 小型 guest 验证公开文件 ABI；标记用于同步实际已打开的会话。
pub fn module(label: char) -> Vec<u8> {
    wat::parse_str(format!(r#"(module
      (import "spear" "fs_open" (func $open (param i32 i32 i32) (result i32)))
      (import "spear" "fs_write" (func $write (param i32 i32 i32) (result i32)))
      (import "spear" "fs_close" (func $close (param i32) (result i32)))
      (import "spear" "fs_mkdir" (func $mkdir (param i32 i32) (result i32)))
      (import "spear" "fs_stat" (func $stat (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 100) "/shared")
      (data (i32.const 120) "/never")
      (data (i32.const 140) "/ready-{label}")
      (data (i32.const 160) "/release")
      (data (i32.const 180) "/result-{label}")
      (data (i32.const 200) "\00\ff\0d\0a")
      (data (i32.const 210) "{label}")
      (func $check (param $actual i32) (param $expected i32)
        (if (i32.ne (local.get $actual) (local.get $expected)) (then unreachable)))
      (func $opened (param $path i32) (param $length i32) (param $mode i32) (result i32)
        (local $fd i32)
        (local.set $fd (call $open (local.get $path) (local.get $length) (local.get $mode)))
        (if (i32.lt_s (local.get $fd) (i32.const 0)) (then unreachable))
        (local.get $fd))
      (func (export "seed") (local $fd i32)
        (local.set $fd (call $opened (i32.const 100) (i32.const 7) (i32.const 1)))
        (call $check (call $write (local.get $fd) (i32.const 200) (i32.const 4)) (i32.const 4))
        (call $check (call $close (local.get $fd)) (i32.const 0))
        ;; Returning with an open descriptor must never publish it.
        ;; 带未关闭描述符返回时，绝不能发布其内容。
        (local.set $fd (call $opened (i32.const 120) (i32.const 6) (i32.const 1)))
        (call $check (call $write (local.get $fd) (i32.const 200) (i32.const 4)) (i32.const 4)))
      (func (export "race") (local $fd i32) (local $result i32) (local $attempts i32) (local $status i32)
        (local.set $fd (call $opened (i32.const 100) (i32.const 7) (i32.const 3)))
        (call $check (call $write (local.get $fd) (i32.const 210) (i32.const 1)) (i32.const 1))
        (call $check (call $mkdir (i32.const 140) (i32.const 8)) (i32.const 0))
        ;; Wait only after the append base has been read and buffered.
        ;; 仅在追加基础内容已读取并缓冲后等待放行。
        (block $ready (loop $wait
          (i32.store (i32.const 300) (i32.const 1024))
          ;; Stat returns a byte count, not a zero-only success code.
          ;; Stat 返回字节数，并非仅以零表示成功。
          (local.set $status (call $stat (i32.const 160) (i32.const 8) (i32.const 1024) (i32.const 300)))
          (br_if $ready (i32.ge_s (local.get $status) (i32.const 0)))
          (call $check (local.get $status) (i32.const {missing}))
          (local.set $attempts (i32.add (local.get $attempts) (i32.const 1)))
          (if (i32.gt_u (local.get $attempts) (i32.const 10000)) (then unreachable))
          (br $wait)))
        (local.set $result (call $close (local.get $fd)))
        (local.set $fd (call $opened (i32.const 180) (i32.const 9) (i32.const 1)))
        (i32.store (i32.const 320) (local.get $result))
        (call $check (call $write (local.get $fd) (i32.const 320) (i32.const 4)) (i32.const 4))
        (call $check (call $close (local.get $fd)) (i32.const 0)))
    )"#, missing = -libc::ENOENT)).unwrap()
}
