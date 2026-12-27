# WASM Dual-Engine Runtime Design (WasmEdge + Wasmi)

## Background

Today `RuntimeType::Wasm` exposes a single public runtime entry, but its implementation is effectively a "`WasmRuntime` + `wasmedge` worker thread" design:

- The external interface is stable: `RuntimeFactory` still creates one runtime for `RuntimeType::Wasm`.
- The internal implementation is coupled: module loading, host ABI, instance state, execution flow, and threading model are all concentrated in `src/spearlet/execution/runtime/wasm.rs`.
- The `wasmedge` path relies on a dedicated worker thread per instance because execution is currently synchronous and blocking there.
- The existing code already has reusable assets: a shared host API, termination registries, archive writer integration, and instance lifecycle events.

The new requirement is to add `wasmi` support without changing the external shape of the runtime, and to use `wasmi` as the foundation for future host-controlled execution slicing and Wasm coroutine scheduling.

## Goals

- Keep the external interface as stable as possible:
  - keep `RuntimeType::Wasm`
  - keep `RuntimeFactory -> WasmRuntime`
  - keep the main `Runtime` trait, `TaskInstance`, and `ExecutionContext` call chain
- Isolate engine-specific behavior inside `WasmRuntime` instead of leaking `wasmedge` / `wasmi` details into upper scheduling layers.
- Preserve the current dedicated worker-thread model for `wasmedge`.
- Allow `wasmi` to run without the dedicated per-instance blocking worker model and instead drive execution in host-controlled budgeted slices.
- Select the backend at compile time instead of runtime so the binary boundary stays explicit and predictable.
- Leave clean extension points for:
  - a future shared execution slicer
  - additional WASM backends
  - more complete export introspection, argument bridging, and resource controls

## Non-Goals

- This design does not change `RuntimeType`; it does not introduce `RuntimeType::Wasmi` or `RuntimeType::WasmEdge`.
- This design does not require implementing a full coroutine scheduler in one step.
- This design does not require shipping both `wasmedge` and `wasmi` in the same binary and switching between them at runtime.
- This design does not change the task registration format.

## Key Decisions

### 1. Keep a single public `WasmRuntime`

This is the most important compatibility constraint.

- `RuntimeFactory` still creates `WasmRuntime` from the `RuntimeType::Wasm` branch.
- `TaskExecutionManager`, `InstanceScheduler`, and `FunctionService` do not need to know whether the actual backend is `wasmedge` or `wasmi`.
- The backend is selected only inside `WasmRuntime::new()`.

This keeps the change localized to "internal WASM runtime refactoring + backend extension" instead of turning it into a global interface change.

### 2. Enable exactly one WASM backend at compile time

The recommended strategy is a strict compile-time single selection:

- keep `wasmi` as the default
- add a new `wasmi` feature
- fail compilation if both `wasmedge` and `wasmi` are enabled
- fail compilation if neither backend is enabled

Recommended form:

```toml
[features]
default = ["wasmi"]
wasmedge = ["dep:wasmedge-sdk", "dep:wasmedge-sys"]
wasmi = ["dep:wasmi"]
```

Then add explicit constraints in the WASM runtime module:

```rust
#[cfg(all(feature = "wasmedge", feature = "wasmi"))]
compile_error!("Enable only one WASM backend feature at a time");

#[cfg(not(any(feature = "wasmedge", feature = "wasmi")))]
compile_error!("Enable one WASM backend feature: `wasmedge` or `wasmi`");
```

Why this is preferable:

- It avoids shipping two engine dependency stacks in one binary.
- It avoids hidden precedence rules such as "if both are enabled, pick X".
- It keeps test, release, and operational matrices much easier to reason about.

## Recommended Module Layout

The current single-file `wasm.rs` should be split into a directory module with clear shared-vs-backend boundaries:

```text
src/spearlet/execution/runtime/wasm/
├── mod.rs
├── config.rs
├── instance.rs
├── engine.rs
├── abi/
│   ├── mod.rs
│   ├── hostcalls.rs
│   ├── memory.rs
│   └── bridge.rs
└── backends/
    ├── mod.rs
    ├── wasmedge.rs
    └── wasmi.rs
```

Recommended responsibilities:

- `mod.rs`
  - exposes `WasmRuntime`
  - owns shared orchestration
  - selects the backend at compile time
- `config.rs`
  - owns engine-neutral `WasmConfig`
  - keeps only fields consumed by shared logic
  - moves backend-specific tuning to dedicated sub-structures
- `instance.rs`
  - owns shared `WasmModuleHandle`
  - owns shared `WasmInstanceState`
  - owns shared `WasmExecutionStats`
  - owns shared runtime metrics structures
