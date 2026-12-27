# AI Async Invocation and Realtime Session Refactoring Proposal

Status: AI types renamed, worker-owned instance cleanup and shared realtime preflight implemented; unknown realtime transport now fails closed instead of silently selecting stub; guest callback ABI remains synchronous. Date: 2026-12-15.

Chinese version: [Chinese](./ai-async-invocation-proposal-zh.md).

## Implementation Status

Business capability, interaction shape, async execution and task scheduling are orthogonal.
ASR/RTASR/cchat remain guest host APIs. AiEngine routes and returns asynchronous work;
the host runtime decides whether to await it or schedule it. AiEngine never spawns tasks.

| Area | Implemented boundary |
|---|---|
| Adapter / engine | `AiRequest` / `AiResponse` describe the unified engine contract without aliases; JSON fields are unchanged. One async `invoke` and async `prepare_streaming`; canonical errors retain their operation |
| Router filter | Async oneshot waiting; cancellation and timeout remove the correlation registration |
| Task lifecycle | [HostTaskScope](../src/spearlet/execution/runtime/task_scope.rs) accepts an injected runtime handle, closes task admission and handles cancellation/deadline/panic. Shutdown grants three seconds per scope for cleanup, then drops remaining spawned futures and waits for their destruction |
| Single-result storage | [ResponseState / ResponsePublisher](../src/spearlet/execution/hostcall/response.rs) share cached reads, close and readiness across ASR and chat |
| Ordinary chat | [ChatInvocation](../src/spearlet/execution/host_api/cchat_invocation.rs) owns a send-time snapshot, async MCP discovery, routing, model I/O and captures; send returns a pending FD without retaining the host |
| Guest tool orchestration | [ToolLoop](../src/spearlet/execution/host_api/cchat_tool_loop.rs) awaits model/MCP/capture work; one outer ABI wait retains the borrowed guest on its caller thread, without spawning a VM |
| Borrowed work | `HostTaskScope::run_inline` tracks non-Send borrowed work and its cleanup; spawn and inline execution share `TaskContext` cancellation/deadline/panic semantics |
| Async cleanup | `TaskContext::run` cancels borrowed work while preserving its resource owner; MCP cleanup is awaited inside the tracked task with a two-second total budget, including after cancellation/timeout/panic |
| ASR | [asr.rs](../src/spearlet/execution/host_api/asr.rs) schedules routing and invocation; [asr_response.rs](../src/spearlet/execution/host_api/asr_response.rs) only encodes the guest result; `asr_execution.rs` is removed |
| Realtime | [RealtimeSession](../src/spearlet/execution/ai/realtime/mod.rs) owns setup and both I/O futures without detached children; a narrow `RealtimeIo` bridge adapts existing bounded FD queues without duplicating buffers |
| Realtime transport selection | Explicit `stub` remains available for tests; unknown transport values now return a configuration error instead of silently falling back to stub |
| Fallback host runtime | The shared fallback host I/O runtime is now configured process-wide through `SpearletConfig.host_runtime_worker_threads`; the first successful configuration wins, and an already-active external Tokio runtime still takes precedence |
| Readiness | Connected follows session acknowledgement, not HTTP upgrade; runtime and preflight share prepare, connect, configuration and acknowledgement through `RealtimeSession::connect` |
| Realtime outbound wait | Queue/control/configuration notifications replace the WebSocket writer's 5 ms poll; client commit uses the earliest eligible interval/silence/byte trigger constrained by its minimum gap and queue capacity |
| Resource ownership | Execution scope records its own FDs instead of scanning by ASR kind; teardown closes admission until an explicit new execution; chat session history and realtime sessions retain instance lifetime |
| Termination | Existing registries notify background tasks instead of per-task 100 ms polling; synchronous response readers retain a 100 ms termination check |
| WASM | Wasmi owns its execution lock through host cleanup. WasmEdge retains the host outside VM unwind, drains it on stop/error/panic, and acknowledges Stop after cleanup. Stop joins the retained worker even if the reply channel closed early. Both workers own running-state reset |

