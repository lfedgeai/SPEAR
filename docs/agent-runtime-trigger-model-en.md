# Agent Runtime Trigger Model (Overall and Detailed Design)

## Background

The current SPEAR `task / instance / execution` model is still closer to a traditional FaaS shape, but the target agent runtime no longer fully matches FaaS assumptions:

- agent instances need to stay alive for a long time rather than existing only for one short request;
- triggers are not limited to user calls and include `schedule`, `session`, `webhook`, and `system`;
- the primary execution entry should still be `main` for now;
- `wasm` instances should usually be treated as non-reentrant by default, so one instance can run at most one guest call at a time;
- the system must reserve an extension path for future “execute a non-main function on an already existing instance” requests coming from another spearlet or an internal subsystem.

This means the current practice of letting `execution` simultaneously mean “user entry”, “interactive connection”, “one guest call”, and “runtime observation object” will become increasingly awkward.

The goal of this design is not to replace the current implementation immediately. The goal is to reorganize the top-level abstractions and internal responsibilities while preserving the current `main`-driven execution path.

Related context documents:

- [agent-runtime-trigger-status-en.md](./agent-runtime-trigger-status-en.md)
- [invocation-execution-model-refactor-en.md](./invocation-execution-model-refactor-en.md)
- [endpoint-gateway-design-en.md](./endpoint-gateway-design-en.md)
- [task-execution-model-en.md](./task-execution-model-en.md)

## Goals

- Unify the trigger model and make `schedule / session / webhook / system` explicit trigger sources rather than separate execution models.
- Keep the current-stage semantics where every trigger still runs `main`.
- Define one lifecycle-bound runtime unit for each trigger and give it a timeout policy.
- Make instances long-lived and runs short- to medium-lived.
- Respect the default `wasm` non-reentrancy constraint: one instance can run at most one run at a time.
- Support session-triggered runs with a disconnect grace policy.
- Reserve an extension path for future “execute a non-main function on an already existing instance”.
- Provide a realistic migration path without rewriting the entire runtime stack.

## Non-goals

- Do not switch the guest programming model to “`main` blocks forever and runs the internal event loop” at this stage.
- Do not require concurrent re-entrancy support from `wasm` instances at this stage.
- Do not redesign SMS placement or node-level scheduling algorithms at this stage.
- Do not require one session connection to stay bound to one forever-running execution.

## Normalized Terms

### Agent

The logical control-plane definition. The storage-compatible term may still be `task` for now, but product and documentation terminology should gradually introduce an `agent` mental model.

- binds artifact, runtime, resource limits, endpoint, and scheduling strategy;
- describes how many replicas / instances should exist.

### Instance

A long-lived runtime container on a Spearlet node that hosts an agent.

- For `wasm`, this is a long-lived VM.
- It is non-reentrant by default.
- It can be reused across many triggers.

### Trigger

One external or internal trigger request.

Standard trigger sources:

- `event.source = schedule`
- `event.source = session`
- `event.source = webhook`
- `event.source = system`

### Run

One bounded guest call produced by a trigger.

- At the current stage, every run calls `main` by default.
- Each run has its own `run_id`, status, logs, artifacts, and timeout.
- In the current implementation it can continue to map to `execution`, but at the design level it should gradually become an internal runtime-observation object rather than the primary product entry concept.

### Session

A user or client interaction connection with an agent.

- A session is not a run.
- A session may exist while there is currently no run.
- A session triggers runs, but it is not equal to a run.

## Core Design Conclusions

### Conclusion 1: unify triggers, not connections

`schedule / session / webhook / system` should be unified into one Trigger model, but the Session connection itself must not become identical to a Run.

Recommended separation:

- the connection layer maintains session lifecycle;
- the trigger layer converts external stimuli into a normalized Trigger;
- the runtime layer dispatches a Trigger onto one idle Instance and creates a Run.

### Conclusion 2: keep “Trigger -> main()” at the current stage

To remain compatible with the current implementation and guest expectations, all standard triggers should use the same entry function for now:

- `function_name = main`

That means:

- `schedule` triggers run `main`
- the first business event of a `session` runs `main`
- `webhook` triggers run `main`
- `system` triggers run `main`

This is not necessarily the final form, but it is the safest current-stage choice because:

