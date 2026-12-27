# Task Query and State Boundaries

[中文](task-query-boundaries-zh.md) · [Roadmap](architecture-modularity-roadmap-en.md)

## Responsibilities

- [TaskRegistry](../src/sms/tasks/registry.rs) holds in-memory Task records and the endpoint index, enforcing ownership and restoring startup state. Previously named `TaskProjection`; the old `TaskService` type alias and module entry point are removed, without affecting generated protocol services. This is neither an event projector nor a capacity-bounded cache with eviction.
- [TaskRepository](../src/sms/task_repository.rs) stores current Task records, the endpoint index, and deletion cleanup markers. It does not keep historical versions. It is one concrete KV-backed type, replacing both the old `KvTaskRepository` name and the `TaskSnapshotRepository` alias; no extra trait or wrapper is introduced. Repository handles use `task_repository`, while the existing `task:snapshot:`, `task:endpoint:`, and `task:deletion_cleanup:` keys and protobuf encoding remain unchanged.
- [TaskQueries](../src/sms/tasks/queries.rs) centralizes list, detail, and endpoint-resolution queries without returning maps, locks, or repository handles. [Query filtering](../src/sms/tasks/query_filter.rs) reuses existing filter, sort, and pagination rules.
- [TaskDomainContext](../src/sms/tasks/domain.rs) moves inside the Task module with mutation fields visible only within that module. Composition returns concrete registration, lifecycle, and query use cases rather than a generic dependency container. Object-reference protection remains a separate shared capability across domains.

## Query Contracts

Lists and details read durable snapshots, never treating speculative registry records as persisted Tasks. Project filtering precedes counting, sorting, and pagination. Lists and details reuse stored derived readiness, validating and best-effort persisting only when it is missing; endpoint resolution always revalidates dependencies. An endpoint match does not imply routability: Deleting or dependency-blocked tasks remain unroutable.

Storage errors do not become missing records or empty lists. Use cases return typed query errors; [transport mapping](../src/sms/tasks/transport.rs) preserves existing codes and messages. RPC converts parameters, calls the use case, and maps results, without owning query orchestration.

Assignment reconciliation and Project deletion read durable snapshots through queries. Running-execution reconciliation retains its existing snapshot-first, registry-on-missing fallback; the Task context does not expose its internal locks.

## Writes and Ownership

Registration and deletion retain the same shared registry and Project membership locks. [Registration](task-registration-use-case-en.md) and [deletion](task-lifecycle-use-case-en.md) contracts are unchanged. Startup composition retains authority to create state and restore consumer protection and in-memory records. Fixture-only accessors exist under `cfg(test)` and do not enter production builds.

Remove unused registry heartbeat and lifecycle-transition methods; listing and endpoint inspection helpers remain only in test builds to verify compensation and index contracts. `TaskLifecycle` alone owns deletion-intent and completion checks; the registry stores records and indexes. Repository visibility across the entire workspace, KV error ownership, and process shutdown ownership remain outside this batch; this does not claim every SMS repository is encapsulated.

## Verification

[Repository naming regression](../tests/task_repository_contract_tests.rs) checks that the concrete public type shares records through the same KV store, overwrites rather than versions a record, maintains endpoint indexes, preserves raw keys and protobuf bytes, and removes the record on deletion. Existing tests retain their assertions with updated type and field names; the adapter-boundary test still requires module-private repository access.

The naming follow-up passed 347 targeted Rust cases (331 library, 15 KV integration, and the new repository contract case) and 130 inherited frontend cases. One pre-existing Docker/RustFS test remains ignored. Changed-file formatting and documentation links passed; full `make test` and coverage measurement were not repeated. Both inherited issues were revalidated. Formal publication returned `INPUT_UNBOUND` for mixed production/inline-test files, so no formal report is claimed. The raw resource scan reports `30 items / 3 measured / 0 excluded / 27 pending`; historical ID collisions mean these three counts are not three verified current locations. The named mailbox upsert test still measures `689/689` bytes, but no broader memory-bound claim follows from this rename.

### P1.3 Query Extraction Results

The results below belong to the earlier query-extraction batch, not the subsequent repository rename.

[Query tests](../src/sms/tasks/queries/tests.rs) cover durable versus speculative records, project pagination, readiness reuse and refresh, invalid endpoints, corrupt-snapshot error propagation, and adapter boundaries. Existing registration compensation, endpoint ownership, deletion idempotency, cancellation locking, and restart tests remain. Resource verification retains independent allocation observations; neither renaming nor functional success proves whole-worktree resource bounds.

This batch passed 313 targeted Rust cases and 130 inherited frontend cases. Seven query/boundary tests and two resource tests are new; naming migrations and fixture-access updates are not all new business tests. No line coverage was measured. Two initial readiness fixtures incorrectly assumed omitting an executable blocks readiness; using an explicit missing-object reference passed the original assertions without changing production readiness semantics.

The initial `make test` completed WasmEdge acceptance (1080 library cases plus integration tests), passed 1084 Wasmi library cases, then stopped because a Wasmi integration-test executable was missing. Rebuilding restored that executable, and a complete `make test-wasmi RUN_WEB_TESTS=0` passed, including integration and doc-test targets. Separate `make test-web` passed Admin 242 and Console 52 cases. These are completed component checks, not a claim that the initial `make test` exited successfully. Existing ignored tests and live-service environment gates are retained; gated live checks are not verified service calls. The previous batch's full result is not acceptance evidence for this code.

Final targeted execution passed after formatting. Formal report publication remains blocked by the runner's mixed source/inline-test classification: declaring the registry and mailbox files as tests produces `INPUT_UNBOUND`, while binding them as source produces `TEST_UNBOUND`. Full case mappings and immutable logs are retained; no test was removed or weakened, and no successful publication is claimed. No formal `test_report.json` or `ut_test_report.md` was published for this batch.

Raw resource scan counts are `44 items / 6 measured / 1 excluded / 37 pending`. Two inherited IDs do not match current locations and are not accepted as evidence for those positions; two others cover only particular branches within broader hunks. The two new positions measured `689/689` bytes for snapshot writes and `4750/4750` bytes for running-execution reconciliation. The sole exclusion contains only module declarations; unstarted positions remain pending, so this does not verify whole-worktree memory bounds.