CONNECT now schedules routing/setup and returns before it finishes. Routing/session failures
are observed through Error status and epoll; repeated CONNECT while starting does not create
another connection. Closing a realtime FD cancels setup and both I/O halves.

Runtime selection occurs once at host construction. Normal execution uses the embedding
Tokio handle; standalone synchronous embedders share a single I/O runtime rather than creating
a runtime for every task. The task scope itself does not choose or create runtimes.

### Default Calling Convention

Ordinary cchat/file-ASR use one asynchronous execution path with **blocking receive by default**:
`send -> response FD -> recv`. Explicit nonblocking reads use `O_NONBLOCK`/`EAGAIN` and epoll.
The existing synchronous C/Rust samples and AUTO_TOOL_CALL ABI are unchanged in this phase.
Future SDK migration must preserve the default synchronous usage; nonblocking guest tool
orchestration is a separate interface change, not a requirement for every sample.

### Remaining Work and Deliberate Limits

- Only AUTO_TOOL_CALL still waits at the synchronous host boundary, now once for an async loop
  instead of once per I/O operation. Ordinary `cchat_send` is nonblocking. `timeout_ms`, when
  specified, covers the entire invocation, including all tool-loop model/MCP/capture stages.
  Bounded MCP cleanup can add up to two seconds. Guest callback signatures are unchanged;
  a running synchronous callback cannot be forcibly interrupted by a future deadline.
- Tool rounds check the remaining call budget before any tool execution. The assistant call
  message and every tool result are committed together after a complete round; interrupted or
  over-budget rounds leave no incomplete protocol history. Already-executed side effects are
  not rolled back or implicitly retried. MCP output truncation respects UTF-8 boundaries.
- Concurrent ordinary sends use independent immutable snapshots and response FDs; later writes
  or closing the chat session do not alter accepted work. Closing a response cancels that work.
  MCP session IDs are retained as soon as headers arrive, so interrupted initialization can
  be cleaned up. Remote cleanup is best-effort, not a promise to stop provider-side work.
- Realtime remains **instance-scoped**, superseding the original execution-scoped default below.
  Wasmi creates a fresh host per invocation; WasmEdge can retain a session across invocations.
- The WebSocket outbound consumer sleeps only on notifications or an actual client-commit
  deadline; manual/server-VAD idle sessions have no polling timer. The synthetic stub retains
  its event-generation loop. Preflight shares the complete connection initialization path,
  including HTTP preparation and non-empty credential extraction. Preflight keeps a 15-second
  budget and 64 KiB frame/message limits; runtime keeps its 20-second setup budget.
  Preflight closes after acknowledgement without sending audio. No general workflow/plugin layer is introduced.
- HostTaskScope manages async work only. It does not forcibly interrupt synchronous guest/tool work
  or cancel provider-side transcription jobs.
- Cancellation drops async I/O; after its three-second cleanup grace, each scope drops stalled
  spawned runners. Borrowed inline work must still unwind on its caller thread; synchronous
  blocking code cannot be forcibly interrupted by this grace period. Stop signals instance
  termination before waiting for workers. Wasmi checks execution/instance termination at each
  fuel quantum, including pure-compute guests that make no more hostcalls. Fuel is enabled by
  default; disabling it removes that interruption boundary. Blocking synchronous host code
  still cannot be forcibly interrupted. The waiter only signals from Drop; the worker drains,
  clears termination/running state and then releases exclusive execution ownership.

### Trackable Outstanding Tasks (2026-12-15)

- P4 guest/SDK tool-loop migration is still the main unfinished item. Ordinary chat/MCP is already
  async on the host side, but `AUTO_TOOL_CALL` still executes guest tool callbacks synchronously at
  the WASM boundary instead of using a guest-driven loop and updated SDK surface.
- Runtime websocket limits still need to be aligned with preflight. Preflight already enforces the
  documented 64 KiB frame/message limits, but the runtime `RealtimeSession` connection path does
  not yet pass the same explicit websocket size limits.
- Cooperative interruption remains a deliberate limit. Async I/O can be cancelled structurally, but
  a running synchronous guest callback or other blocking synchronous host work still cannot be
  forcibly interrupted mid-flight.