- guest modules do not need to expose a new handler function set immediately;
- the runtime does not need a two-phase boot/dispatch ABI immediately;
- the existing `execution` reporting path does not need to be renamed all at once.

### Conclusion 3: Instance is long-lived, Run is short-lived

The same instance may serve many triggers, but only one run at a time.

Therefore:

- it is valid to have an idle Instance and no Run when there is no Trigger;
- it is valid to have a Session and no Run after a user connects;
- after a Run finishes, the Instance may continue to live and wait for the next Trigger.

### Conclusion 4: only pick instances without an in-flight run

When dispatching a new Trigger, candidate instances must satisfy all of the following:

- the instance is in a routable `Running/Ready` state;
- the instance has no in-flight run;
- the instance is not marked as draining, stopping, or unhealthy.

In other words, the design rule “when selecting an instance, it should not already have an active execution” is correct and should be elevated into an explicit scheduling rule rather than staying an accidental behavior.

### Conclusion 5: reserve an extension point for non-main function calls

All standard Triggers call `main` for now, but the data model and APIs should reserve:

- `target_function = main | <custom>`
- `call_kind = trigger_main | remote_function`

This makes future support possible for:

- another spearlet requesting execution of a non-main function on an already existing instance;
- an internal subsystem invoking control, management, or utility functions on that same instance.

These calls must still obey the non-reentrant instance constraint.

## Overall Architecture

The current architecture should be reorganized into five layers.

### 1. Agent Definition Layer

Responsibilities:

- store agent/task definitions;
- maintain desired replicas, artifact, resources, and endpoints.

Current mapping:

- SMS Task Service
- placement / assignment

### 2. Instance Lifecycle Layer

Responsibilities:

- create, start, heartbeat, health-check, stop, and clean up instances;
- maintain idle/busy instance state.

Current mapping:

- `TaskExecutionManager`
- runtime `create_instance/start_instance/stop_instance`
- SMS instance registry

### 3. Trigger Ingress Layer

Responsibilities:

- accept `schedule / session / webhook / system` triggers;
- generate normalized TriggerRecords;
- handle source-specific metadata packaging without directly choosing a concrete instance.

Recommended new or clarified entry points:

- `TriggerService.SubmitTrigger`
- `SessionService.OpenSession / CloseSession / SubmitSessionInput`
- `WebhookGateway`
- `SchedulerTriggerLoop`
- `SystemTriggerPublisher`

### 4. Run Dispatch Layer

Responsibilities:

- choose one idle Instance for a Trigger;
- construct a RunRecord;
- decide the target function, currently defaulting to `main`;
- apply timeout, cancellation, retry, and log archival policy.

Current mapping:

- `Invocation::submit`
- scheduler `select_instance`
- execution begin/final reporting

### 5. Session Attachment Layer

Responsibilities:

- maintain browser/client connections;
- convert session input into triggers;
- route run output back to sessions;
- apply disconnect grace policy after a session disconnects.

The current plan removes “attach by execution” and keeps only “attach by session / endpoint”.

## Detailed Design

## 1. State Machines

### Instance state machine

The design should explicitly separate “instance exists” from “instance can accept a new run”:

```text
Cold
-> Starting
-> Ready
-> Busy
-> Ready
-> Draining
-> Stopped

Any -> Error
```

Semantics:

- `Cold`: not created or not registered yet
- `Starting`: runtime is creating or starting the instance
- `Ready`: can accept a new Trigger
- `Busy`: currently has an in-flight Run
- `Draining`: no longer accepts new Runs and waits for current work to finish or be cleaned up
- `Stopped`: terminal state
- `Error`: terminal or cleanup-needed error state

### Run state machine

```text
Accepted
-> WaitingForInstance
-> Starting
-> Running
-> Completed | Failed | Cancelled | Timeout
```

Notes:

- `Accepted`: the Trigger has been accepted by the system
- `WaitingForInstance`: waiting for an idle instance
- `Starting`: an instance has been chosen and a guest call is starting
- `Running`: guest control has entered `main`
- terminal states: `Completed / Failed / Cancelled / Timeout`

### Session state machine

```text
Opening
-> Active
-> DisconnectGrace
-> Closed
```

Notes:

- `Active`: the user is connected
- `DisconnectGrace`: the user disconnected but reconnection is still allowed
- `Closed`: grace expired or the session was explicitly closed

## 2. Timeout Design

### General rule

