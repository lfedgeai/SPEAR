# WASM Runtime Usage

## Overview
The Spearlet WASM runtime requires a valid WASM binary at instance creation. If the module bytes are invalid (e.g. missing the WASM magic header), the runtime returns `InvalidConfiguration` and refuses to create the instance.

For the dual-backend evolution plan covering `WasmEdge`, `Wasmi`, compile-time backend selection, and the later coroutine / budget-driven execution model, see:

- [wasm-dual-engine-runtime-design-en.md](./wasm-dual-engine-runtime-design-en.md)
- [wasm-dual-engine-runtime-roadmap-en.md](./wasm-dual-engine-runtime-roadmap-en.md)

## Lifecycle Notes
- `create_instance`: downloads module bytes, validates the WASM magic header, loads the module, and creates the instance handle
- `start_instance`: moves the instance into a serving state; when built with `wasmedge`, starts the WASM worker, and when built with `wasmi`, no per-instance dedicated worker is started
- `stop_instance`: sends a Stop control request and waits for an ack to ensure the worker exits

## Backend Selection

- The WASM backend is selected at compile time:
  - `cargo build --features wasmedge`
  - `cargo build --no-default-features --features wasmi`
- Enabling both `wasmedge` and `wasmi` causes a compile error.
- Enabling neither backend also causes a compile error.

## Instantiation Requirements
- Instance configuration must resolve module bytes by downloading from `InstanceConfig.artifact.location` (derived from the task `executable.uri` during artifact/task materialization).
- Module bytes must start with the WASM magic number `00 61 73 6d` (`\0asm`).
- Empty or invalid content causes `create_instance` to fail.

## Task Registration Integration
- Provide executable descriptor in task registration:
```json
{
  "name": "hello-wasm",
  "priority": "normal",
  "endpoint": "",
  "version": "1.0.0",
  "capabilities": ["wasm"],
  "metadata": {},
  "config": {},
  "executable": {
    "type": "wasm",
    "reference": {
      "kind": "object",
      "object_key": "<object_key>"
    },
    "name": "hello.wasm",
    "args": [],
    "env": {}
  }
}
```
- The runtime downloads content from the artifact `location` during `create_instance`, validates the WASM magic header before loading, and then creates the WASM instance handle.
- When built with the `wasmedge` feature enabled, `start_instance` starts a WASM worker that receives and executes subsequent invocation requests.

## Current `wasmi` Scope

- The `wasmi` backend now has a minimal viable execution path and does not require a per-instance blocking worker thread.
- The `wasmi` backend now includes an internal runtime-managed budget / fuel loop:
  - `fuel_limit` acts as the total fuel budget for one execution
  - the default `WasmConfig` now sets `fuel_limit: 0`, so long-running tasks are not capped by a finite total fuel budget unless a deployment explicitly opts back in
  - `fuel_limit: 0` means the execution has no total fuel ceiling; slice scheduling, timeout checks, and the resumable step safety cap still remain in effect
  - `max_resume_steps: 0` now means the resumable slice count is unlimited, and this is also the default because long-running tasks are expected to stay resumable by default
  - task-level `execution_timeout_ms` now also defaults to `0`, so Wasmi only installs a deadline when the caller explicitly passes a non-zero `timeout_ms`
  - the runtime advances execution in fuel slices and resumes after `OutOfFuel`
  - timeout checks happen at slice boundaries, so long pure-guest computation gains finer-grained scheduling points
- When fuel metering is enabled, the runtime now builds the Wasmi engine with `CompilationMode::Eager` so lazy translation fuel is paid before execution slices begin; this avoids resumable executions failing early due to translation-specific `required_fuel` spikes on first use.
- `wasmi` currently supports only zero-argument exported functions with return types:
  - `()`
  - `i32`
  - `i64`
- The currently supported `spear` import subset for `wasmi` is:
  - `time_now_ms`
  - `wall_time_s`
  - `random_i64`
  - `random_bytes`
  - `log`
  - `sleep_ms`
  - `user_stream_open`
  - `user_stream_read`
  - `user_stream_write`
  - `user_stream_close`
  - `user_stream_ctl_open`
  - `user_stream_ctl_read`
  - `spear_epoll_create`
  - `spear_epoll_ctl`
  - `spear_epoll_wait`
  - `spear_epoll_close`
  - `spear_fd_ctl`
  - `rtasr_create`
  - `rtasr_ctl`
  - `rtasr_write`
  - `rtasr_read`
  - `rtasr_close`
  - `mic_create`
  - `mic_ctl`
  - `mic_read`
  - `mic_close`
  - `cchat_create`
  - `cchat_write_msg`
  - `cchat_write_json_msg`
  - `cchat_write_fn`
  - `cchat_ctl`
  - `cchat_send`
  - `cchat_recv`
  - `cchat_close`
