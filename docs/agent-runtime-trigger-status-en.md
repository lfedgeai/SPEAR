# Agent Runtime Trigger Module Status and Follow-up Plan

## Purpose

This document records the current delivery status of the Agent Runtime Trigger Module, clarifies what is already considered complete, and separates non-blocking long-term cleanup from immediate ship criteria.

It is intended to answer three questions clearly:

- what is already implemented and verified;
- what is still incomplete but no longer blocks module delivery;
- what should be treated as the next long-term refactor backlog.

Related documents:

- [agent-runtime-trigger-model-en.md](./agent-runtime-trigger-model-en.md)
- [endpoint-gateway-design-en.md](./endpoint-gateway-design-en.md)
- [task-execution-model-en.md](./task-execution-model-en.md)
- [spear-console-overview-en.md](./spear-console-overview-en.md)

## Current Phase

The module should now be treated as:

- `Phase 1 - 4`: complete
- `Phase 5`: materially complete, including the major correctness and operability closure items
- current state: effectively in a `Phase 6` style stabilization and long-term cleanup stage rather than a delivery-blocking implementation stage

Practical interpretation:

- the module is already in a shippable state;
- remaining work is mostly about deeper boundary cleanup and longer-term model simplification;
- the remaining backlog should not be confused with immediate release blockers.

## Delivery Status

### Overall assessment

- backend core semantics: `about 90% complete`
- end-to-end product completion for this module: `about 85% complete`
- ship readiness for the main module objective: `yes`

### Why it is considered shippable

The most important correctness and operability risks have already been closed:

- trigger/session/runtime read models are explicit rather than silently truncated;
- bounded hot views now expose pagination and retention metadata instead of pretending to be full history;
- task snapshots are durable and restored during SMS startup;
- task write paths follow write-through persistence with rollback on durable-write failure;
- Admin UI already consumes the gateway runtime read surface;
- Console now exposes lightweight runtime inspection instead of only local connection state;
- regression coverage has been refreshed and `make test` is green.

## Completed Scope

### 1. Trigger and session model unification

Completed:

- session, schedule, webhook, and system paths now converge on a normalized trigger model;
- session-bound and detached triggers share the same main execution semantics;
- detached trigger metadata now carries explicit target-function and call-kind semantics;
- remote-function admission and bootstrapped-instance prerequisites are enforced.

### 2. Bounded runtime views made explicit

Completed:

- gateway session lists expose pagination metadata;
- gateway trigger lists expose pagination metadata;
- gateway session detail views expose pagination metadata;
- recent execution views now surface retention-limited state and eviction watermark metadata;
- bounded hot views are no longer silently presented as complete history.

### 3. Task authority hardened

Completed:

- task snapshots are persisted in a durable KV-backed repository;
- SMS startup restores persisted task snapshots before cleanup and reconciliation;
- restore now also kicks off a non-blocking task dependency validation sweep that writes a durable `TaskOperationalState` read model;
- task register, update, delete-mark, unregister, and complete-delete use write-through persistence;
- in-memory task mutations roll back if durable writes fail;
- durable task reads now back `get_task`, `list_tasks`, and `resolve_endpoint`;
- `GetTask` and `ListTasks` now return a `TaskView` read model that binds `Task` and `TaskOperationalState` together instead of relying on parallel-array alignment;
- `ResolveEndpoint` now returns a `TaskResolution` read model with explicit `matched` and `routable` semantics, so “endpoint missing” and “task matched but currently blocked” are no longer overloaded into the same boolean;
- Admin HTTP task list/detail responses and public task HTTP responses now mirror the same `operational_state` payload instead of dropping restore diagnostics outside gRPC;
- `resolve_endpoint` and placement now treat `readiness = BLOCKED` as non-routable and non-placeable without mutating user-facing lifecycle intent;
- endpoint ownership is also persisted through a durable endpoint index.

### 4. Control-plane reads no longer rely only on in-memory task state

Completed:

- stale-running reconciliation now reads durable task state;
- orphan-instance cleanup now reads durable task state;
- task mailbox validation now reads durable task state;
- full task-assignment reconciliation now reads durable task state.

The in-memory `TaskRegistry` retains records and endpoint reservations, while durable snapshots are the control-plane query source. It is not an evicting cache.
- `SmsServiceImpl` now groups the Task registry, snapshot repository, and operational-state collaborators under one task-domain context so the service surface is easier to read and reason about.
- P1.3 names the component `TaskRegistry` in `sms/tasks/registry.rs`; the old alias and module entry point are removed. `TaskQueries` owns queries; pure filtering lives in `sms/tasks/query_filter.rs`.
- the remaining projection-side list/filter passthrough has now been removed as well, so list query tests live with `tasks/query_filter` and `TaskRegistry` keeps only in-memory state/index responsibilities.
- task-scoped admin/runtime query helpers now also share one `GetTaskResponse -> task exists` check in `query_support`, so the `TaskView`-based read model is unwrapped consistently instead of repeating the same guard logic in multiple call sites.
- endpoint normalization, uniqueness validation, and stale-endpoint release rules are now shared by `TaskRegistry` and `TaskRepository` through a common `task_indexing` helper module, and durable task snapshots now persist canonical endpoint values as well.
- SMS uses one concrete `TaskRepository` for current Task records, endpoint indexes, and deletion cleanup markers. The old KV-specific name and snapshot alias are removed; no trait or compatibility wrapper is added, and storage keys and encoding remain unchanged.
- endpoint-driven task reads are now also funneled through a shared `task_lookup` helper contract, so projection and snapshot repository each only provide index/task-loading primitives while the actual `resolve_task_by_endpoint` / `resolve_routable_task_by_endpoint` semantics live in one place.
- Runtime, mailbox, and reconciliation handles use `task_registry` and `task_repository` to distinguish in-memory coordination from record persistence. A stored Task is its current record, not a historical version.
- Constructors use `TaskRegistry::new()`; the generated `TaskService` protocol name is unchanged, without a business compatibility alias.