Every Run has `timeout_ms`.

Current default policy:

- `schedule`: `timeout_ms = 0`
- `webhook`: `timeout_ms = 0`
- `system`: `timeout_ms = 0`
- `session`: `timeout_ms = disconnect_grace_ms`

Explanation:

- `0` means “the host does not proactively terminate because of timeout at the current stage”.
- For `session`, timeout should not be interpreted as a classic function-call duration limit; it should be tied to the disconnect grace lifecycle.

### Session-specific rule

Two fields are recommended:

- `session_disconnect_grace_ms`
- `session_idle_timeout_ms`

The minimal current-stage version only needs:

- when the client disconnects, the session enters `DisconnectGrace`
- if no reconnection happens within `grace_ms`, the session is closed and the system terminates the associated run so that the run and connection end together

Note:

- The current decision is: when session disconnect grace expires, both the run and the connection are terminated.
- If the system later needs “disconnect but keep run alive” behavior for certain agent types, it should be introduced as an explicit strategy rather than as the default behavior.

## 3. Trigger-to-Run Dispatch Rules

### TriggerRecord

Recommended normalized TriggerRecord:

- `trigger_id`
- `agent_id`
- `source`
- `session_id?`
- `payload_ref?`
- `headers`
- `metadata`
- `created_at_ms`
- `requested_timeout_ms`
- `target_function = main`
- `call_kind = trigger_main`

### Scheduling algorithm

Recommended current-stage rules:

1. find healthy instances for the agent;
2. filter out all `Busy / Draining / Starting / Error` instances;
3. keep only instances without an in-flight run;
4. if any Ready instance exists, choose one;
5. if no Ready instance exists, fail the Trigger at the current stage;
6. create a RunRecord and enter the current execution/invocation path with `function_name = main`.

Additional current decision:

- when all instances are Busy, the Trigger fails;
- automatic scale-out remains a future capability and is not part of the default current-stage behavior.

### Why existing running executions should not be the primary reuse target

For this model, `session` should not default to “attach to an existing execution”.

Why:

- an existing execution is only one historical or currently running guest call;
- a user connection is session semantics and should not depend on whether an execution already exists;
- every Trigger should produce its own Run at the current stage.

Therefore the current design no longer keeps a `by execution` attach path:

- user connections always enter through session / endpoint;
- executions remain runtime records and observability objects only;
- debugging and operations inspect execution details instead of directly attaching.

## 4. Function Entry Design

### Current stage

Unified entry:

- `main`

Execution rule:

- every Trigger calls `main`
- the host passes a normalized Trigger envelope

Recommended input envelope:

- `trigger_id`
- `source`
- `session_id`
- `metadata`
- `payload`
- `deadline_ms`

### Future extension

Reserve the following for non-main calls:

- `target_function`
- `call_kind`

Recommended constraints:

- current standard Triggers may only use `target_function = main`
- future remote function calls may use `target_function = <custom>`
- `call_kind = remote_function` bypasses the standard Trigger-source restriction but still obeys the instance Busy rule
- `call_kind = remote_function` additionally requires that the target instance has already completed at least one successful `main` run

## 5. Required Architecture Improvements

The following sections list the required improvements by subsystem.

### A. SMS / control plane

#### Current weakness

- The control plane still overloads many user-entry semantics onto `execution`.
- The endpoint connection path still thinks mainly in terms of “find or create execution” instead of “accept Trigger and wait for Run dispatch”.

#### Recommendation

- Introduce Trigger as a first-class model instead of using execution as the trigger object.
- Introduce Session as a first-class model for connection lifecycle and disconnect grace management.
- Keep `execution`, but weaken it in API/UI semantics into a Run observation object.

#### Minimal new capabilities

- `TriggerRegistry` or `TriggerStore`
- `SessionStore`
- `RunStore` side-by-side with, or mapped onto, the existing `execution index`

### B. Spearlet Manager

#### Current weakness

- `Invocation::submit()` is still closer to “immediately execute a function call” and lacks an explicit normalized Trigger queue layer.
- There is no explicit and uniform `instance busy` / `instance ready` scheduling state.

#### Recommendation

- Add an explicit `SubmitTrigger` -> `RunDispatch` stage.
- Maintain the following inside manager:
  - instance availability for new runs
  - run-to-instance binding
  - session-trigger-specific timeout semantics