- `engine.rs`
  - defines the internal backend abstraction trait
  - defines shared execution result/state contracts
- `abi/*`
  - shares `SpearHostApi`
  - shares termination checks
  - shares archive/log integration
  - adapts different engine memory APIs and host function registration styles
- `backends/wasmedge.rs`
  - keeps the worker-thread model
  - encapsulates WasmEdge-specific startup and execution logic
- `backends/wasmi.rs`
  - encapsulates the Wasmi engine, store, linker, fuel/budget, and resumable execution

## Core Abstractions

### 1. Turn `WasmRuntime` into a facade

The new `WasmRuntime` should stop holding large amounts of engine-specific detail directly. It should hold:

- shared config
- module cache
- lifecycle sender
- archive writer
- one backend instance

Sketch:

```rust
pub struct WasmRuntime {
    config: WasmConfig,
    runtime_config: RuntimeConfig,
    module_cache: Arc<Mutex<HashMap<String, SharedModuleArtifact>>>,
    backend: Arc<dyn WasmBackend>,
    instance_lifecycle_sender: Arc<RwLock<Option<...>>>,
    archive_writer: Arc<RwLock<Option<Arc<dyn ExecutionArchiveWriter>>>>,
}
```

`WasmRuntime` should own:

- artifact download
- module cache
- shared configuration parsing
- integration with the `Runtime` trait
- unified logging, lifecycle, and error mapping

`WasmRuntime` should not own:

- VM-specific instance details
- engine-specific host function binding
- engine-specific execution-driving strategy

### 2. Introduce an internal `WasmBackend` trait

Recommended internal trait:

```rust
#[async_trait]
pub trait WasmBackend: Send + Sync {
    fn kind(&self) -> WasmBackendKind;

    async fn validate_module(&self, module: &SharedModuleArtifact) -> ExecutionResult<ModuleMetadata>;

    async fn create_instance(
        &self,
        instance_config: &InstanceConfig,
        module: Arc<SharedModuleArtifact>,
        shared: Arc<WasmSharedContext>,
    ) -> ExecutionResult<WasmBackendInstance>;

    async fn start_instance(
        &self,
        instance: &WasmBackendInstance,
    ) -> ExecutionResult<()>;

    async fn stop_instance(
        &self,
        instance: &WasmBackendInstance,
    ) -> ExecutionResult<()>;

    async fn execute(
        &self,
        instance: &WasmBackendInstance,
        request: WasmExecutionRequest,
    ) -> ExecutionResult<WasmExecutionOutput>;
}
```

Where:

- `SharedModuleArtifact` is the engine-neutral module bytes plus metadata.
- `ModuleMetadata` is shared export and entry information.
- `WasmBackendInstance` is the unified wrapper around an engine-specific handle.
- `WasmExecutionRequest` is the normalized execution input.
- `WasmExecutionOutput` is the normalized result plus stats and scheduling state.

## Recommended Data Boundaries

### 1. Shared module layer

Module loading should be shared as much as possible instead of duplicated in each backend:

- artifact download
- module byte validation
- module hash calculation
- cache key generation
- exported function introspection
- basic ABI preflight

This naturally fits a shared `SharedModuleArtifact`:

```rust
pub struct SharedModuleArtifact {
    pub module_id: String,
    pub bytes: Arc<[u8]>,
    pub hash: String,
    pub exported_functions: Vec<String>,
    pub default_entry: Option<String>,
}
```

The current `exported_functions = ["main", "_start"]` behavior is mock behavior and should later become real export introspection. That belongs in the shared module layer, not in each backend.

### 2. Backend instance layer

The actual object stored in `TaskInstance.runtime_handle` should become a unified wrapper:

```rust
pub struct WasmBackendInstance {
    pub backend_kind: WasmBackendKind,
    pub inner: WasmBackendInstanceInner,
    pub state: Arc<Mutex<WasmInstanceState>>,
    pub stats: Arc<Mutex<WasmExecutionStats>>,
}
```

Then `inner` is feature-gated:

- `WasmBackendInstanceInner::WasmEdge(...)`
- `WasmBackendInstanceInner::Wasmi(...)`

Upper layers still see one `TaskInstance`, while the runtime can safely branch by backend internally.

## Backend Responsibilities

### `wasmedge` backend

The `wasmedge` backend should continue to behave like today:

- start a dedicated worker on `start_instance`
- run guest execution inside that worker thread
- let `execute` send requests to the worker and wait for the result
- keep the existing timeout, stop, and instance-destroy semantics

