# Instance retirement and task deletion

[中文](instance-retirement-design-zh.md) · Status: implementation in progress.

`ReportInstance` now carries a sequenced `InstanceObservation`. `RetireInstance`
binds a confirmed stop to the task, node and instance, independent of node clocks.
Executions no longer create members or refresh their heartbeat. Deploy SMS and
Spearlet together. The new instance-record format requires a fresh instance index
or explicit offline conversion. Do not discard the shared execution archive, logs
or user volumes. The problem description below refers to the previous implementation.

## Problem and decision

After a native stop, the [node controller](../src/spearlet/execution/manager/instance_controller.rs) reports `Stopped` asynchronously and then requests deletion of the same instance synchronously. The [reporter](../src/spearlet/execution/sms_reporter.rs) does not check `accepted`. The [instance index](../src/sms/instance_execution_index/instances.rs) accepts a report at or after the tombstone timestamp and removes the tombstone. The [execution index](../src/sms/instance_execution_index/executions.rs) can also synthesize a missing instance. Changing `>` to `>=` alone cannot prevent resurrection.

[Task finalization](../src/sms/tasks/lifecycle/finalize.rs) waits for fresh instances, whereas the [health overview](../src/sms/instance_overview.rs) enumerates persisted instances. Completion of the former does not clean the latter. These are source-level observations, not a claim about message ordering in a particular Docker run.

**Decision: one runtime incarnation has one non-reusable instance ID. The node alone reports runtime phase; SMS alone commits membership.** Keep the node retirement lock, index batch commits, task deletion cleanup marker and periodic reconciliation. No event bus, new database, distributed transaction or parallel compatibility protocol.

## Removing old write paths is a completion criterion

This is not a wrapper around `set_status` or `upsert`. The following boundaries replace the old entry points.

| Boundary | Representation or entry point to keep | Capability to remove |
|---|---|---|
| Node lifecycle | Private `Phase = Starting / Serving / Stopping / Stopped`; transitions take readiness, retirement intent or runtime stop evidence. `Serving` means available for service. Read activity from bound executions and health from health observations. `Idle/Running` are display labels, not different stop phases. | Public `TaskInstance::set_status`, phase overrides based on `has_current_execution`, and runtime adapters assigning final phases directly. Adapters report facts, not policy. |
| SMS membership writes | `InstanceRecord = Present(snapshot) / Retired(owner, reason, retired_at)`, one primary key per ID. A private transition function adjudicates `observe` and `retire`; each commit updates the rebuildable task membership index. Below, “tombstone” means a `Retired` record, not a second storage key. | Reading separate instance and tombstone keys and choosing by time, dual `DeleteInstance` and terminal report writes, and general instance snapshot upserts from other modules. |
| Execution and queries | An execution may reference an instance ID not yet observed. Details may say “no instance observation yet.” Queries only read. | `stage_execution_instance`, synthetic instance creation and the dashboard special case that corrects synthetic terminal state. Do not move these branches into another reconciler. |

**Check the boundary under failure.** When a busy node begins retirement, late execution completion may clear the binding but cannot move `Stopping` back to `Serving`. If parent deletion already recorded `Retired(unconfirmed)`, a later stop confirmation from the same owner may enrich stop evidence only. Do not restore membership or change the initial retirement time. Repeated evidence has no side effects; reject a different owner.

**Delivery.** Split implementation into reviewable commits but switch write protocol and storage format in one release, without a permanent compatibility layer. To upgrade a persistent volume, quiesce writes, back up and explicitly convert instance keys and membership indexes. Do not infer confirmed physical stops from ambiguous old data. Without conversion, explicitly require a new instance index; never silently discard executions, logs or user volumes. Beyond the behavioral tests below, verify module visibility: execution cannot write membership, runtime adapters cannot arbitrarily set a phase, and the old APIs are gone. No separate processes or generic state-machine framework in the first version.

## State and arbitration

| Input | SMS behavior |
|---|---|
| First observation | Bind `(task_id, node_uuid, instance_id)` if the parent exists and is not deleting. Ownership is immutable. Use a new ID on recreation or if the original sequence cannot be continued. |
| Starting, idle, running | Allow startup to idle or running and transitions in either direction between idle and running. Increment a per-instance sequence at snapshot creation; accept only higher sequences. Identical content at the same sequence is a duplicate; different content is a conflict. Old and duplicate packets do not renew freshness. |
| Retirement begins | Any nonterminal phase may enter `Terminating`; there is no return to running. A failed health check is not a retirement decision. An execution ID does not override retirement. If native stop fails, keep the phase and retry via the existing node health loop. |
| Confirmed stop | Send exactly one kind of terminal command, `RetireInstance`, only after native stop succeeds. It may close an ID even if startup and stopping reports were lost. SMS writes its tombstone and removes the instance and task membership in one index commit. A duplicate from the same owner returns `AlreadyRetired`. |
| After tombstone | No nonterminal report at any timestamp or sequence can resurrect the ID. Reject changes from another owner. Retirement means removal from current membership: distinguish `runtime_stopped` from `owner_deleted_unconfirmed`; the latter is not a physical stop. Keep tombstones in the first version, with no arbitrary TTL. |