- If a module declares other `spear` imports, or any non-`spear` imports that the runtime does not currently allow, instance creation fails during ABI preflight.
- `wasmedge` and `wasmi` now both wire a minimal WASI preview1 surface and gate it through `wasm.execution.enable_wasi`, `wasi_allowed_dirs`, and `wasi_env_vars`.
- WasmEdge resolves each allowed host directory to its canonical path while preserving the configured guest name. For example, macOS `/tmp` remains `/tmp` inside the guest but binds to `/private/tmp` on the host. Existing WasmEdge `guest:host` mappings are also preserved; plain directory paths remain the portable configuration for both engines.
- Missing directories, files, dangling links and paths that cannot be represented by WasmEdge's mapping format produce configuration errors during preflight or worker startup. The runtime also verifies that native preopen handles were created; native module creation alone does not prove successful directory binding. No directory is created automatically, and ProjectFS is unaffected.
- `wasmi` additionally supports `wasm.execution.wasi_stdio_mode`, with the following modes:
  - `inherit`: inherit the host process `stdout/stderr`
  - `capture`: feed WASI `fd_write` output back into the existing wasm log / archive pipeline
  - `discard`: drop guest `stdout/stderr`
- The `wasmi` build now keeps `wasi-common` on its sync-only surface, so the `wasmi` test/build path no longer pulls `wasmtime` into the dependency graph just for stdio capture helpers.
- The current `wasmi` WASI support intentionally starts with minimal preview1 wiring and shared runtime configuration; finer-grained argv/stdio policy can be extended later without changing the outer runtime contract.
- `wasmi` still does not expose its internal `yield` / `resume` states to the upper scheduler.
- `wasmi` now supports the `AUTO_TOOL_CALL` path of `cchat_send`, but the guest must export its function table as `__indirect_function_table` or `table` so the runtime can resolve callbacks by `fn_offset`.
- `cchat_write_fn` on `wasmi` now not only registers tool metadata, but can also participate in the shared automatic tool loop for real guest-tool callbacks.

## Current Code Boundaries

- Shared orchestration still lives in:
  - `src/spearlet/execution/runtime/wasm.rs`
- The shared ABI semantics layer now lives in:
  - `src/spearlet/execution/runtime/wasm/shared_host_abi.rs`
- The shared host ABI surface and common precheck rules now live in:
  - `src/spearlet/execution/runtime/wasm/host_abi_surface.rs`
- The shared public hostcall registry and alignment policy now live in:
  - `src/spearlet/execution/runtime/wasm/hostcall_registry.rs`
- The `wasmedge` backend now lives in:
  - `src/spearlet/execution/runtime/wasm/backends/wasmedge.rs`
- The `wasmedge`-specific hostcall/binding implementation now lives in:
  - `src/spearlet/execution/runtime/wasm/backends/wasmedge_hostcalls_impl.rs`
- The `wasmi` backend now lives in:
  - `src/spearlet/execution/runtime/wasm/backends/wasmi.rs`
- The current module-boundary rule is:
  - `wasm.rs` owns shared data structures, `Runtime` trait wiring, and instance lifecycle orchestration
  - `wasm/backends/mod.rs` owns the unified facade dispatch for the compile-time selected backend, so backend-level `cfg` usage stays out of the main `wasm.rs` execution path as much as possible
  - `shared_host_abi.rs` owns shared hostcall semantics, termination message formatting, and guest memory abstraction
- `hostcall_registry.rs` owns the single source of truth for public `spear` hostcalls and backend parity contracts such as `BothRequired`, `WasmiOnly`, and `WasmEdgeOnly`
  - `host_abi_surface.rs` owns the shared `spear` import surface, WASI gate rules, and common precheck wording derived from the registry
  - backend modules own execution models, engine-specific wiring, and any remaining engine-level preflight details
  - `wasmedge_hostcalls_impl.rs` now lives directly beside the WasmEdge backend instead of keeping an extra pure-forwarding wrapper
  - `wasmedge_hostcalls_impl.rs` is the actual WasmEdge binding implementation file; it represents WasmEdge-specific binding details rather than a generic wasm hostcall semantics layer
  - Backend-specific tests should also stay close to backend code, for example `wasm/backends/tests_wasmedge.rs` and `wasm/backends/tests_wasmi.rs`, instead of pushing large backend suites back into `wasm.rs`

## Currently Shared ABI Semantics