#### Minimal implementation change

- add `TriggerWorkItem` before the existing `ExecutionWorkItem`
- convert `TriggerWorkItem -> RunWorkItem(function=main)`
- when dispatching, strictly filter instances whose `current_execution_id` is not empty

### C. Runtime / Wasm layer

#### Current weakness

- The current runtime path calls a function directly for each invocation, but there is no standardized Trigger envelope yet.
- Host-side timeout semantics and session-disconnect semantics are not clearly defined.

#### Recommendation

- Keep runtime function execution, but always encode Trigger context into one host-provided context envelope.
- Define explicit runtime cancellation points and timeout check points.
- Define `timeout_ms = 0` explicitly as “not proactively timed out by the host”.

#### Future extension

- allow `target_function != main`
- allow guest code to inspect `call_kind`
- allow guest code to distinguish `schedule/session/webhook/system`

### D. Endpoint / Console / Session gateway

#### Current weakness

- The endpoint gateway still fundamentally thinks in terms of “reuse or start an execution stream”.
- User connections are too tightly coupled with execution lifecycle.

#### Recommendation

- Make `session_id` the primary public concept.
- A user connection only creates or restores a Session and does not require an execution to exist immediately.
- The first business input from the user should submit a `source=session` Trigger.
- Timeout for session-type runs should be tied to disconnect grace.

#### Minimal migration path

- Keep the current execution stream channel as an internal implementation detail.
- Change the public API/UI semantics to:
  - connect endpoint -> create/open session
  - send message -> submit session trigger -> create run(execution)

Additional decision:

- when session disconnect grace expires, the gateway closes the session and terminates the associated run together.

### E. Observability and storage

#### Current weakness

- Logs, artifacts, and status queries are currently centered almost entirely around execution.
- Trigger history and Session lifecycle history are missing.

#### Recommendation

- add Trigger history queries
- add Session lifecycle queries
- keep Run/Execution log and artifact queries

Recommended relations:

- Session -> many Triggers
- Trigger -> one Run
- Run -> logs / artifacts / captures

## 6. Recommended Data Model

### SessionRecord

- `session_id`
- `agent_id`
- `status`
- `connected_client_count`
- `opened_at_ms`
- `last_client_disconnect_at_ms`
- `disconnect_grace_ms`
- `closed_at_ms`
- `metadata`

### TriggerRecord

- `trigger_id`
- `agent_id`
- `source`
- `session_id?`
- `target_function`
- `call_kind`
- `payload_ref`
- `headers`
- `metadata`
- `requested_timeout_ms`
- `status`
- `created_at_ms`

### RunRecord

- `run_id`
- `trigger_id`
- `agent_id`
- `instance_id`
- `target_function`
- `status`
- `started_at_ms`
- `completed_at_ms`
- `timeout_ms`
- `cancel_reason`
- `metadata`

Compatibility mapping:

- `run_id` can map directly to `execution_id` at the current stage
- `RunRecord` can evolve on top of the existing execution store

## 7. API Recommendations

### Public API

#### Session API

- `POST /agent-sessions`
- `GET /agent-sessions/{session_id}`
- `DELETE /agent-sessions/{session_id}`
- `POST /agent-sessions/{session_id}/inputs`

Semantics:

- create/close a session
- send session input that triggers a `source=session` Trigger

#### Trigger API

- `POST /agents/{agent_id}/triggers`
- `GET /triggers/{trigger_id}`

Request body:

- `source`
- `payload`
- `session_id?`
- `timeout_ms?`
- `metadata`

#### Run API

- `GET /runs/{run_id}`
- `GET /runs/{run_id}/logs`
- `GET /runs/{run_id}/artifacts`

### Internal API

Recommended internal gRPC semantics:

- `SubmitTrigger`
- `CancelRun`
- `OpenSession`
- `CloseSession`
- `DispatchFunction` (future extension)

At the current stage, `SubmitTrigger` may still reuse the existing invoke path internally, but the request should clearly include:

- `source`
- `target_function`
- `call_kind`
- `session_id`
- `timeout_ms`

## 8. Migration Plan

### Phase 1: clarify semantics without rewriting the execution path

- add Trigger and Session documentation and protocol fields
- make external entry points distinguish Session and Run
- keep reusing the current `execution` as the Run carrier
- map all Triggers to `function_name = main`

