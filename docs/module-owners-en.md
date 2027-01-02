# Current module owners

Use this map to choose where a change belongs. It describes the migrated boundaries, not every subsystem or every future design.

[Open the vertical responsibility map](diagrams/spear-layers-en.html): SMS is the control-plane lane on the left; Spearlet is the execution-node lane on the right. Read down each lane from APIs to use cases and state or execution. Lifecycle has its own row, not a request step. Browsers sit above both lanes, the Guest SDK sits beside the host, and shared contracts and infrastructure sit below. Compare three arrows: the [SMS gateway](diagrams/spear-layers-en.html#gateway) calls local gRPC within the left lane; the [SMS trigger](diagrams/spear-layers-en.html#trigger) submits an invocation to the right lane; [TaskFilesClient](diagrams/spear-layers-en.html#files) crosses back to SMS ProjectFS. Both maps share components, relationships and four zoom levels; component details link back to the system view.

[Open the interactive architecture atlas](diagrams/spear-atlas-en.html): a single canvas reveals systems, subsystems, components and behavior entries. Components marked ⊕ at level three expand in place from 6.8×; selecting “Locate behavior and calls” also opens the lens. Try [project deletion](diagrams/spear-atlas-en.html#projectRpc), [publishing a file write](diagrams/spear-atlas-en.html#pfs) or [credential resolution](diagrams/spear-atlas-en.html#resolver). Arrows lead from an entry to selected direct collaborators. Numbers follow source order, not unconditional execution; each item opens its line-numbered definition. Unmarked components retain their source links. Keep the `diagrams/` directory together for offline use.

Atlas shortcuts: [project hierarchy and membership](diagrams/spear-atlas-en.html#projectDomain), [backend definitions and placement](diagrams/spear-atlas-en.html#backendDomain), and [credential management](diagrams/spear-atlas-en.html#credentialDomain). On the node, see [backend assembly and reporting](diagrams/spear-atlas-en.html#nodeBackends) and [credential synchronization and resolution](diagrams/spear-atlas-en.html#nodeCredentials).

The [source inventory](diagrams/atlas-inventory-en.html) distinguishes named nodes from index-only files and supports path filtering. Topic shortcuts: [node placement](diagrams/spear-atlas-en.html#placementArea), [execution archives](diagrams/spear-atlas-en.html#historyArea), [external MCP](diagrams/spear-atlas-en.html#externalMcp), [guest SDK](diagrams/spear-atlas-en.html#guestSdk). RPC contracts and Rust implementations are separate nodes: registrations follow server code, not proto directory names.

From the repository root, run `python3 scripts/architecture-atlas.py` to refresh the supplement and both inventories, or pass `--check` to detect stale output without writing. Admin routes come from `AppShell.tsx`, service declarations from `proto/`, and curated additions and edges from the [domain data](diagrams/atlas-domains.txt). Inventory inclusion implies neither test coverage nor deployment enablement.

| Change | Write or lifecycle owner | First verification |
| --- | --- | --- |
| Task registration, endpoint ownership or deletion | [RegisterTask](../src/sms/tasks/registration.rs) and [TaskLifecycle](../src/sms/tasks/lifecycle.rs) coordinate changes. [TaskRepository](../src/sms/task_repository.rs) persists the current record. [TaskMutationTracker](../src/sms/tasks/mutation_tracker.rs) waits for admitted changes; it does not store them. | [Registration contract](task-registration-use-case-en.md), [deletion contract](task-lifecycle-use-case-en.md) |
| Storage backend or error | [Storage](../src/storage) owns KV and content primitives; SMS maps errors to protocol responses. | [KV boundary tests](../tests/kv_error_boundary_tests.rs) |
| Gateway admission or AI configuration | [Gateway](../src/sms/gateway) separates admission, one-shot triggers and sessions. [AI Admin](../src/sms/web_admin/ai_backend_admin) owns its request, mapping and preflight steps. | [SMS boundaries and acceptance](architecture-modularity-roadmap-en.md) |
| Execution, completion or replica coordination | [Invocation](../src/spearlet/execution/manager/invocation.rs) admits calls; [completion](../src/spearlet/execution/manager/completion.rs) claims runtime events; [replicas](../src/spearlet/execution/manager/replicas.rs) serializes reconciliation per Task. | [Execution acceptance](architecture-modularity-roadmap-en.md) |
| Startup and shutdown | The two [process entry points](../src/apps) own listeners, [SMS maintenance](../src/sms/maintenance.rs), [Spearlet execution workers](../src/spearlet/execution/manager/workers.rs) and [controllers](../src/spearlet/controller.rs). Cloning a service does not acquire process ownership. | [Process shutdown](../tests/process_shutdown_tests.rs), [gateway readiness](../tests/gateway_readiness_tests.rs) |
| UI controls, task creation or conversation state | [Shared UI](../packages/web-ui/package.json) publishes controls and preferences. [Admin](../web-admin/src/features/tasks) owns task drafts; the [Console connection hook](../web-console/src/hooks/useSpearConnection.ts) owns live connections, and the [conversation store](../web-console/src/hooks/useConversationStore.ts) owns the transcript. | [Admin contracts](../web-admin/src/contracts), [Console lifecycle tests](../web-console/src/hooks/connectionLifecycle.test.tsx) |

## ProjectFS Owners

| Responsibility | Product owner | Verification |
| --- | --- | --- |
| Read snapshots and handle cleanup | [reads.rs](../src/sms/project_fs/reads.rs); opened result, active pin and retained close result are distinct lifetimes | [Read lifecycle](../src/sms/project_fs/repository/tests/read_lifecycle.rs) |
| Directory operations and write control | [directories.rs](../src/sms/project_fs/directories.rs), [writes/](../src/sms/project_fs/writes); facade retains shared dependencies and identity entrypoints | [API contract](project-filesystem-api-en.md) |
| Pure transitions and complete lock sets | [write_session.rs](../src/sms/project_fs/write_session.rs), [lock_plan.rs](../src/sms/project_fs/lock_plan.rs), [domain_locks.rs](../src/sms/project_fs/domain_locks.rs); no alternate upload or repository | [Layer guards](../tests/common/project_fs_layers.rs) |
| Atomic metadata and recovery | [repository/](../src/sms/project_fs/repository); queries/paths, mutations/sessions/protections and publication share one KV and barrier | [Indexes](project-filesystem-indexes-en.md), [publication tests](../src/sms/project_fs/repository/tests/publication_tests.rs) |
| Spearlet bytes, admission and execution cleanup | [task_files/](../src/spearlet/task_files); ExecutionFileOwner, WriteAdmission, LocalWriteSession and LocalWriteState express local ownership, not SMS durable state | [Runtime tests](../src/spearlet/task_files/tests.rs), [native E2E](../tests/project_fs_daemon_integration.rs) |
| Browser transfer lifetime | [useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts) owns same-ID retry/cancellation/disposal; [ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) owns metadata/rendering/translation | [Hook tests](../web-admin/src/features/projects/useProjectFsTransfer.test.ts), [page tests](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx) |

Test-only `test_support/`, `repository/tests/`, `*_tests.rs` and frontend `*.test.*` are not production owners. The [test-boundary guard](../tests/project_fs_test_boundaries.rs) checks registration and imports. `repository/publication.rs` alone owns native KV access; publication admission is shared in healthy operation, not a Project-wide write mutex.

The [distributed-write design](project-filesystem-distributed-write-en.md) remains authoritative for authorization, lock order, pins and terminal history. The [B7 ledger](project-filesystem-acceptance-2027-01-02-en.md) records current verification and unmeasured coverage separately from these ownership assertions.

## Enforced boundaries

`make test` runs these checks locally and in the existing pull-request workflow:

- The [Rust guard](../tests/architecture_boundaries.rs) checks direct paths and imports in storage, Task use cases, and execution state/completion/outcome. Storage must not depend on SMS or Spearlet; the guarded modules must not call HTTP/gRPC adapters. This is a source check, not a transitive dependency graph or macro expansion.
- SMS owns two intentional Task adapters: [transport](../src/sms/tasks/transport.rs) maps protocol results and [placement](../src/sms/tasks/placement.rs) sends remote hints. They are not domain rules. RPC test fixtures may use transport types. No temporary production exception is needed; new adapters should not be added to the exclusion list as a shortcut.
- The [Admin](../web-admin/source-boundaries.test.ts) and [Console](../web-console/source-boundaries.test.ts) tests inspect literal source imports and CSS imports. Apps consume shared UI through declared exports; the package uses local sources and declared dependencies only. Each app runs independently. Only tests may import helpers in [frontend-test](../frontend-test).

For a focused run, use `bash scripts/cargo.sh test --no-default-features --features wasmi --test architecture_boundaries` at the root, and `npm test -- source-boundaries.test.ts` from each installed app. File size is a review signal, not a CI failure.

## Reading older documents

**Current:** this map and the phase-specific verification in the [roadmap](architecture-modularity-roadmap-en.md). **Proposed:** the [design](architecture-modularity-design-en.md) explains choices, not additional guarantees. **Historical:** the [earlier SMS dependency plan](sms-dependency-lifecycle-design-en.md) and the [original architecture overview](project-architecture-overview-en.md) are not implementation or configuration references.