The goal is not to redesign `wasmedge`, but to extract it from shared logic cleanly.

### `wasmi` backend

The `wasmi` backend should not be designed as "another thread-based worker clone". Its value comes from host-controlled execution:

- do not create a dedicated blocking thread per instance by default
- drive execution in fuel/budget slices
- let the runtime decide how much fuel to grant per step
- let the host continue, suspend, or terminate execution at budget, deadline, or scheduling boundaries

In other words, `wasmi` is valuable not merely as "another engine that can run Wasm", but as the foundation for later coroutine-style scheduling and fair execution control.

## Execution Model

### 1. Keep the current `Runtime::execute` contract

To avoid upper-layer changes in the first phase:

- `Runtime::execute` still takes one `ExecutionContext`
- `Runtime::execute` still returns one final `RuntimeExecutionResponse`

This means `wasmi` may internally slice execution while still appearing as a normal one-shot execution call to the caller.

### 2. Introduce an internal drive interface

Recommended internal shape:

```rust
pub enum WasmDriveResult {
    Completed(Vec<u8>),
    Yielded(WasmContinuation),
    Blocked(WasmBlockedReason),
}
```

For `wasmedge`, the backend can simply return `Completed` or `Err`.

For `wasmi`, it can return:

- `Completed`
- `Yielded`: the current fuel slice is exhausted but execution is resumable
- `Blocked`: waiting for a host event, stream, epoll, or scheduler decision

In phase 1, `WasmRuntime::execute` can keep looping internally until completion, preserving the external synchronous contract.

Only later should `Yielded` / `Blocked` be surfaced into a higher-level scheduler.

### 3. Introduce a shared budget structure

Recommended shared budget:

```rust
pub struct WasmExecutionBudget {
    pub deadline: Instant,
    pub fuel_slice: u64,
    pub max_wall_time_slice: Duration,
}
```

Where:

- `deadline` comes from `ExecutionContext.timeout_ms`
- `fuel_slice` controls the step size
- `max_wall_time_slice` limits how long the host allows one step to occupy execution

For `wasmedge`:

- `fuel_slice` can be ignored
- existing timeout / stop semantics remain

For `wasmi`:

- grant only limited fuel each step
- let the host decide whether to refuel and resume after fuel exhaustion
- check termination, deadline, and fairness at slice boundaries

## Host ABI Design

### 1. Share host semantics, not engine binding details

The current `wasmedge_hostcalls_impl.rs` mixes three concerns:

- hostcall semantics
- termination guard
- WasmEdge import registration

These should be separated:

- shared semantics:
  - `SpearHostApi`
  - errno semantics
  - termination guard
  - log/archive writing
  - stream / epoll / fd subsystems
- backend binding:
  - WasmEdge import module assembly
  - Wasmi linker / `func_wrap` registration

This way, adding a new backend only requires rewriting the binding layer instead of copying all hostcall logic.

### 2. Add a shared memory bridge

`wasmedge` and `wasmi` expose different guest-memory APIs inside host functions, so add a shared bridge trait:

```rust
pub trait WasmGuestMemory {
    fn read_bytes(&self, ptr: u32, len: u32) -> Result<Vec<u8>, HostAbiError>;
    fn write_bytes(&mut self, ptr: u32, bytes: &[u8]) -> Result<(), HostAbiError>;
    fn read_u32(&self, ptr: u32) -> Result<u32, HostAbiError>;
    fn write_u32(&mut self, ptr: u32, value: u32) -> Result<(), HostAbiError>;
}
```

Shared hostcall semantics should depend only on `WasmGuestMemory`, not on a concrete engine type.

## Timeout, Termination, and Scheduling

### 1. Keep the existing registry-based termination model

This should directly reuse the current termination direction documented in:

- [wasm-execution-termination-design-en.md](./wasm-execution-termination-design-en.md)

Keep:

- execution-scoped termination
- instance-scoped termination
- a shared guard at hostcall entry

### 2. Add slice-boundary checks for `wasmi`

Compared to `wasmedge`, which mostly checks termination at hostcall boundaries, `wasmi` should add a second category of control points:

- after each fuel slice
- before each resumable-call resume
- before each host-event reschedule

This gives:

- finer timeout control
- finer fairness control
- less reliance on the guest voluntarily entering hostcalls

### 3. Do not force an upper-layer scheduler rewrite in phase 1

Even though `wasmi` gives better host control, phase 1 should avoid changing `TaskExecutionManager` interfaces. Instead, build a minimal internal loop inside `WasmRuntime`:

1. compute deadline
2. assign one fuel slice
3. drive execution
4. check terminate / timeout / blocked / completed
5. continue if not finished