### Verification

- All library/test targets compile with default Wasmi and with
  `--no-default-features --features wasmedge`.
- In the preceding refactor round, 43 targeted integration contracts passed: ordinary async chat (3), tool loop (4),
  async lifetime (7), backend identity (6), response identity (2), file-ASR protocol (8),
  file-ASR FDs (6), Qwen HTTP workflow (6), router-filter protocol (1).
- Latest serial library regression: Wasmi 860 passed, WasmEdge 848 passed, no failures or
  ignored tests. The prior task deletion failure was an outdated test precondition:
  without an active instance, eager deletion had already removed the task.
  Its repair retains deletion-state protection and adds late-report checks without changing
  production behavior. See the [validation report](task-deletion-validation-en.md).
- Nine added contracts cover graceful/stalled cleanup, shared preflight preparation and
  credential validation, acknowledgement timeout/socket closure, real guest stop during
  pending ASR, WasmEdge sessions across two invocations, explicit stop, implicit instance
  release, and worker error/panic cleanup. Lifecycle notifications retain only a weak instance
  reference so the worker cannot retain its own request sender through the instance.
- Existing real guest file-ASR/tool-callback contracts, Wasmi waiter drop/timeout,
  notification-driven realtime queues, MCP cancellation, inline tool budgets/history,
  cached responses and protocol identity all remain enabled and pass.
- Obsolete type names are absent; relative documentation links and whitespace checks in
  the changed backend/docs/tests/proto areas pass.
- Docker is available and `docker compose -f deploy/docker/compose.local.yaml config --quiet`
  passes. After the user freed disk space, about 87 GiB was available. Both isolated Wasmi
  images built and started; RustFS, credential restart persistence, eager deletion and
  browser template checks passed. Deployment exposed and fixed a lost runtime hosting
  projection; the corrected SMS was rebuilt and verified with all five backend profiles,
  real preflight and an unchanged synchronous chat guest. The fix passed 860 Wasmi,
  848 WasmEdge and 20 control-plane integration tests.
  See the [deployment record](ai-deployment-validation-en.md) for current acceptance boundaries.
  Existing services remain untouched.
- Real file-ASR acceptance passed for OpenAI (`gpt-4o-mini-transcribe`) and Qwen
  (`qwen-audio-3.0-asr-flash-filetrans`): both returned non-empty final transcripts through
  the host API, including Qwen temporary upload, submission, polling and result download.
  These two non-skipped tests validate real providers, not the new Docker deployment.
  Real chat/realtime acceptance also passed without skipping: OpenAI chat returned `pong`,
  OpenAI realtime returned a non-empty transcript, and Qwen realtime returned the fixture
  transcript and `session.finished`. All five live tests passed. The OpenAI realtime test
  accepts non-empty accumulated deltas or a completed transcript; it does not separately
  require a final completion event. This live-test result does not substitute for
  container guest acceptance.

Live acceptance commands (credentials exported separately, never stored in documentation):

```bash
SPEAR_RUN_LIVE_TESTS=1 FILE_ASR_OPENAI_MODEL=gpt-4o-mini-transcribe \
  cargo test --no-default-features --features wasmi --test file_asr_live_tests -- --nocapture
SPEAR_RUN_LIVE_TESTS=1 SPEAR_TEST_CONFIG="$LIVE_CONFIG" \
  cargo test --no-default-features --features wasmi \
  --test openai_live_chat_tests --test openai_realtime_asr_live_tests \
  --test qwen_realtime_asr_live_tests -- --nocapture
```

`LIVE_CONFIG` is an isolated TOML configuration with explicit `chat_http`,
`rt_asr_openai_ws`, and `rt_asr_qwen_ws` backends. OpenAI uses its `/v1` base URL,
Qwen realtime uses the DashScope base URL; credentials reference `OPENAI_API_KEY`
and `DASHSCOPE_API_KEY` through `env` entries. No daily-use configuration was changed.

The following baseline and migration discussion records the original proposal; this status
section takes precedence where the implementation deliberately retains existing behavior.

## 1. Recommendation