### Phase 2: make Trigger / Session explicit in the control plane

- add SessionStore and TriggerStore
- move UI from “execution as entry” to “session/trigger as entry”
- change endpoint gateway from “reuse execution” to “create session, submit trigger”

The first Phase B slice has now landed:

- SMS `endpoint_gateway` now creates an explicit `session` record for each user-facing WebSocket connection and marks it closed when the connection ends.
- Every time the gateway actually submits a `main` call, it creates an explicit `trigger` record and updates that trigger when the execution is bound or when submission fails.
- A single gateway session currently binds to exactly one execution: the session establishes that execution immediately when the WebSocket session starts, then reuses the same execution for every later stream instead of selecting or creating a second execution.
- Connect admission now distinguishes explicit failure classes: `NO_IDLE_INSTANCE` means the task has no idle instance left, `NO_READY_NODE` means idle capacity exists in the index but no reachable ready node backs it, and index/node lookup failures surface as separate gateway error codes.
- `SessionStore / TriggerStore` now record a structured `failure_class`; for example, session-establishment `1013 upstream unavailable`, trigger submit failures, and session close reasons all land in the same shared failure taxonomy instead of remaining plain strings only.
- SMS now exposes a minimal read surface: `/api/v1/tasks/{task_id}/gateway-sessions` and `/api/v1/tasks/{task_id}/gateway-triggers` return structured session/trigger snapshots directly, support lightweight filtering by status, endpoint, or session_id, and now expose `has_more + next_page_token` so large runtime views are no longer silently truncated at the handler limit.
- Those gateway runtime list APIs now also surface retention metadata: `retention_limited`, `evicted_before_created_at_ms`, and `retention_limit`. This makes it explicit when the bounded in-memory read model has already evicted older records instead of letting the hot view masquerade as complete history.
- SMS also exposes `GET /api/v1/tasks/{task_id}/gateway-sessions/{session_id}` as an aggregated view that returns the session snapshot together with its related trigger list in one read, and that trigger list now follows the same explicit cursor-pagination contract plus the same retention metadata instead of silently dropping records beyond the first page.
- The instance execution history list now follows the same rule: `ListInstanceExecutions` over the bounded per-instance hot index returns `retention_limited`, `evicted_before_started_at_ms`, and `retention_limit`, so callers can tell when the "recent executions" view has already dropped older history beyond the retention window.
- The current `trigger` record now treats `session_id` as optional: `source=session` triggers keep an explicit session link, while `schedule / webhook / system` triggers no longer need a synthetic session just to enter the model.
- SMS now wires the smallest explicit `system trigger` entry point: `POST /api/v1/tasks/{task_id}/gateway-triggers/system` submits one `main` run while reusing the same idle-instance-first admission, shared failure taxonomy, and trigger read model as session triggers.
- SMS now also wires the smallest explicit `schedule trigger` entry point: `POST /api/v1/tasks/{task_id}/gateway-triggers/schedule` reuses the same detached-trigger submission flow, so both `system / schedule` can enter the unified trigger model without a session.
- SMS now also wires the smallest explicit `webhook trigger` entry point: `POST /api/v1/tasks/{task_id}/gateway-triggers/webhook` reuses the same detached-trigger submission flow, so `system / schedule / webhook` can all enter the unified trigger model without a session.
- The `endpoint_gateway` session path now also calls the same `submit_gateway_trigger_for_task(...)` entry point directly; `session / system / schedule / webhook` therefore share one trigger-submission main path, and the session side no longer keeps a separate wrapper submit helper.
- At this point, the first Phase B trigger-source surface is closed: `session / system / schedule / webhook` all have real entry points and converge on the same trigger-submission main path.
- The first Phase 3 slice has also started to land: explicit detached-trigger endpoints now accept an optional JSON `target_function`, so `system / schedule / webhook` are no longer hard-coded to the default entry only; when omitted, the current default-entry behavior remains unchanged.
- At the same time, trigger records and related APIs/read models now start to expose an explicit `call_kind`: default-entry calls are marked as `default_entry`, while explicit non-default function calls are marked as `remote_function`. This avoids inferring the semantics only from a bare `function_name` as Phase 3 expands further.
- The current strategy is also now enforced in code: `session` triggers still allow `default_entry` only, while explicit `remote_function` is currently exposed only to detached triggers (`system / schedule / webhook`). This keeps the first non-main-function slice on cleaner, session-free entry points before the session protocol is expanded.
- In addition, the execution prerequisite for `remote_function` remains explicit: related submit responses, read models, and invoke metadata mark `requires_bootstrapped_instance = true`, meaning the call logically expects a target instance that has already completed one successful default-entry/boot run.
- That admission no longer infers boot readiness by scanning execution history. Instead, it now reads the instance's own `bootstrapped` state from the bounded active-instance index, so the main path no longer depends on a history read model that can be trimmed or paged away.
- `Instance / InstanceSummary` now carry an explicit `bootstrapped` field: a successful default-entry completion updates that primary instance state, and `remote_function` admission depends on that state bit instead of replaying historical executions.
- This first `SessionStore / TriggerStore` slice remains in-memory and gateway-local, but it now has per-task and global capacity bounds with terminal-record eviction, so auxiliary read models cannot grow without limit and crowd out the main path.
- Those bounds are no longer only hard-coded module constants: runtime now reads explicit capacity settings from `gateway_read_model.session_trigger_store` and normalizes them during config loading so every bound stays at least `1` and each global cap is never smaller than its corresponding per-task cap; the environment overrides are `SMS_GATEWAY_READ_MODEL_MAX_SESSIONS_PER_TASK`, `SMS_GATEWAY_READ_MODEL_MAX_TRIGGERS_PER_TASK`, `SMS_GATEWAY_READ_MODEL_MAX_SESSIONS_TOTAL`, and `SMS_GATEWAY_READ_MODEL_MAX_TRIGGERS_TOTAL`.
- At the same time, the task active-instance projection no longer silently truncates the active set, and task-scoped instance scans no longer rely on a fixed page-count ceiling; they now continue until `next_page_token` is empty and fail explicitly if pagination stops making progress.
- The index projector also no longer advances checkpoints after projection failures or live-subscription lag; it keeps the prior checkpoint and replays from there so the main path does not keep trusting a derived index with known gaps.
- The same bounded-hardening rule now applies to lower-level auxiliary state as well: `UnifiedEventBus` no longer keeps a live sender around for streams with no subscribers, and its in-memory `seq` counter cache is now bounded and idle-evictable. KV remains the source of truth, but resource-ID fanout no longer implies unbounded auxiliary in-process growth.
- The default `index_kv` selection is now tightened as well: when SMS does not explicitly configure `index_kv`, runtime now prefers the main database's supported persistent KV backend and derives a separate `events_kv` path instead of falling straight back to `memory`. That keeps the authoritative instance/execution index records out of process memory by default.
- The environment override path is tightened in the same direction: setting only `SMS_INDEX_KV_PATH` now inherits the main database backend when it is persistent, and SMS rejects the configuration when the main database is still `memory`, instead of constructing a misleading `memory + path` index KV config.
- Runtime store selection is now tightened further: explicitly unsupported `index_kv` backends, unsupported database backends for default `index_kv`/`metadata_kv`, and `metadata_kv` creation failures no longer silently degrade to process memory. SMS now fails fast unless the operator explicitly chose `memory`.
- Task definitions themselves are now hardened in the same direction: SMS persists authoritative `Task` snapshots into a dedicated KV-backed repository, then restores those snapshots into `TaskService` before startup orphan cleanup and stale-running reconciliation. That keeps task/endpoint ownership from disappearing across SMS restarts just because the control plane process restarted.
- Task write paths now follow the same write-through rule: register, update, delete-mark, complete-delete, and unregister all update the in-memory `TaskService` view together with the durable task snapshot repository, and they roll back the in-memory mutation if the durable write fails. The control plane therefore avoids "memory says success, durable state says old value" splits on the task main path.
- The same repo-first rule now extends to control-plane reads: durable task snapshots now back `get_task`, `list_tasks`, and `resolve_endpoint`, while stale-running reconciliation, orphan-instance cleanup, task mailbox validation, and full task-assignment reconciliation also read durable task state instead of trusting the in-memory cache as the only authority.
- Web Admin now consumes the new read surface directly on the task/instance detail pages: Task Detail shows a `Gateway sessions` + `Recent triggers` runtime panel plus a per-session detail inspector, and Instance Detail now warns when the `recent executions` list is only a bounded hot view by surfacing the new retention metadata instead of silently implying complete history.
- SPEAR Console now follows the same endpoint/session-first model more consistently: its Inspector shows recent gateway sessions, trigger activity, retention hints, and a deep link into the full Admin runtime inspector, while the remaining execution-first connect copy has been removed from the chat surface.