- `wasmedge` and `wasmi` now share the hostcall semantics for:
  - `time_now_ms`
  - `wall_time_s`
  - `random_i64`
  - `random_bytes`
  - `sleep_ms`
  - `log`
  - `user_stream_read`
  - `user_stream_write`
  - `user_stream_ctl_read`
  - `spear_epoll_wait`
  - `spear_fd_ctl`
  - `rtasr_ctl`
  - `rtasr_write`
  - `rtasr_read`
  - `mic_ctl`
  - `mic_read`
  - `cchat_write_msg`
  - `cchat_write_json_msg`
  - `cchat_write_fn`
  - `cchat_ctl`
  - `cchat_send` (including the shared auto-tool arena orchestration)
  - `cchat_recv`
- The shared layer also provides:
  - a guest-memory read abstraction
  - guest-memory write helpers and the common `out_ptr/out_len_ptr` return contract
  - guest string / JSON decode helpers
  - termination-request message formatting
- `cchat` host orchestration and the arena bridge now live in the shared layer; message write entrypoints such as `cchat_write_msg` and `cchat_write_json_msg` also reuse the shared memory bridge, while each backend still keeps its own guest callback / function-table invocation bridge.
- The guest-memory bridge for `spear_epoll_wait` and `spear_fd_ctl` now also lives in the shared layer; `spear_epoll_create/ctl/close` remain thin backend wiring.
- The guest-memory bridge for `rtasr_ctl/read/write` and `mic_ctl/read` now also lives in the shared layer; `create/close` remain thin backend wiring.
- The host-side `rtasr` connection flow is also starting to converge around an explicit transport plan: the runtime first resolves a connect spec, then passes the provider websocket plan to the execution layer; the `Connected` state now flips only after the real websocket handshake succeeds instead of being set eagerly when background tasks start.
- The `rtasr` readiness / `poll_mask` calculation is also starting to converge around a single source of truth, so the websocket execution layer no longer needs to duplicate the `IN/OUT/ERR/HUP` rules in multiple places.
- Each backend still declares the hostcalls it actually wires, and tests now verify that those backend-local declarations stay aligned with the `BothRequired` surface in `hostcall_registry.rs`; if one backend implements a public hostcall and the other does not, the parity test fails immediately.
- The `wasmi` backend now also uses a lightweight `register_wasmi_hostcall!` macro to unify the `func_wrap + error mapping` boilerplate, so hostcall names stay closer to their actual registration points without introducing a heavy metaprogramming layer.
- The `wasmedge` backend now also uses a lightweight `register_wasmedge_hostcall!` macro to unify the `with_func + error mapping` boilerplate, reducing repeated import-builder noise while still preserving backend-local differences such as `guarded!`.
- Both backends now also derive their parity-test registration names from the same backend-local hostcall list that drives the actual registration path, instead of keeping a second hand-maintained constant just for tests.
- The parity test now derives the expected hostcall surface for the current backend from `hostcall_registry.rs` support policies and reports failures with explicit policy labels such as `both_required`, `wasmi_only`, and `wasmedge_only`.
- The main host API path now resolves `execution_id` entirely from explicit host execution scope: `wasmi` binds it directly on the execution-local `DefaultHostApi`, while `wasmedge` updates a shared per-invoke scope on its long-lived import object and lets a scope guard clear it automatically after each invoke so execution context never leaks across requests.
- If repository integration tests or other backend-specialized callers need to build WasmEdge host bindings with explicit scope directly, the entry point now converges on `runtime::wasm::wasmedge::WasmEdgeHostBindings`: it bundles the import object and shared execution scope into one object instead of exposing another `build_*_with_*` variant.
- Wasmi's internal fuel driver is now split into two helpers: one that starts the first resumable quantum and one that resumes a single stored quantum. The external behavior still runs synchronously within one execution today, but the continuation scaffold now exposes the seam needed for a future cooperative scheduler.
- Wasmi execution now also opts into eager compilation whenever fuel metering is enabled, aligning the runtime with Wasmi's own recommendation for deterministic resumable fuel accounting instead of charging first-use lazy translation work to the active execution slice.
- When `fuel_limit` is configured as `0`, Wasmi now treats the total fuel budget as unlimited instead of forcing an immediate one-fuel fallback budget; runtime metrics expose this as `fuel_remaining: null` plus `fuel_budget_unlimited: true`.
- `max_resume_steps` is now part of `security_config`; `0` keeps it unlimited, while any positive value restores a finite resumable-slice cap for deployments that still want that guardrail.
- More complex streaming state machines, websocket/device interactions, and similar logic still live in the dedicated host API modules.

