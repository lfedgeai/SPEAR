# Assignment State Reconciliation

[中文](assignment-reconciliation-zh.md) · [Architecture roadmap](architecture-modularity-roadmap-en.md)

## Scope

This first event-mechanism consolidation batch handles Task replica assignments only. It adds no message broker, subscription protocol, generic notification framework, or legacy interface compatibility layer.

SMS `TaskAssignmentService` holds in-memory assignments derived from Tasks and nodes; this batch adds no persistent Assignment database. Spearlet uses successful complete node snapshots as desired state instead of replaying assignment events.

## Call Flow

```text
SMS updates assignment state
  -> sends ReconcileTaskAssignmentsNow to added, updated, and removed placement nodes
  -> Spearlet calls ListNodeTaskAssignments
  -> validates the complete response
  -> applies desired replica counts

Spearlet queries immediately on startup, then independently every 15 seconds
  -> uses the same reconciliation entry point as immediate requests
```

- The immediate RPC is a best-effort acceleration hint, with a 3-second connection timeout and a 5-second call timeout. Failures are logged without rolling back committed assignments.
- Polling does not depend on `EventsService`, successful subscriptions, durable logs, cursors, or replay. Subsequent polls repair missed hints; this is not a strict 15-second convergence SLA.
- Assignment reads have a 10-second timeout. Failed or timed-out reads preserve existing targets and are never treated as empty snapshots. This timeout does not cover application, avoiding cancellation halfway through mutation.
- Periodic and immediate reconciliation share a mutex covering both fetching and applying, preventing interleaved SMS responses from overwriting targets.
- Every response entry must match the requested node, contain a nonblank Task ID, and have a unique Task ID. Validation finishes before any application.
- Local Tasks absent from a successful complete snapshot have a zero target; Task-filtered immediate reconciliation applies only that Task. Repeated snapshots must not duplicate existing replicas.
- The process starts `TaskAssignmentReconciler` through `ControllerGroup`. Shutdown stops subsequent polls and lets the current iteration finish; `RunningControllers::shutdown` joins all controllers. Exceeding the process deadline is an error.

## Removal and Deployment

Removing assignments also notifies their former nodes. A zero target scales replicas down; it does not replace execution cancellation, resource cleanup, and acknowledgment in full Task deletion.

Assignment event publication, subscription entry points, and `RESOURCE_TYPE_TASK_ASSIGNMENT` have been removed, including the former number/name reservations. Remaining protobuf numbers are unchanged. Deploy matching SMS and Spearlet versions; mixed versions are unsupported. This batch deletes no actual event database or user data.

Spearlet now uses [Task lifecycle reconciliation](task-events-subscriber-en.md); immediate hints check lifecycle before assignment state. Public Task and Instance/Execution event publication is removed; see [public event transport retirement](event-transport-retirement-en.md). Query-index projectors have been replaced by [atomic commits](instance-execution-index-commits-en.md). Mailbox messages, one-off executions, and audit facts cannot use coalescible latest-state notification semantics.

## Code and Validation

- [SMS commit and notification](../src/sms/task_assignment_rpc.rs)
- [Spearlet periodic controller](../src/spearlet/task_assignments.rs)
- [Shared reconciliation entry point](../src/spearlet/execution/manager.rs)
- [SMS notification tests](../src/sms/task_assignment_rpc/tests.rs): commit before notification, no rollback on failed hints, removal notification, node deduplication, and no event-log writes.
- [Polling tests](../src/spearlet/task_assignments/tests.rs): startup without an event service, retry after failure, and shutdown behavior.
- [Snapshot tests](../src/spearlet/execution/manager/assignment_sync_tests.rs): targets survive failures/timeouts, invalid snapshots never partially apply, concurrency serialization, and Task-filtered cleanup.
- [Replica tests](../src/spearlet/execution/manager/tests.rs): repeated snapshots retain identical instances, complete empty snapshots remove replicas but retain the Task, and repeated scale-down remains safe.

Task lifecycle polling, deletion compensation, and persistent Instance/Execution index commits are implemented. Removal of event infrastructure without remaining consumers comes next, followed by broader modularization; those later stages are not complete.
