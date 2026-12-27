# Task Deletion and Observations

[中文](task-lifecycle-use-case-zh.md) · [Roadmap](architecture-modularity-roadmap-en.md)

## Boundary

[TaskLifecycle](../src/sms/tasks/lifecycle.rs) owns deletion requests, completion and observed status/result updates. It receives existing Task collaborators, Project membership, instance/execution index, placement and Mailbox handles, not `SmsServiceImpl`. Request, finalization and observation code have separate small modules. RPC converts inputs and maps typed outcomes; periodic reconciliation calls the same completion entry point. No compatibility forwarding implementation or general lifecycle framework remains.

## Ordering

**Current naming:** `TaskRegistry` holds Task records and endpoint reservations; it is not an event projector. P1.3 removed the old `TaskProjection` name, `TaskService` alias and module entry point. [Query boundaries](task-query-boundaries-en.md) describe the private fields and concrete use cases. Write ordering and persistence formats are unchanged.

1. A request loads the current durable snapshot under Project membership and Task registry locks, records `Deleting`, zero desired replicas, reason/time and optional force metadata.
2. Remove desired assignments and attempt eager completion. Force does not bypass active-instance protection.
3. Completion checks deletion intent **before** reconciling running executions. A normal Task returns `NotDeleting` without touching executions. After reconciliation, fresh active instances keep completion pending.
4. Persist `task:deletion_cleanup:{id}`, remove endpoint/snapshot, and call KV `sync` before releasing Object consumer protection.
5. Remove the registry and release consumers. After durable snapshot removal this is forward-only: never restore the Task following a consumer-release failure.
6. Remove operational state, orphan the Task mailbox and remove assignments. Retire the cleanup marker only after all cleanup succeeds.

The periodic loop retries both persisted Deleting snapshots and cleanup markers for missing snapshots. Repeated requests/completions are idempotent. A partial snapshot deletion or failed durability fence retains consumer protection and attempts snapshot/endpoint restoration. Restoration failure is returned explicitly, not reported as rollback success. These are sequential writes with compensation, not a cross-repository transaction.

Pending deletion intent uses ordinary snapshot writes, as registration does; the explicit `sync` guarantee belongs to finalization, not every request acknowledgement. Memory storage remains volatile.

Consumer release can be partially committed or uncertain. The durable absence fence makes subsequent object deletion safe; unfinished cleanup remains discoverable through the marker. Released history is retained. No Object content, user database, bucket, volume or historical cursor is automatically deleted.

## Observations and Ownership

Status/result requests pass patches, not an earlier loaded Task. The worker acquires the shared registry lock before loading the current snapshot and applying changes. Missing tasks remain missing, Deleting status is preserved, and result URIs remain deduplicated. Existing positive timestamps are used as supplied; non-positive values use current time. This does not introduce status-version ordering.

Observed updates and deletion requests no longer independently refresh dependency readiness. Registration, normal placement reconciliation and endpoint resolution remain dependency-refresh paths. The deletion reconciliation branch removes assignments directly rather than revalidating dependencies.

Each started operation uses an owned Tokio worker. Caller cancellation does not interrupt writes or compensation; Project membership remains locked through authoritative mutations. This is not a shutdown drain guarantee: process-level ownership/joining remains P4 work. Existing single-SMS storage ownership and instance freshness rules still apply.

## Responses

- Delete success means the request was accepted; a returned Task means deletion is still pending.
- Complete success means deleted/already deleted; active instances or absent deletion intent return `success=false`.
- Unregister now uses the same runtime-safe deletion workflow. It returns `success=false` while deletion remains pending, rather than bypassing active-instance checks.
- Storage/worker failures map to domain transport errors. A successful durable intent followed by an eager-finalization error remains an accepted deletion request.
- A missing Task with active instances does not claim completed cleanup.

## Verification

[Standalone lifecycle tests](../src/sms/tasks/lifecycle/tests.rs) exercise real collaborators with storage-boundary faults: deletion-intent validation, idempotency, late observations, result merging, partial deletion, failed sync, consumer release retry and cancellation with held locks. [Existing RPC tests](../src/sms/task_status_test.rs) cover active instances, execution reconciliation, synthetic instance removal, restart and periodic compensation. Resource tests distinguish identifier content length from reserved String capacity; they are not a whole-process memory bound.

Targeted validation passed 292 Rust tests and 130 inherited frontend tests. The formal report owns 392 distinct inherited/new cases, including 10 new and 4 modified cases. The first runtime pass exposed three allocation-fixture failures after worker introduction; isolating constructor loops and warming the actual RPC fixed the premises without relaxing exact allocation or response assertions. No line coverage was measured.

Full `make test` also completed successfully: WasmEdge (1,071 library tests), Wasmi (1,075 library tests), their integration targets, Web Admin (242 tests) and Console (52 tests). Each engine retained one pre-existing ignored integration test. The mixed-command warm-run wrapper reported `WARM_RUN_EVIDENCE_MISSING` despite the command's zero exit code, so that run is not formal case evidence. The formal report uses valid language-specific executions; after correcting a test-directory declaration that had classified production files as test inputs, the same 292 Rust tests passed again and report publication succeeded.

The final resource scanner reports `20 items / 6 measured / 0 excluded / 14 pending`. Three counted measurements carry inherited IDs that do not match this trigger's source locations, so only the three verified deletion/status/result positions are accepted as current-location evidence. The remaining positions were not completed within the resource budget. This is not full worktree resource verification. P1.3 query encapsulation and field visibility are documented separately.