### 4.1 Restore dependency readiness closure

Completed:

- lifecycle `Task.status` remains the desired/observed task lifecycle state and is no longer overloaded to represent missing dependencies;
- restore-time dependency problems are represented through `TaskOperationalState` with explicit `readiness`, `failure_class`, `message`, and `details`;
- the current validation sweep covers object-backed executables, `file://` executable paths, and explicit credential references carried by task config/metadata conventions;
- blocked restore results do not silently rewrite the task into `INACTIVE`; they preserve lifecycle intent while preventing routing and placement.

### 5. Admin UI delivery surface

Completed:

- Task Detail shows gateway sessions;
- Task Detail shows recent triggers;
- Task Detail shows per-session runtime inspection;
- Task Detail now also shows task operational readiness, failure class, validation message, and bootstrap-blocked diagnostics;
- SMS HTTP gateway and Web Admin now share one process-level `SessionTriggerStore`, so Docker and multi-listener deployments no longer lose gateway session/trigger visibility between the write path and the Admin read path;
- SMS HTTP gateway and Web Admin share a process-level `ExecutionStreamRegistry`. It registers a connection's exclusive hub by execution ID; it does not lend or reuse idle executions. Dropping the connection binding removes its registration.
- SMS startup now creates an explicit `SmsProcessSharedState`, so listener-shared control-plane memory such as task assignments, backend snapshots, and placement penalty state is wired at the composition root instead of being hidden inside `SmsServiceImpl::new`;
- Instance Detail shows recent-execution retention hints;
- runtime drill-down paths from task/session/trigger to execution details are available.

### 6. Console delivery surface

Completed:

- Console Inspector now shows recent gateway sessions;
- Console Inspector now shows selected-session trigger activity;
- Console Inspector now shows retention hints for bounded runtime views;
- Console Inspector links to the full Admin runtime inspector;
- old execution-first connection copy has been removed from the main chat empty state.

### 7. Regression closure

Completed:

- fail-fast KV selection regressions were fixed in tests and fixtures;
- `epoll`/`HUP` close-path regressions were fixed;
- synthetic instance projection drift after terminal executions was fixed;
- Wasmi timeout assertion drift was aligned with surfaced API behavior;
- full `make test` passes.

## What Is No Longer Blocking

The following items still exist, but they should now be treated as non-blocking follow-up work rather than required closure before calling the module complete.

### 1. Deeper execution-id boundary cleanup

Status:

- still worth doing
- not required for current delivery

Reason:

- `execution_id` is still a valid internal runtime identity;
- the remaining issue is mainly that some lower-level stream and binding surfaces still leak that identity too far upward.

### 2. Further Task storage encapsulation

Status:

- still worth doing
- not required for current delivery

Reason:

- the highest-risk authority problem is already fixed;
- what remains is a cleaner long-term split between durable repository, cache/projection, and RPC/application orchestration.

### 3. Session-upstream and stream-handle abstraction cleanup

Status:

- long-term design improvement
- not required for current delivery

Reason:

- the current endpoint/session-first model is already operational;
- remaining work is about better internal abstraction, not correcting a broken product behavior.

## Long-term Backlog

### Must keep in backlog

- reduce remaining network-boundary exposure of `execution_id`
- replace execution-bound stream routing with session/upstream handle style indirection where appropriate
- continue repository encapsulation beyond the completed TaskRegistry and TaskQueries boundaries
- preserve the completed `task_rpc` adapter-only boundary
- continue separating session identity, trigger identity, and execution identity more explicitly

### Good next candidates

- introduce a dedicated session/upstream binding abstraction instead of reusing execution identity in low-level stream plumbing
- replace `current_execution_id` empty/non-empty semantics with a more structured active-run reference
- reduce remaining cross-layer coupling in gateway/runtime observability responses
- add more focused contract tests around session/runtime drill-down behavior

### Optional polish

- enrich Console Inspector with deeper session fields only if product users actually need them
- add a more explicit status dashboard document that aggregates runtime retention policies across task/session/execution views

## Ship Criteria

The module should be considered complete for the current milestone when all of the following are true:

- task authority survives SMS restarts;
- trigger/session/runtime read models are explicit and honest about bounded retention;
- Admin and Console both expose enough runtime visibility for debugging;
- trigger/session paths behave consistently with the endpoint/session-first model;
- regression tests are green.

Those criteria are now satisfied.

## Final Conclusion

The Agent Runtime Trigger Module should now be considered:

- functionally complete for the current milestone;
- operationally observable in both Admin and Console;
- materially hardened against the major correctness issues that previously blocked confidence;
- still open to deeper long-term refactoring, but no longer waiting on those refactors before being called complete.