Freshness is a **query predicate**, not a lifecycle transition. Use SMS receipt time of an accepted new observation for freshness; node wall time is diagnostic, not a tie-breaker. Sequence orders reversible idle/running snapshots; an absorbing tombstone handles terminal ordering. These solve different problems.

## Deletion flow

1. **Record intent.** Keep [TaskLifecycle](task-lifecycle-use-case-en.md): write `Deleting`, set desired replicas to zero and withdraw assignments. Successful request means accepted only. Continue to accept observations from registered members so a still-running instance remains visible. Reject new membership during deletion; the node stops late starts according to zero assignment. SMS cannot guarantee that unregistered processes have stopped.
2. **Stop on the node.** `retire_instance` closes execution admission before stopping the runtime. After success send only `RetireInstance`; remove the asynchronous `Stopped` write. Remove the non-runnable instance from scheduling and retain its unacknowledged `(task,node,id)` for retry in the existing health loop. Do not hold a runtime lock across the RPC. Only `Applied` or `AlreadyRetired` is success. Retry timeouts with the same ID; surface ownership conflicts instead of retrying blindly. No durable node queue: losing pending acknowledgements on process crash can lose physical stop evidence.
3. **Finalize in SMS.** Every fresh nonterminal member, including starting and terminating, blocks deletion. Use an index predicate for fresh membership, not the paginated UI request `list_task_instances(limit=1)`. The last confirmed retirement need not wait for heartbeat expiry. The RPC hint and existing periodic loop use the same completion entry point.
4. **Unreachable node.** Keep the existing freshness window as the limit on control-plane waiting; do not promise remote processes have stopped during a partition. Only for a deleting task allow logical deletion once no fresh member remains. Retire residual members as `owner_deleted_unconfirmed`. Stale members of ordinary tasks remain diagnosable. On reconnect, reconcile excess instances against current assignments, not cached assignments. Resources requiring proof of physical stop must not rely on logical deletion.
5. **Prevent concurrent resurrection.** With the existing single SMS writer, hold the task registry read lock through durable parent validation and instance index commit on report. Hold its write lock when rechecking fresh membership and durably deleting the task. Always acquire task before index, never the reverse; no node RPC under either lock. Use the existing durable cleanup marker to retire all remaining task members, including stale ones, handle instance mailboxes and complete existing cleanup before clearing the marker. Retry forward on failure. Disallow task ID reuse while cleanup is pending. No cross-repository transaction.

## Modules and read models

- **Spearlet:** keep physical stop in `instance_controller` and transport in `SmsReporter`. Local status mapping must not infer stopping or stopped from `Unhealthy`, `Error`, or an execution ID.
- The WASM backend stops per-instance resources; the shared runtime emits the stopped event after the backend returns successfully.
- **SMS:** put a small transition function in `instance_execution_index/instances.rs`: previous record and command in, apply/duplicate/reject out. The existing commit layer persists the decision. `TaskLifecycle` decides task deletion eligibility; it does not simulate runtime state.
- **Executions:** write execution facts, recent executions and history only. Never synthesize instances or advance their revision or heartbeat. An execution received first is visible in history but does not count as an instance. Keep execution finalization in `running_execution_reconciler`: do not write `Failed` solely on deletion intent. Prefer actual terminal outcomes; reconcile with an explicit reason only when evidence can no longer be obtained. Late `Running` cannot overwrite a terminal execution.
- **Queries:** overview and drill-down share one population: existing parent (including deleting) and non-retired member. Then classify by phase and freshness. The task action list may show the fresh subset, explicitly labeled active instances. Read the set of existing parents once per overview, not per instance; orphan rows stay hidden even during recovery before cleanup finishes. Query execution history by execution, task or instance ID independently of current membership.

## Rollout and acceptance

First implement the transition table and protocol in the index and remove execution-side instance writes. Then switch the node to the single acknowledgement path. Finally connect task finalization and queries. Deploy SMS and Spearlet as one release; no dual writes. These are acceptance criteria, not tests already executed:

| Scenario | Required observation |
|---|---|
| Stop and old report arrive in either order, same millisecond or skewed clock; acknowledgement lost | Tombstone only, no current member; repeat confirmation succeeds; a different owner cannot retire the instance. |
| Native stop fails, or node crashes between stop and acknowledgement | The first remains terminating and retries. The second must not claim a confirmed stop; task deletion may finish by the unreachable-node rule. |
| Ordinary task goes stale, recovers, or receives a replay | Stale is diagnostic only. A new sequence restores freshness; replay does not. A terminating instance cannot return to running. |
| Two nodes, multiple replicas, report/admission races with deletion | Any fresh member blocks completion. Last acknowledgement avoids the expiry wait. No admission after parent deletion. |
| Restart after durable task removal, during member or mailbox cleanup | No orphans in the overview; marker drives recovery; repeated cleanup has no extra effects. Exercise the same invariants on Memory and RocksDB. |
| Late execution start/completion and history reads | No new current instance or heartbeat; deletion intent does not replace the real execution result; history and logs remain readable. |

Run two Docker checks: delete a live task with its node online and observe disappearance after stop acknowledgement; repeat with the node unreachable and observe stale membership within the window, then logical deletion without a confirmed-stop claim. Do not erase volumes to pass either check.