`spawn_asr_execution` combines generic task lifetime management, single-result publication, and ASR output semantics. Split those responsibilities instead of merely giving it a generic name.

`spawn_rtasr_websocket_tasks` should no longer be a large implementation method on `DefaultHostApi`. The host API should handle guest parameters, FD operations, and orchestration; a separate realtime session driver should own connection setup, protocol initialization, duplex I/O, and shutdown.

The paths share scheduling, cancellation, deadlines, and ownership, but must not share one response model:

| Shape | Current use | Result semantics |
|---|---|---|
| Single-result invocation | File ASR, ordinary chat request | One final result, cached for repeated reads |
| Duplex session | Realtime ASR | Continuous input, consumable events, backpressure, connection state |
| Multi-round orchestration | cchat automatic tool calling | Multiple model/tool steps followed by a final result |

Keep open `provider_name` identities and explicit `api_profile` values. Do not add vendor branches, a generic job platform, a protocol scripting language, or compatibility aliases.

## 2. Original Baseline Evidence

These observations describe the working tree inspected for this proposal, not passing test results.

| Location | Current responsibility and improvement |
|---|---|
| Former `host_api/asr_execution.rs` | Scheduled a Future, polled termination every 100ms, handled timeout, formatted JSON, updated FDs, and notified epoll |
| [ai/mod.rs](../src/spearlet/execution/ai/mod.rs) | `prepare_async` returns a Future; `invoke_streaming` only routes and returns a plan, without opening a connection |
| [BackendAdapter](../src/spearlet/execution/ai/backends/mod.rs) | The trait still exposes synchronous `invoke` and `invoke_async`; the async default uses an ASR error helper, leaking SpeechToText semantics into a generic boundary |
| [router/mod.rs](../src/spearlet/execution/ai/router/mod.rs), [filter_inflight.rs](../src/spearlet/execution/ai/router/filter_inflight.rs) | Synchronous routing inside `prepare_async` can call an external filter and wait through `recv_timeout`; send does not avoid network waiting in every configuration |
| [rtasr/websocket.rs](../src/spearlet/execution/host_api/rtasr/websocket.rs) | Directly accesses the FD table and manages preparation requests, connection, audio encoding, queues, state, and reader/writer child tasks |
| [rtasr.rs](../src/spearlet/execution/host_api/rtasr.rs) | CONNECT only marks `tasks_spawned` after the handshake, without an in-progress startup latch; close updates state and closes the FD but does not explicitly cancel socket work |
| [realtime_preflight.rs](../src/spearlet/ai/realtime_preflight.rs) | Waits for session acknowledgement, while the runtime marks Connected after the WebSocket handshake and before sending initialization events |
| [core.rs](../src/spearlet/execution/host_api/core.rs), [fd_table.rs](../src/spearlet/execution/hostcall/fd_table.rs) | `finish()` closes ASR by kind rather than by execution ownership; generic FD close has no realtime cancellation action |
| [cchat.rs](../src/spearlet/execution/host_api/cchat.rs), [shared_host_abi.rs](../src/spearlet/execution/runtime/wasm/shared_host_abi.rs) | Host orchestration still waits synchronously; automatic tools borrow the current guest runtime and cannot simply enter a `'static` background task |

### 2.1 Concrete Realtime Lifetime Gaps

The reader and writer are independently spawned, and their parent selects the first completed task. Dropping the losing `JoinHandle` does not cancel its task.

The writer treats both an empty queue and a closed/missing FD as `None`, then repeats its 5ms sleep loop. The reader can remain blocked on remote messages. Both retain strong `Arc<FdTable>` references, so eventual FD table destruction alone cannot guarantee cleanup.

Using async is not sufficient to manage task lifetime. This is an engineering priority in the proposal, not just a file organization concern.

### 2.2 Working Tree Baseline

Some adapters already define `invoke` returning `InvocationFuture`, but the trait/engine have not been aligned. cchat references a not-yet-present `hostcall::response::ResponseState` and an unregistered `cchat_capture` module. `asr_response.rs` also duplicates the registered `asr_execution.rs` implementation.

