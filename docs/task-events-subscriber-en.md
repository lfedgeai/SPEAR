# Task State Reconciliation

[中文](task-events-subscriber-zh.md) · [Assignment reconciliation](assignment-reconciliation-en.md)

## Scope

`TaskStateReconciler` replaces the Spearlet Task event subscriber and durable cursor. Correct cleanup depends on SMS authoritative Task state, not delivery of an individual event. No broker, new RPC, tombstone store, or compatibility subscriber is introduced.

New Tasks are materialized on demand by existing assignment and invocation paths, not broadcast to every Spearlet. This change does not add live Task configuration replacement.

## Read and Cleanup

With SMS connectivity enabled, the existing `ControllerGroup` starts lifecycle reconciliation immediately and every 15 seconds, independently of assignment polling and event transport.

1. Enumerate local SMS-owned Tasks (`InvocationType::ExistingTask`); temporary `NewTask` invocations are excluded.
2. Call existing `TaskService.GetTask` with a 5-second read timeout.
3. Preserve local state on RPC errors, timeouts, missing payloads, mismatched IDs, unknown status, or contradictory responses.
4. Only a valid `Deleting` snapshot or `found=false, item=None` response authorizes full runtime cleanup.
5. Reuse `delete_task_runtime`: drain/destroy instances, remove the local Task and its artifact membership, clear replica targets, then send the existing best-effort deletion acknowledgment.

A failed Task does not block checks for other Tasks. Incomplete cleanup remains retryable on subsequent polls. Local Tasks absent from the manager are not recreated by lifecycle checks.

Zero replicas alone are not deletion. Lifecycle queries share the assignment synchronization mutex; full cleanup shares the per-Task replica lock. Stopping Tasks cannot scale up through replica reconciliation.

The existing `ReconcileTaskAssignmentsNow` hint checks lifecycle state before assignment state. A lifecycle read failure fails that hint; independent assignment polling still runs.

## SMS Completion

The existing SMS assignment reconciliation loop also scans persisted Task snapshots for `Deleting` and retries `complete_task_deletion_inner`. Active instance records defer completion. Once eligible, the existing finalizer releases object consumers, removes Task snapshot/operational state, orphans mailbox state, and removes assignments.

This persisted deletion intent survives lost acknowledgments and SMS restart without a separate retry queue. Failed instance deregistration still relies on existing instance expiry/reconciliation; this change does not introduce a multi-node acknowledgment protocol.

## Limits and Deployment

- Polling is sequential and 15 seconds is not a convergence SLA. Shutdown stops future rounds and lets the current round finish; the synchronous controller API does not await a join.
- Public Task/Instance/Execution event publishing and subscription are removed; see [public event transport retirement](event-transport-retirement-en.md). Index commits remain explicit and atomic.
- Spearlet no longer reads or writes `task_events_cursor_{node_uuid}.json`. Existing cursor files, databases, buckets, and data volumes are not deleted automatically.
- Deploy matching SMS and Spearlet versions; no mixed-version compatibility layer is retained.

## Code and Tests

- [Lifecycle controller](../src/spearlet/task_sync.rs) and [controller tests](../src/spearlet/task_sync/tests.rs): immediate polling, shutdown, and operation without EventsService.
- [Authoritative read](../src/spearlet/execution/manager/task_sync.rs).
- [Real RPC tests](../src/spearlet/execution/manager/task_sync_tests.rs): full cleanup, missing versus live zero-replica Tasks, malformed/error/timeout preservation, failure isolation, and temporary Task exclusion.
- [Materialization and cleanup tests](../src/spearlet/task_sync_materialization_tests.rs): retain artifact identity and removal assertions from the former subscriber tests.
- [SMS periodic completion tests](../src/sms/task_assignment_rpc/tests.rs): active instances defer deletion, then periodic reconciliation completes without an acknowledgment RPC.
- [Persisted deletion restart tests](../src/sms/task_status_test.rs): deleting snapshots remain non-routable after reopening storage.
