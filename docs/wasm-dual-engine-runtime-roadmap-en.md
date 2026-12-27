# WASM Dual-Engine Runtime Implementation Roadmap (WasmEdge + Wasmi)

## Objective

This roadmap targets one clear outcome:

- keep `RuntimeType::Wasm` and the current upper-layer call chain largely unchanged
- decouple the current `wasmedge` implementation from shared logic
- add a new `wasmi` backend
- let `wasmi` provide stronger execution-time control and future coroutine-scheduling foundations without requiring a dedicated blocking thread model

See the supporting design background here:

- [wasm-dual-engine-runtime-design-en.md](./wasm-dual-engine-runtime-design-en.md)
- [wasm-runtime-usage-en.md](./wasm-runtime-usage-en.md)
- [wasm-execution-termination-design-en.md](./wasm-execution-termination-design-en.md)

## Guiding Principles

- Decouple structure first, then add the new backend.
- Preserve behavioral compatibility first, then introduce new scheduling capability.
- Make the minimal `wasmi` path work first, then evolve into fuel/budget-driven execution.
- Give every phase a clear exit criterion and verifiable tests.

## Phase 0: Baseline Audit and Contract Capture

### Objective

Before refactoring, lock down the current `wasmedge` behavior so later structural changes do not silently alter runtime semantics.

### Work Items

- Audit which logic in `wasm.rs` is shared and which is `wasmedge`-specific.
- Audit current mock behavior:
  - mock exported function list
  - mock execute path when `wasmedge` is disabled
  - payload / context not yet bridged into guest execution
- Audit `wasmedge_hostcalls_impl.rs` for:
  - shared semantics
  - WasmEdge import binding
  - termination guard
- Add a minimal regression test set for the currently depended-on runtime path.

### Deliverables

- A shared-vs-backend responsibility split document
- A baseline contract test suite for the current `wasmedge` path

### Exit Criteria

- Every important function can be classified as either shared logic or WasmEdge-specific logic.
- Minimal regression tests exist to protect later refactors.

## Phase 1: Structural Refactor Without External Behavior Change

### Objective

Turn the current `wasm.rs` into a structure that can host multiple backends while still exposing one public `WasmRuntime`.

### Work Items

- Split `src/spearlet/execution/runtime/wasm.rs` into a directory module.
- Introduce an internal `WasmBackend` trait.
- Add a shared module layer for:
  - artifact download
  - module hash
  - module cache
  - entry selection
  - basic ABI preflight
- Add a shared instance wrapper layer for:
  - shared state
  - shared stats
  - shared runtime handle shell
- Move current `wasmedge` code into `backends/wasmedge.rs`.
- Keep `RuntimeFactory -> RuntimeType::Wasm -> WasmRuntime` unchanged.

### Things Not To Do Here

- do not add `wasmi` yet
- do not rewrite the scheduler yet
- do not change the task protocol yet

### Tests

- Keep all existing tests passing.
- Add refactor-era contract tests for:
  - create / start / execute / stop
  - timeout / termination
  - lifecycle events

### Exit Criteria

- `wasmi` is now the default backend.
- No external caller needs to change.
- `wasm.rs` no longer holds all runtime details directly.

## Phase 2: Explicit Compile-Time Backend Selection

### Objective

Promote backend selection from an implementation accident into an explicit compile-time decision.

### Work Items

- Add a new `wasmi` feature.
- Keep `wasmi` as the default feature.
- Add compile-time guards:
  - fail if both `wasmedge` and `wasmi` are enabled
  - fail if neither backend is enabled
- Initialize the backend in `WasmRuntime::new()` based on feature selection.
- Extend docs, CI, and build instructions for the dual-backend matrix.

### Resulting Build Behavior

- `cargo build`: builds the default `wasmi` backend
- `cargo build --no-default-features --features wasmi`: builds the `wasmi` backend

### Tests

- CI should at minimum add two build checks:
  - default / `wasmi`
  - `--no-default-features --features wasmi`

### Exit Criteria

- Backend selection is fully explicit.
- Documentation, build commands, and CI behavior all match.

## Phase 3: Minimal Viable `wasmi` Backend

### Objective

Give the `wasmi` path the same minimal lifecycle capabilities as the current runtime path.

### Minimum Capability Set

- `create_instance`
- `start_instance`
- `execute`
- `stop_instance`
- basic host ABI binding
- unified error mapping

### Key Decisions

- Do not implement full coroutine scheduling in this phase.
- Keep single-instance single-execution semantics first to avoid too many moving pieces.
- `Runtime::execute` still returns a final result and does not expose `yield` to upper layers.

### Work Items

- Add `backends/wasmi.rs`.
- Build Wasmi engine / store / linker initialization.
- Bind the shared host ABI into the Wasmi linker.
- Convert `ExecutionContext` into `WasmExecutionRequest`.
- Implement the minimal execution path:
  - choose entry function
  - execute
  - collect result
  - map errors
- Wire termination, archive writer, and lifecycle sender into the path.

### Tests