### Phase 3: extend to non-main function execution

- add support for `target_function != main`
- introduce `call_kind = remote_function`
- support cross-spearlet non-main function requests while still obeying the instance Busy rule

### Phase 4: decide whether to introduce a boot/dispatch split guest model

If “every Trigger reruns `main`” becomes insufficient later, move to the next stage:

- `main` becomes boot-only
- Triggers start calling `dispatch_*` or `handle_event`

This phase should not be forced now.

## 9. Recommended Current Implementation Policy

Given the current constraints, the recommended rules are:

1. unify Trigger sources as `schedule / session / webhook / system`
2. every Trigger currently runs `main`
3. every Trigger produces a Run
4. Run continues to map to execution for now
5. new Triggers are assigned only to instances without an in-flight execution
6. all non-session Triggers default to `timeout_ms = 0`
7. session Trigger timeout is tied to disconnect grace
8. Session connection and Run are separated
9. remove the `by execution` connection entrypoint entirely
10. `target_function` and `call_kind` are reserved for future non-main function execution
11. when all instances are Busy, the Trigger fails and the system does not auto-scale at the current stage
12. future non-main function calls require the target instance to have already completed one successful `main`

The Phase A behavior already converged in the current implementation is:

- SMS `endpoint_gateway` checks whether the task still has any idle instance during handshake; if all instances are busy, it fails immediately and no longer reuses an existing running execution for a new connection.
- During later stream binding, the endpoint gateway only reuses upstream executions created by the current gateway session and no longer attaches to unrelated running executions under the same task.