## Testing
- `make test` now explicitly reuses the `test-wasmedge` and `test-wasmi` backend targets: when `FEATURES` is not explicitly provided, it runs the Rust portion of `test-wasmedge` first, then the Rust portion of `test-wasmi`, and only then executes one shared `web-admin` and `web-console` pass so frontend tests are not duplicated.
- When `FEATURES=...` is explicitly provided, `make test` now selects only the Rust test path for the current `WASM_BACKEND`; for example, `make test WASM_BACKEND=wasmi FEATURES=rocksdb` really exercises the `wasmi` feature combination instead of silently falling back to the default backend.
- The Wasm user-stream echo integration test now waits for the execution-local stream hub to become ready instead of relying on a fixed sleep, which removes scheduler-sensitive flakiness from the WasmEdge path.
- Phase 5 now also has a backend-neutral hostcall contract test suite under `backends/tests_hostcall_contracts.rs`; it runs the same guest modules through the real selected backend path and currently validates shared `log`, invalid-pointer errno, `user_stream_write`, `user_stream_read`, `buffer too small` errno propagation, `spear_epoll_wait` / `spear_fd_ctl` side effects, and `cchat` send/recv plus JSON/buffer error paths across both engines.
- The backend-neutral hostcall contract tests now disable unused WASI wiring and serialize/silence expected WasmEdge runtime stderr during negative-path assertions, so `make test` no longer prints misleading `Bind guest directory failed` or out-of-bounds noise for tests that are actually passing.

### Object Scheme

- Supported object forms:
  - `object://<host:port>/<object_key>`
  - `object://<object_key>` (runtime uses `SpearletConfig.sms_http_addr` for the HTTP gateway)
- The runtime constructs:
  - `"/api/v1/objects/<object_key>/content"`
- Download function:

```rust
pub async fn fetch_sms_artifact(sms_http_addr: &str, path: &str) -> ExecutionResult<Vec<u8>>
```

* Configuration is injected at runtime initialization: FunctionService passes the full `SpearletConfig` into each `Runtime` via `RuntimeConfig.spearlet_config`; `sms_http_addr` provides the HTTP gateway address for downloads.

## Error Behavior
- Invalid WASM bytes: instance creation fails at validation stage to avoid late execution errors.
- Download/validation failures: detailed error recorded, returning `RuntimeError` or `InvalidConfiguration`.

## Best Practices
- Produce valid WASM during build:
  - C: `zig cc -target wasm32-wasi`
  - Rust: `cargo build --release --target wasm32-wasip1`
- When uploading via SMS file service, provide `checksum_sha256` if possible.
- In integration tests, explicitly provide valid module bytes to verify entry selection and execution.

## User Stream (WebSocket <-> WASM)

Spearlet supports a bidirectional streaming bridge from external clients to a WASM instance using a fd/epoll model.

- WebSocket endpoint: `GET /api/v1/executions/{execution_id}/streams/ws`
- This endpoint is now reserved for SMS-to-spearlet internal bridging; the public Console entrypoint is `GET /e/{endpoint}/ws`
- Payload: SSF v1 binary frames (`SPST` magic). See [wasm-user-stream-bridge-en.md](./api/spear-hostcall/wasm-user-stream-bridge-en.md)

### WASM hostcalls

- `user_stream_open(stream_id: i32, direction: i32) -> i32`
- `user_stream_read(fd: i32, out_ptr: i32, out_len_ptr: i32) -> i32`
- `user_stream_write(fd: i32, buf_ptr: i32, buf_len: i32) -> i32`
- `user_stream_close(fd: i32) -> i32`
- `user_stream_ctl_open() -> i32`
- `user_stream_ctl_read(fd: i32, out_ptr: i32, out_len_ptr: i32) -> i32`

Direction values:

- `1`: inbound (client -> guest)
- `2`: outbound (guest -> client)
- `3`: bidirectional

Recommended pattern:

- Use `spear_epoll_create/spear_epoll_ctl/spear_epoll_wait` to wait on `EPOLLIN/EPOLLOUT`.
- Treat `-EAGAIN` as backpressure and retry when epoll indicates readiness.
- Keep `EPOLLOUT` interest demand-driven: subscribe to writable events only while outbound data is pending, then switch back to `EPOLLIN|EPOLLERR|EPOLLHUP` after the queue drains so `epoll_wait` can actually block instead of busy-looping on always-writable streams.
- The Rust user-stream samples now all follow this pattern for their text-output path so chat completion, live caption, and voice chat no longer keep `EPOLLOUT` subscribed after the outbound queue drains.

Stream discovery pattern:

- Create a control fd via `user_stream_ctl_open()` and register it to epoll with `EPOLLIN`.
- When it becomes readable, call `user_stream_ctl_read()` to fetch a fixed 8-byte event:
  - `u32 stream_id` (little-endian)
  - `u32 kind` (little-endian), currently:
    - `1`: stream connected
    - `2`: session closed
- After receiving `stream_id`, call `user_stream_open(stream_id, direction)` to bind a data fd for that stream.
- Close the control fd with `user_stream_close(fd)` when done.
- The spearlet-side WebSocket bridge now also gives the execution thread a short grace period to create its execution-local stream hub before treating the first inbound frame as `ENOTCONN`, reducing startup races where Console connects immediately after an instance starts.