- Use a minimal hello-world Wasm, a hostcall Wasm, and an invalid-module Wasm as integration fixtures.
- Validate the same error classes as `wasmedge`:
  - missing entry
  - invalid module
  - incompatible ABI

### Exit Criteria

- The `wasmi` binary variant can reliably create, start, execute, and stop instances.
- The shared host ABI works under `wasmi`.
- The basic test suite is stable.

## Phase 4: Budget-Driven `wasmi` Execution

### Objective

Move `wasmi` from "can execute" to "can be host-controlled in slices".

### Work Items

- Add `WasmExecutionBudget`:
  - `deadline`
  - `fuel_slice`
  - `max_wall_time_slice`
- Enable fuel metering in the `wasmi` backend.
- Drive execution through an internal loop:
  1. assign a fuel slice
  2. drive one step
  3. check completed / yielded / timeout / terminated
  4. decide to refuel, continue, or exit
- Extend termination checks from hostcall boundaries to execution-slice boundaries.

### Value Delivered

- The host gains control over per-step execution time.
- The runtime can implement fairer internal execution policies.
- The backend becomes a real foundation for later coroutine scheduling.

### Tests

- execution resumes after fuel-slice exhaustion
- execution terminates when the deadline expires
- long pure-guest computation no longer depends only on hostcall boundaries to become schedulable

### Exit Criteria

- `wasmi` execution slices are host-controlled.
- Timeout behavior is more fine-grained than the current `wasmedge` path.

## Phase 5: Shared ABI Binding and Memory Bridge

### Objective

Remove the current mixing of shared ABI logic and engine-specific binding details.

### Work Items

- Separate hostcall semantics from engine binding.
- Add a shared memory bridge trait.
- Share the following logic:
  - byte reads / writes
  - errno mapping
  - termination guard
  - archive/log writing
- Move the following into backend-specific code:
  - import module registration
  - linker function registration
  - caller / memory API details

### Tests

- The same hostcall contract suite passes under both backends.
- Guest-memory boundary errors behave consistently across both backends.

### Exit Criteria

- Adding a new backend requires mostly a new binding layer, not a duplicate ABI implementation.

## Phase 6: Lift Internal Yielding Into Scheduling

### Objective

Once `wasmi` has stable internal `yield` / `resume` behavior, progressively connect it to a higher-level scheduler.

### Notes

This is a later enhancement and should not be bundled into the first `wasmi` landing.

### Possible Directions

- add an internal runnable queue to `WasmRuntime`
- let one instance own multiple resumable execution units
- let the scheduler understand resumable-unit count inside an instance
- connect `Blocked` states to stream / epoll events

### Risk

- This phase touches the real semantic boundary of `TaskExecutionManager` and `InstanceScheduler`.
- If attempted too early, it can turn a focused backend integration into a large architecture rewrite.

### Exit Criteria

- One instance can host multiple resumable execution units.
- Fairness and timeout control are materially better than the current model.

## Recommended Test Matrix

### Unit Tests

- module parsing
- entry selection
- error mapping
- backend feature constraints
- host memory bridge

### Contract Tests

- the same inputs produce the same semantic error classes under `wasmedge` and `wasmi`
- the same termination / destroy semantics hold across both backends

### Integration Tests

- artifact download
- stream / epoll hostcalls
- archive log flush
- the `FunctionService` main execution chain

### CI Dimensions

- `default`
- `--no-default-features --features wasmi`

## Risks and Mitigations

### Risk 1: changing too much upper-layer logic while adding `wasmi`

Mitigation:

- strictly keep phase boundaries
- keep phase 3 focused on a minimal viable backend only

### Risk 2: insufficient shared abstraction causes ABI duplication

Mitigation:

- split the ABI semantic layer from the engine binding layer
- introduce the memory bridge early

### Risk 3: forcing `wasmi` into a thread-worker model just to resemble `wasmedge`

Mitigation:

- explicitly define `wasmi` as a budget-driven backend, not a worker clone
- land minimal execution in phase 3, then budget-driven execution in phase 4

### Risk 4: tests only prove "it runs" but not semantic consistency

Mitigation:

- require shared contract tests
- explicitly validate error classes, termination semantics, and instance-destroy semantics

## Recommended Milestones

### Milestone A: Structure Ready

- complete phase 1 and phase 2
- code structure supports dual backends
- default runtime now uses `wasmi`

### Milestone B: `wasmi` Usable

- complete phase 3
- `wasmi` builds independently and runs minimal samples

### Milestone C: `wasmi` Controllable

- complete phase 4 and phase 5
- `wasmi` gains real time-slice control and shared ABI abstraction

### Milestone D: Scheduling Upgrade

- complete phase 6
- coroutine / cooperative scheduling becomes feasible

## Final Recommendation

The most practical landing order is:

1. refactor structure so `wasmedge` becomes a clean backend
2. make backend selection a compile-time single choice
3. implement a minimal viable `wasmi`
4. then upgrade `wasmi` into the budget-driven and coroutine-ready foundation

This order is strong because:

- risk stays controlled
- each step is testable
- the stable upper-layer call chain is not disrupted in the first round
- `wasmi` value is released progressively instead of being constrained by the `wasmedge` worker model