These are existing intermediate refactoring changes. This proposal does not overwrite or repair them. Implementation must first reconcile and incorporate existing work into a compilable baseline; these partial changes are not evidence that async unification is complete.

## 3. Design Principles

Use established practices without copying a large framework:

1. Structured task lifetime: starting, cancelling, and awaiting termination need an explicit owner. Dropping a handle is not cancellation.
2. Separate synchronous ABI from asynchronous I/O: hostcalls can return FDs synchronously while a shared runtime runs network work.
3. Give each network connection one owner: the realtime session, not a host API plus detached tasks.
4. Bound queues and expose backpressure: enforce bytes, not only message counts.
5. Commit state before notification: readiness projects state; the notification is not the result.
6. Use one logical budget: an absolute deadline starts at submission and includes routing, scheduling, network work, and tools without resetting at each step.
7. Extend existing mechanisms: reuse the termination registry and FD table rather than introducing an independent lifecycle registry.

The underlying references are Tokio's official Graceful Shutdown guide and `tokio::task::JoinHandle` documentation: shutdown requires notifying and waiting; JoinHandle drop detaches; already-started `spawn_blocking` work cannot be aborted that way. Both official documents were checked for this proposal. The module boundaries below are repository-specific design decisions.

## 4. Recommended Responsibilities

```text
WASM ABI / DefaultHostApi
  Parameters, guest memory, FD allocation and transitions
       |
       +-- Single-result bridge -- Managed task -- AiEngine -- adapter.invoke
       |
       +-- Realtime FD bridge ---- Managed task -- RealtimeSession
                                                       |
                                                 adapter session plan
                                                 WebSocket + codec

Shared: runtime handle, owner scope, cancellation and deadlines
Separate: final-result cache and realtime event-queue semantics
```

Suggested modules are target names, not implemented APIs:

| Module | Responsibility |
|---|---|
| `execution/runtime/task_scope.rs` | Small `HostTaskScope`: injected Tokio handle, cancellation, task tracking, closed state |
| `execution/hostcall/response.rs` | `ResponseState` and single-result publication: pending/ready/closed, bytes and optional metrics, blocking wakeup, cancellation |
| `execution/host_api/asr_response.rs` | Convert ASR canonical responses to guest JSON; no generic task launcher |
| `execution/host_api/rtasr.rs` | Guest controls, FD reads/writes, status queries, connection startup orchestration |
| `execution/ai/realtime/session.rs` | Independent session driver and connection/shutdown state machine |
| `execution/ai/realtime/protocol.rs` | Audio append/commit/clear encoding and session-event recognition shared by the two current realtime profiles |
| `execution/ai/streaming.rs` | Retain plan types; add only needed acknowledgement conditions, not a workflow DSL |

Start with concrete structs, functions, and existing enums, not a trait for each layer. The AI realtime module must not depend on `DefaultHostApi`, guest memory, numeric FDs, or epoll.

Expose a concrete `SessionHandle` with shared bounded queues/state from realtime. The host FD holds that handle and projects its state into a poll mask. A narrow change-notification hook wakes the host and holds only a weak FD table reference. Do not retain a second copy of audio/event buffering.

## 5. Unifying Single-Result Invocation

### 5.1 Converge Adapter and Engine APIs

- Ultimately keep one `BackendAdapter::invoke` returning `InvocationFuture`, removing the synchronous/asynchronous pair.
- Keep `streaming_plan` separate: it describes a duplex session rather than pretending to return a final transcript.
- Unsupported paths return canonical errors carrying `req.operation`, not ASR-specific default errors.
- `AiEngine::invoke` performs async routing and one invocation; `prepare_streaming` performs async routing and session-plan construction, replacing the misleading `invoke_streaming` name.
- Share routing validation, default model selection, and backend selection. A file transcription/realtime session selects once; multi-round cchat retains its existing continuation/pinning policy rather than unconditionally fixing all rounds to one backend.
- Replace the external filter's blocking waiter with an async oneshot; remove correlations on cancellation/timeout while preserving fail-open/fail-closed and selection policies.
- Capture the engine/registry snapshot at submission and retain it in the task; perform potentially waiting routing in the background. Send then avoids waiting without silently selecting another configuration revision after registry updates.

