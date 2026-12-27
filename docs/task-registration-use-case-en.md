# Task Registration Use Case

[中文](task-registration-use-case-zh.md) · [Roadmap](architecture-modularity-roadmap-en.md)

## Boundary

The Task pilot extracts registration into [sms/tasks](../src/sms/tasks/mod.rs). `NewTask` holds caller-controlled fields; creation generates identity and lifecycle values, normalizes the endpoint, and materializes MCP defaults. `RegisterTask` receives the shared Project repository, Task registry, snapshot repository, Object consumer repository, and `TaskPlacement`. Mandatory writes remain a private component. Fields are private; there are no alternative stores or universal dependency containers.

[Task RPC](../src/sms/task_rpc.rs) converts input, calls the application use case, and maps the result. `RegisterTask` performs post-commit reconciliation through [TaskPlacement](../src/sms/tasks/placement.rs), also used by periodic reconciliation. [PlacementPlanner](../src/sms/placement/planner.rs) owns explicit node/resource/penalty/index dependencies; it never receives `SmsServiceImpl`. [Composition](../src/sms/service/task_application.rs) only clones existing handles. P1.1's registration adapter boundary is implemented; deletion now has its own [lifecycle use case](task-lifecycle-use-case-en.md). P1.3 access boundaries are documented in the query contract.

The registration use case has no tonic dependency and tests need no SMS servers or background loops. Its concrete placement collaborator retains the existing bounded gRPC notification implementation. It still reuses protobuf Task data and existing `SmsError`; this is not a complete domain-model or storage-error migration.

**Current naming:** `TaskRegistry` holds Task records and endpoint reservations; it is not an event projector. P1.3 removed the old `TaskProjection` name, `TaskService` alias and module entry point. [Query boundaries](task-query-boundaries-en.md) describe the private fields and concrete use cases. Write ordering and persistence formats are unchanged.

## Ordering and Ownership

1. Build and validate creation input.
2. Acquire the shared Project membership read lock and confirm Project existence.
3. Acquire the shared Task registry write lock.
4. Register the speculative registry and enforce endpoint ownership.
5. Write Object consumer protection before the Task snapshot.
6. Write the Task snapshot and endpoint index using the existing repository.
7. On failure remove the speculative registry, retaining any written Object protection.
8. Release both locks after writes or compensation finish.
9. Refresh operational state once, use that result to plan placement, commit assignments, and send best-effort hints. Persistence or placement errors do not undo registration.

Project deletion takes the same membership lock exclusively and checks persisted snapshots. Registration first means deletion observes the Task and refuses; deletion first means registration finds no Project. Object synchronization uses its existing lifecycle lock inside the registry lock. This preserves existing lock ordering, without a new global coordinator.

An owned Tokio worker holds both guards during writes and compensation. Dropping or timing out the request does not cancel an already-started commit. Cancellation is not rollback, and retry is not exactly-once: every attempt generates a new Task ID. The worker is not yet joined by a process shutdown owner; process termination remains outside this guarantee.

Post-commit refresh is awaited outside the mandatory-write worker and locks. Request cancellation may interrupt it; periodic reconciliation repairs it. A blocked dependency remains a registered but unassigned Task. Derived-state persistence failure does not prevent placement from using the freshly validated in-memory result. Direct placement reconciliation refreshes zero-replica/deleting tasks but returns no desired placements. The lifecycle deletion branch removes assignments directly and does not revalidate dependencies.

## Failure Contract

| Failure | Registry | Persisted state |
| --- | --- | --- |
| Invalid input, missing Project, duplicate endpoint | Existing state unchanged | No new registration writes |
| Consumer write failure | New registry removed | Any partial protection retained; no snapshot write attempted |
| Snapshot write failure | New registry removed | Protection retained; snapshot may already exist |
| Endpoint-index write failure after snapshot | New registry removed | Snapshot and protection retained; endpoint index may be absent |
| Registry compensation or worker failure | Internal transport error | No all-or-nothing claim |
| Derived refresh failure after success | Registered | Mandatory registration is not undone; periodic reconciliation repairs derived state |