### Remaining Implementation Tasks (2026-12-15)

The following items are still intentionally left as implementation work and should be tracked explicitly:

- Session/Run decoupling is not fully implemented yet. A gateway session still creates and binds
  one upstream execution early, instead of allowing a pure Session to exist before the first
  business Trigger materializes a Run.
- There is still no explicit `RunStore` / `RunRecord` first-class model. The current runtime
  continues to use `execution` as the internal carrier and query anchor for run-like state.
- The full Session/Run/Trigger state machines are not implemented yet. Current records are still
  much flatter than the target model, and do not yet expose explicit states such as
  `DisconnectGrace`, `WaitingForInstance`, `Running`, or `Completed`.
- Session disconnect grace and session idle timeout semantics are not implemented yet. Current
  disconnect handling is still much closer to immediate client unregister + session close than to
  the documented grace-managed lifecycle.
- The explicit internal API shape discussed in this document is not implemented yet. There is no
  first-class `OpenSession` / `CloseSession` / `SubmitTrigger` / `DispatchFunction` service layer
  separate from the current gateway and invoke paths.
- The public API is still task-scoped gateway runtime read APIs, not the fuller resource model
  suggested here, such as first-class `/agent-sessions`, `/runs/{run_id}`, and
  `/triggers/{trigger_id}` style endpoints.

## 10. Open Questions

Decisions already locked in:

- all Trigger types run `main` at the current stage
- when session disconnect grace expires, both the run and the connection are terminated
- when all instances are Busy, the Trigger fails; automatic scale-out is deferred to a future stage
- future non-main function calls require the instance to have already completed one successful `main`

Questions still open for later discussion:

- Should `system` be split further into `system.lifecycle / system.reconcile / system.recovery`?
- When the Busy-fail policy later evolves into automatic scale-out, what is the boundary between immediate failure and waiting for scale-out?

## Conclusion

The most stable direction is not to keep forcing the platform into a pure FaaS shape. The stable direction is:

- model triggers uniformly as Trigger
- model connections uniformly as Session
- model one guest call uniformly as Run
- keep Instance as a long-lived, non-reentrant host

Under that model, the current stage can cleanly keep all of the following:

- every Trigger runs `main`
- every new Trigger is assigned only to an idle instance
- timeout defaults to `0`, except session-type runs which use disconnect grace
- `execution` continues as the internal Run carrier
- future same-instance non-main function execution remains a natural extension

This keeps the current implementation usable while leaving a clear evolution path toward a more mature agent runtime model.