`prepare_async` no longer synchronously performs potentially waiting routing before wrapping a Future. Moving the same blocking router into an async block is not sufficient.

### 5.2 Decompose `spawn_asr_execution`

The shared part becomes `HostTaskScope::spawn` plus single-result publication. The ASR-specific part only builds requests and maps `_backend`, `error`, and operation-specific messages.

```text
asr_send:
  Validate and transfer input -> allocate pending response FD
  -> register owner and background Future -> return FD

Background:
  Async routing -> adapter.invoke -> ASR response mapping -> complete_once
```

The generic layer knows nothing about audio formats, Qwen task IDs, chat choices, or ASR error text. `ResponseState` stores final bytes and optional metrics; different FD kinds may share that internal representation without merging public APIs.

Required invariants:

- Publish completion once. Racing close with completion must not revive a closed FD.
- Pending recv waits by default or returns EAGAIN with `O_NONBLOCK`; completed bytes remain rereadable and reads never retry a request.
- Success publishes IN, errors IN|ERR, close HUP. Level-triggered readiness must detect completion that precedes epoll registration.
- Workers must not retain the entire host/FD table strongly or hold ordinary locks across `.await`.
- Preserve FD entry -> response state lock ordering; never acquire execution scope while holding the result lock.
- Failed scheduling releases the newly allocated FD and returns an explicit error. Task panics must be observed and mapped to a terminal state rather than leaving a response pending forever.
- No automatic retries, especially when an upstream paid request might already have been accepted.

## 6. Improving Realtime ASR

### 6.1 What Leaves DefaultHostApi

Replace the body of `spawn_rtasr_websocket_tasks` with `RealtimeSession::run`. A short host-side start call is fine; the network loop is not. Moving the same `impl DefaultHostApi` into another file is not this separation.

The driver owns connection, initialization events, acknowledgement, I/O loops, and shutdown. Adapters retain URL, credentials, and profile-specific configuration. Protocol encoding belongs in the realtime protocol module, not the generic task executor.

### 6.2 One Parent Owns Reader and Writer Futures

One managed parent owns the socket. Split reader/writer loops are internal Futures, not separately detached tasks. The parent selects read completion, write completion, or cancellation; one ending drops the other and terminates the session. Pin and continuously poll whole loop Futures rather than recreating partially progressed send Futures after each event.

If independent spawning is truly necessary, retain both handles, cancel the sibling, and await its exit. That more complex design is not preferred at the current scale.

- Generic FD close and `rtasr_close` use the same cancellation path.
- Cancellation covers preparation, DNS/connect, configuration acknowledgement, send, and receive.
- Distinguish empty from Closed/Error; use Notify for queue availability and the next due timer for autoflush, removing 5ms polling.
- Combine Notify with state rechecking to avoid missing wakeups between checking an empty queue and waiting.
- Disconnect commits terminal state before calculating HUP/ERR, rather than temporarily OR-ing a flag that later readiness recomputation can erase.

### 6.3 Acknowledgement, Protocol, and Backpressure

- CONNECT atomically reserves Connecting before startup; repeated CONNECT must not create another connection.
- Connected means upstream acceptance of initialization, not just HTTP 101. Profile plans describe acknowledgement event types.
- Preflight and runtime share connection/initialization/acknowledgement code. Preflight uses an independent short scope, sends no audio, and does not claim transcription validation.
- Do not silently discard events received before acknowledgement. Buffer guest-visible events within limits; handle acknowledgement visibility according to the existing guest contract.
- OUT still means local send-queue capacity, not Connected. Bounded buffering during CONNECTING is allowed, but audio is not sent upstream before acceptance.
- Full send queues return EAGAIN. Initially preserve receive overflow's existing drop-oldest policy and `dropped_events`, explicitly including possible loss of final events. Final-event guarantees require a separate contract change.
- Bound WebSocket frame/message sizes so one large message cannot bypass queue byte limits.
- Explicit stub remains available for tests; unknown transport becomes a configuration error rather than silently selecting stub.