Snapshot and endpoint writes are **not a cross-key atomic transaction**. This extraction preserves conservative protection on uncertain/partial persistence; it does not repair incomplete endpoint indexes or silently remove durable snapshots. The RocksDB restart test verifies explicitly synchronized writes and reopening, not power-loss durability of every registration acknowledgement. Memory remains volatile. No storage layout, user data, cursor or volume is deleted.

The two keys for one Object consumer relationship already use an atomic batch: rejecting either key rejects both. A lost acknowledgement can still leave committed protection. This differs from the sequential Task snapshot/endpoint writes and is preserved by the test fault wrapper.

## Visible Details

- Successful responses now contain the same trimmed, lowercase endpoint as the snapshot and registry.
- Missing MCP policy defaults to enabled with `core`; explicit false, empty lists and selections remain unchanged.
- Zero replicas becomes one; unknown scheduling strategy becomes spread. No additional scheduling-enum validation is introduced.
- Project lookup now returns `SmsError`. gRPC codes remain InvalidArgument, NotFound or Internal; messages use the existing domain prefixes, including `Invalid request:`, `Not found:` and `Serialization error:`.
- Consumer/snapshot rejections retain the existing `success=false` registration response shape. Project lookup failures remain transport errors.

## Verification

[Standalone tests](../src/sms/tasks/registration/tests.rs) cover field mapping, canonical defaults, explicit policy, invalid input, endpoint ownership, and allocation-free owned collection moves. [Persistence tests](../src/sms/tasks/registration/tests/persistence.rs) inject failures at both consumer keys, snapshot and endpoint writes; verify request cancellation with held locks, both Project deletion orders, and real RocksDB reopening. Existing Project RPC tests verify the actual deletion adapter. Resource measurement counts Rust allocations in the request mapper, not process RSS or native storage allocations.

[Application tests](../src/sms/tasks/registration/tests/application.rs) exercise real post-commit collaborators, failed state persistence, blocked dependencies, placement failure followed by reconciliation recovery, mandatory failure without derived refresh, and released authoritative locks during a paused refresh. [Planner tests](../src/sms/placement/planner/tests.rs) cross a membership page boundary while keeping one distinct node and vary replicas on one eligible node, verifying map capacities do not scale with instance or replica multiplicity.

[Constructor tests](../src/sms/service/shared_state_tests.rs) also check that injected registry identity, contents and capacity survive assembly, including unused reserved capacity. This is a shared-container contract, not a bound on total constructor allocations.

[RPC resource tests](../src/sms/tasks/registration/tests/rpc_resources.rs) compare fixed-length missing Task identifiers with different backing capacities in status/result updates. These branch-specific measurements do not establish a bound for successful updates. The deletion-retry fixture ends its startup runtime before explicit RPC testing and asserts the persisted Deleting precondition; the separate periodic-reconciliation test retains live loops. The RocksDB workload waits, with a timeout, for queued flush/compaction jobs before comparing idle RSS; pre-settle RSS, peak RSS and active compactions remain recorded. Cache, memtable and 56 MiB growth limits are unchanged. This addresses sampling premises, not a proven explanation for every historical RSS fluctuation.

The completion batch passed 282 targeted Rust cases and 130 inherited frontend cases. Full `make test` also completed successfully across WasmEdge, Wasmi, Admin (242 cases), and Console (52 cases); external live tests retained their existing environment gates. The mixed-command evidence wrapper rejected that successful make execution because it lacked a `test/build/vet_result` marker, so the formal report uses only valid language-specific runs. No line-coverage percentage was measured. The accumulated resource ledger has 45 positions: 8 measured, none excluded, and 37 historical positions still pending after the generation budget. This is not complete resource verification of the worktree.