This lets the project land the backend cleanly before expanding into a true coroutine scheduler.

## Configuration Strategy

### 1. Do not put engine selection into runtime config

Because the requirement is "select by compile settings", engine choice should not live in `RuntimeConfig.settings["wasm"]`.

Not recommended:

```json
{ "engine": "wasmi" }
```

Recommended:

- build with `--features wasmedge`
- or build with `--no-default-features --features wasmi`

Why:

- it avoids runtime config saying "wasmi" when the binary only contains `wasmedge`
- it avoids ambiguity between deployment config and binary capabilities
- it keeps release and deployment matrices explicit

### 2. Keep `WasmConfig` centered on shared fields

Recommended config split:

- shared fields
  - `max_module_size_bytes`
  - `max_execution_time_ms`
  - `max_memory_allocation`
  - `allowed_host_functions`
- `wasmedge`-specific fields
  - JIT / AOT / worker settings
- `wasmi`-specific fields
  - `fuel_per_slice`
  - `max_resume_steps`
  - `fairness_yield_interval`

Suggested form:

```rust
pub struct WasmConfig {
    pub shared: WasmSharedConfig,
    pub wasmedge: WasmEdgeBackendConfig,
    pub wasmi: WasmiBackendConfig,
}
```

This prevents one backend's tuning fields from polluting the other backend's configuration surface.

## Error and State Mapping

Add one engine-neutral mapping layer:

- raw backend error -> `WasmBackendError`
- `WasmBackendError` -> `ExecutionError`

The important thing to unify is the upper-level meaning, not the exact lower-level error text:

- invalid module
- incompatible host ABI
- timeout
- execution terminated
- instance destroyed
- function not found
- backend unavailable

This keeps logs, events, and completion state independent from the actual backend.

## Testing Strategy

Build three layers of tests.

### 1. Shared contract tests

Run the same suite under both `wasmedge` and `wasmi`:

- reject invalid modules
- return the same class of error when the entry function is missing
- fail creation when required host ABI imports are missing
- preserve execution termination semantics
- preserve instance-destroy semantics

### 2. Backend-specific tests

`wasmedge`:

- worker startup and shutdown
- startup timeout
- channel closed / panic behavior

`wasmi`:

- resumable execution after fuel slice exhaustion
- termination on deadline expiry
- correct `blocked` / `yielded` state transitions

### 3. Integration tests

Cover:

- `FunctionService -> TaskExecutionManager -> RuntimeManager -> WasmRuntime`
- object download
- stream / epoll hostcalls
- log archival

## Recommended Migration Order

### Phase 1: refactor structure first, keep behavior unchanged

- split `wasm.rs` into shared layers plus a `wasmedge` backend
- keep existing tests passing
- keep external behavior unchanged

### Phase 2: add a minimal viable `wasmi` execution path

- support create / start / execute / stop
- keep single-instance single-execution semantics first
- do not expose `yield` to upper layers yet

### Phase 3: upgrade `wasmi` execution into a budget-driven model

- add fuel slices
- add resumable / refuel behavior
- drive execution internally against a deadline

### Phase 4: externalize coroutine scheduling later

- lift internal `Yielded` / `Blocked` into a higher-level scheduler
- allow one instance to host multiple resumable execution units

## Recommended Scope Boundary

To keep complexity under control, this round should commit only to:

- keeping `RuntimeType::Wasm` unchanged
- compile-time single backend selection
- moving `wasmedge` into a backend submodule
- adding a new `wasmi` backend
- building shared ABI / memory bridge / error mapping layers
- documenting and testing the backend capability boundary clearly

This round should not simultaneously try to do:

- an upper-layer scheduler rewrite
- task protocol changes
- runtime hot switching across multiple backends
- large public semantic changes to `TaskInstance` or `InstanceScheduler`

## Conclusion

The most stable plan, and the one that best matches the existing architecture, is:

- **keep one public `WasmRuntime`**
- **introduce an internal `WasmBackend` abstraction**
- **keep `wasmedge` with its worker-thread semantics**
- **let `wasmi` use budget-driven, resumable execution semantics**
- **select the backend via a single compile-time feature**

This satisfies four goals at once:

- preserve the existing interface
- let `wasmi` provide real scheduling value
- avoid forcing `wasmedge`'s thread model onto `wasmi`
- leave a clean path for future Wasm coroutine scheduling

## Related Documents

- [wasm-runtime-usage-en.md](./wasm-runtime-usage-en.md)
- [wasm-execution-termination-design-en.md](./wasm-execution-termination-design-en.md)
- [task-execution-model-en.md](./task-execution-model-en.md)