Both current realtime adapters emit empty `prepare` lists; the generic HttpJsonPlan template interpreter has no actual producer. Remove that unused protocol branch after checking all callers. Future temporary-token requirements should be explicitly implemented by the relevant adapter, not a prebuilt workflow framework. Audit guest endpoint/secret overrides for real consumers and avoid a second implicit precedence system alongside backend credentials; use test injection for test-only needs.

## 7. Lifetime and Runtime Boundaries

### 7.1 Recommended Ownership

| Resource | Recommended owner | Shutdown |
|---|---|---|
| ASR request/response, future chat response | Current execution | Finish closes owned FDs and cancels pending work |
| Realtime ASR session | Current execution by default | Close, finish, and termination stop the session |
| ChatSession history/configuration | Existing explicit instance-local FD lifetime | Explicit close or instance destruction, not each response completion |
| Tokio runtime | Upper Spearlet/WASM runtime layer | Stop only after scopes have shut down |

Execution-scoped realtime ASR is an explicit behavioral recommendation, not a claim to preserve current behavior. WasmEdge can currently leave realtime FDs across function invocations. If a workload relies on that, confirm before implementation and give it an explicit instance owner instead of blindly copying ASR cleanup. Do not add a guest-selectable lifetime flag speculatively.

### 7.2 A Small Scope, Not a Job Platform

Extend `HostExecutionScope` to register its owned FDs and managed tasks, replacing kind-based `close_asr()` scans. Registration and closing must synchronize, with closing scopes rejecting new tasks. No generalized ownership trait on every existing FD is needed.

Add cancellation notification to the existing termination registry while retaining errno/reason. Registration must also detect termination already requested. Avoid separate 100ms polling in each task. Capture immutable execution/instance IDs instead of reading a scope later rebound to another invocation.

Drop/guards synchronously signal cancellation and close FDs, never block_on in Drop. Async runtime boundaries await termination with a bounded cleanup budget, then abort remaining async tasks and observe their exit. Reap completed handles promptly rather than accumulating them.

Production receives an injected shared Tokio Handle; synchronous tests explicitly create their test runtime. Remove the implicit per-task thread/runtime fallback that cannot report runtime startup failure. Do not introduce a second production runtime.

WasmEdge retains its per-invocation guard, delegating to shared scope logic. Wasmi still creates a new Store/host each execution but uses the same entry/exit resource semantics. This is neither reusing a WasmEdge-named type nor inferring cleanup from reference counts.

## 8. cchat Migration Boundary

Ordinary chat and host-side MCP work can move into single-result asynchronous execution while retaining capture/archive behavior, backend identity, metrics, tool limits, and routing continuation.

Guest automatic callbacks cannot move directly: the closure in `host_cchat_send` borrows `&mut GuestToolRuntime` and depends on current VM memory/thread ownership. Cloning `DefaultHostApi` and spawning the entire function does not solve that.

The recommended target is a guest/SDK-driven tool loop:

1. Async cchat returns a response containing tool_calls.
2. Guest invokes local functions on its own thread and writes tool outputs into the session.
3. Guest sends the next request using existing response FDs/epoll, without a second background VM callback queue.

This is an explicit ABI/SDK behavior change. Removing AUTO_TOOL_CALL/arena paths requires coordinated SDK, sample, and dual-engine test migration, preserving maximum iterations, total calls, and output-byte budgets. Synchronous guest orchestration may remain temporarily during migration, but must not be described as end-to-end nonblocking or justify permanent dual adapter APIs.

Ordinary sends do not mutate shared history, so the implementation permits concurrent sends with
independent snapshots instead of the originally proposed busy/EALREADY restriction. Automatic
tool orchestration still uses the synchronous guest boundary. Cancelling a response does not
delete session history or silently retry committed work.

## 9. Migration Plan

Current progress (the acceptance gates below retain the complete target scope):

- P0/P2: implemented.
- P1: implemented for cooperative VM/host execution, including instance-owned draining,
  retained WasmEdge worker joining and a spawned-task cleanup grace/abort policy. Arbitrary
  synchronous preemption is not provided.
- P3: driver, acknowledgement, notification-driven queues and complete preflight initialization
  reuse implemented.
- P4: ordinary chat/MCP and host-side async tool orchestration implemented; guest-driven
  loop/SDK migration remains pending.
- P5: old execution entrypoints removed and documentation maintained; full deployment/live
  acceptance is not claimed.

| Phase | Deliverables | Acceptance gate |
|---|---|---|
| P0 Baseline | Reconcile partial refactoring, confirm active modules and RTASR ownership | Dual-engine compilation; preserve existing work; record actual failures |
| P1 Lifetime | HostTaskScope, shared runtime, termination notifications, scope-owned FD cleanup; fix realtime orphan tasks first | No remaining tasks after close/terminate/destruction; test registration/close races |
| P2 Single result | Unified async adapter invoke, async filter, shared ResponseState; ASR first consumer | Send waits for neither external filter nor transcription; whole-operation deadlines; preserved errors/cache |
| P3 Realtime driver | Independent RealtimeSession, shared connection acceptance, notification-driven queues, protocol boundary and unused prepare cleanup | No duplicate connections; runtime/preflight agreement; backpressure/shutdown contracts |
| P4 Chat | Async ordinary chat/MCP; explicit guest tool loop/SDK migration | Model waiting does not block event loop; preserved tool budgets, history, captures |
| P5 Cleanup | Remove old entrypoints/duplicate modules; update bilingual API, architecture, and phase docs | Dual-engine, SDK, mock protocols, full regression, and explicitly authorized live verification |

During P2, guest tool orchestration not yet migrated may wait on the sole async adapter at the synchronous WASM boundary, without adapter-level synchronous wrappers. This is a migration step with an explicit P4 removal target, not a compatibility feature.

## 10. Testing and Delivery Boundaries

Test behavior rather than only correct JSON:

- File ASR: early send return, filter delay/timeout/cancellation, single backend binding, cached rereads without repeat billing, close/completion races.
- Responses: completion before epoll registration, EAGAIN/ENOSPC, IN/ERR/HUP, waking blocked readers on close, task panic and scheduling failure.
- Realtime: close before/during handshake, while awaiting acceptance, idle, and during blocked writes; either reader or writer exiting stops the sibling.
- Realtime: duplicate CONNECT, EOF/Close/Error terminal states, autoflush timer, queue backpressure/overflow, frame limits, preflight/runtime acknowledgement agreement.
- Lifetime: WasmEdge executions A/B do not share leftover work; Wasmi return/trap leaves no network tasks; destruction closes every owned scope.
- Chat: ordinary requests, multi-round MCP, guest tool migration, concurrent-send rejection, cancellation, metrics/debug capture/backend identity.

Use fake clocks, barriers/Notify, and local HTTP/WebSocket mocks to prove exit. Long sleeps or merely observing a closed FD do not prove task reclamation. When changing handshake semantics, extend existing tests with acknowledgement/rejection instead of removing their original validation goals.

The original proposal-only delivery is historical. Current implementation and verification
are recorded at the top of this document; deployment/live acceptance must be listed separately.

## 11. Related Documents

- [AI runtime roadmap](./ai-runtime-refactor-roadmap-en.md): retains small HTTP helpers and separate protocol logic; this proposal adds invocation and lifetime governance.
- [Provider model design](./ai-backend-provider-model-design-en.md): preserves separation of vendor identity, protocol, capabilities, and transport.
- [File ASR](./api/spear-hostcall/file-asr-en.md): remains the current contract until implementation; this proposal is not shipped behavior.
- [Realtime ASR](./api/spear-hostcall/realtime-asr-epoll-en.md): retains FD/epoll direction while improving task management and connection readiness.
- [Dual-engine design](./wasm-dual-engine-runtime-design-en.md): aligns resource semantics without forcing identical VM/Store lifetimes.

Two behavioral decisions need confirmation before implementation: execution ownership by default for realtime ASR, and moving guest automatic tools to guest/SDK orchestration. The remaining work primarily consolidates internal responsibilities and lifecycle management.
