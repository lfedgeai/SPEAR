# Spear Phased Modularity Implementation Roadmap

Status: the event prerequisite and P0–P6 have passed acceptance. Start maintenance work with the [current module owners and automated dependency checks](module-owners-en.md). P4 guarantees cooperative shutdown, not forced termination of non-interruptible native threads.

[中文](architecture-modularity-roadmap-zh.md) · [Target architecture and evidence](architecture-modularity-design-en.md)

## 1. Delivery Strategy

Replace workflows directly: **define the target contract -> implement minimal boundaries -> update callers and tests together -> delete old implementations -> validate**. Keep no compatibility facades, dual implementations, dual reads/writes, or old-data migrators.

Each PR addresses one clear responsibility problem. It may change that use case's types, interfaces, and data layout together, without unrelated rewrites. Update owned callers, SDKs, frontends, and samples as matching versions, without mixed-version support. Suggested directories and components are not mandatory layers.

**Data strategy:** start the new version with isolated empty storage/namespaces. Do not require historical-data reads or old browser-state restoration. Old data may remain in its original environment, without automatic conversion, copying, or deletion. Reuse implementations when formats need no changes; incompatibility is not a reason to change formats gratuitously. Verify that the new version recovers its own writes after restart.

**Rollback strategy:** require only rollback to previous code and its matching isolated environment, not old software reading newly written data. After format changes, binary-only rollback against the new data is invalid. Actual database clearing, volume deletion, or replacement of user environments requires separate explicit confirmation, not automatic action under this document.

**Effort constraints:** P0 prepares only the first use case's facts and tests; P6 accompanies feature batches rather than builds an architecture-governance platform. Avoid traits when functions and concrete types suffice, layers for simple domains, and Managers with no orchestration responsibility. Combine phases where appropriate rather than create ceremony around phase numbers.

| Phase | Main benefit | Dependencies | Suggested batches |
| --- | --- | --- | --- |
| P0 Baseline and contracts | Define the first use case and protect critical behavior | None | One lightweight batch, optionally combined with P1.1 |
| P1 Task vertical pilot | Demonstrate reduced coupling | P0 | Registration, deletion, boundary completion |
| P2 Remaining SMS boundaries | Organize Gateway/AI Admin and remove KV reverse dependency | P1 boundary pattern accepted | 3–4 capability-specific batches |
| P3 Execution orchestration | Reduce manager responsibilities and centralize state mutation | P0; preferably after P1 | State/completion, instances, invocation |
| P4 Lifecycle | Controlled startup, failure cleanup, and shutdown | P1–P3 for affected modules | Owners/shutdown first; readiness based on actual recovery needs |
| P5 Frontend modularity | Neutral shared package, readable pages and connections | P0; independent of backend completion | Shared package, Task page, Console |
| P6 Constraints and consolidation | Prevent complexity from returning | Starts at P0 and tightens per phase | Incremental enforcement, final cleanup |

PR counts are batching guidance, not schedule commitments. P5 can proceed independently. P3 can branch alongside P2 once the Task pilot stabilizes, but shared-file changes must be coordinated. Stop at the last accepted boundary when a phase fails rather than keep stacking compensating patches.

## 2. P0: Establish Facts and Protection

**Inputs:** [SMS service](../src/sms/service.rs), [Task RPC](../src/sms/task_rpc.rs), [execution manager](../src/spearlet/execution/manager.rs), [Makefile](../Makefile), existing tests, and topic contracts.

**Work items:**

1. Confirm the approved scope and distinguish existing working-tree changes from new work. Do not revert or include unrelated historical changes.
2. First record Task registration and related Project/Objects coordination steps and failures, distinguishing invariants from replaceable implementation details. Inspect other workflows in their respective phases.
3. Record responsibilities, dependencies, state, and task owners only for affected modules. Do not first build repository-wide inventories or complexity dashboards. File size is only a navigation signal.
4. Run the relevant existing tests and record commands, features, environments, failures, and causes. Retain existing failures as baseline evidence, not successes.
5. Fill critical gaps only: compensation, repeated completion, registration/deletion concurrency, shared instance identity, and startup failure without serving. Prefer existing fixtures and avoid arbitrary sleeps to force scheduling.

**Deliverables:** a short first-use-case responsibility note, target contract, and actual test baseline. Record necessary exceptions locally without another management system.

**Exit:** the first Task use case has a known write order, rollback protocol, and shared locks; tests detect broken core contracts.

**Rollback:** no business implementation changes in this phase; retain tests and records. List blocked environment checks separately rather than replace RocksDB acceptance with Memory tests.

## 3. P1: Task Vertical Pilot

**Goal:** Task RPC becomes a protocol adapter, and business use cases run without starting all of SMS.

**Locations:** [task_rpc.rs](../src/sms/task_rpc.rs), [task_domain.rs](../src/sms/tasks/domain.rs), [task_repository.rs](../src/sms/task_repository.rs), [task_semantics.rs](../src/sms/task_semantics.rs), [project_rpc.rs](../src/sms/project_rpc.rs). Gradually form `sms/tasks`; do not move the whole `sms` tree first.

### P1.1 Registration Use Case

**Completed batch:** [registration contract and tests](task-registration-use-case-en.md). Creation, Project validation, consumer protection, snapshot writes and projection compensation live in private `RegistrationWrites`. `RegisterTask` then calls concrete `TaskPlacement`, shared with periodic reconciliation. The planner has explicit dependencies instead of the entire SMS service. Registration RPC only converts parameters, calls the use case and maps its response; `service/task_application.rs` only assembles existing handles. P1.1 passed targeted regression and full `make test` before the deletion batch. Resource verification of accumulated historical changes remains partial, as recorded in the registration document.

- Extract `RegisterTask` input conversion, creation rules, and the complete workflow. Pure rules do not depend on tonic.
- Put the complete projection/snapshot/consumer-protection/compensation operation in a Tasks application service. Simplify locks, data models, and ordering when useful, proving mutual exclusion, commit, and compensation correctness.
- Constructors explicitly receive the Task collaborators, not all of `SmsServiceImpl`, runtime, or a repository-wide collection.
- RPC calls the new use case directly and maps its result. Update affected callers together, deleting original implementations and old types without parallel registration or compatibility forwarding entry points.

**Acceptance:** missing Project, invalid input, persistence/consumer failures, MCP policy, and concurrent Project deletion satisfy target business contracts. Old response shapes do not constrain the implementation. Test with Memory or necessary fault injection, and verify new-version writes and restart recovery with real RocksDB.

### P1.2 Deletion and Terminal Workflows

**Current implementation:** [lifecycle contract and tests](task-lifecycle-use-case-en.md). Concrete `TaskLifecycle` owns request/completion/observations, validates deletion intent before execution reconciliation, and reads current snapshots under the write lock. Snapshot removal is fenced before consumer release; a durable cleanup marker allows forward retries without resurrecting a deleted Task. Unregister uses the same active-instance gate. Old RPC mutation and compensation helpers are removed. Targeted regression and full `make test` passed, and the formal report is published; resource verification remains partial.

- Organize request-delete, complete-delete, and cleanup around the stages deletion actually requires. Interfaces may change, but dropping old protocol compatibility must not remove steps needed for inflight work or reference protection.
- Repeated requests, late node completions, and background reconciliation pass through the same rules and finalization entry point.
- Distinguish valid deleting/deleted outcomes and their conditions. Reason encodings may change with corresponding tests; do not force one thread to run first.

**Acceptance:** idempotent repeated operations, both valid execution orders, retained reference protection after compensation, and no terminal-state regression from late events.

### P1.3 Queries and Visibility

**Implementation and targeted regression complete:** TaskRegistry naming, durable TaskQueries and private domain fields are in place. Formal report publication is blocked by mixed source/inline-test binding validation; see [query boundaries](task-query-boundaries-en.md) for engineering acceptance results and resource gaps. The following defines this batch’s scope.

- Rename `TaskProjection` to `TaskRegistry` and `tasks.projection` to `tasks.registry`; move the implementation from `src/sms/services/task_service.rs` to `src/sms/tasks/registry.rs`. Update callers, tests, comments, and current documentation together. Remove the old `TaskService` type alias and module entry point without compatibility aliases or forwarding layers. Generated protocol services with the same name are outside this type cleanup.
- `TaskRegistry` owns only the `task_id -> Task` in-memory records, `endpoint -> task_id` index, and endpoint ownership checks. It is neither an event projector nor a capacity-bounded cache with eviction. `TaskRepository` retains persistence responsibility; `TaskLifecycle` retains deletion and observation orchestration.
- Move related query entry points while distinguishing snapshots from derived read models; reuse query helpers.
- Hide registry and repository mutation fields. External callers use concrete use cases or small query interfaces, not maps, locks, or write handles that bypass rules. Update cross-module callers directly, without transitional facades.
- Mark remaining unmigrated entry points; do not require this batch to eliminate every proto or transport error type.

**Batch constraints and acceptance:** renaming must not change persistence keys, data formats, protocols, or business semantics, or introduce a cache, event bus, or generic state framework. Preserve and verify endpoint uniqueness, startup recovery, registration compensation, deletion idempotency, late-update protection, and shared-state/lock coordination contracts. Add targeted query and visibility-boundary tests. Confirm source no longer references the old types or module paths, and update bilingual current documentation to the new names; historical notes may explicitly label former names. Track resource-verification gaps separately; renaming does not resolve them.

**Exit:** registration/deletion RPCs no longer mutate maps, persist records, or orchestrate compensation; each rule has one implementation; changing a rule does not require editing several entry points.

**Rollback:** follow Section 1's code-and-matching-environment strategy, without old entry points reading new data. Do not expose every field to fix compilation or clear storage to hide new-version persistence defects.

## 4. P2: Consolidate SMS Business and Adapter Boundaries

### P2.1 KV Error Boundary

**Implementation status:** storage-owned `KvError` removes storage's reverse SMS dependency, with application callers, fault fixtures and configuration test ownership updated. Atomic commits, data keys and encoding are retained without a management layer or compatibility aliases. See the [KV error boundary contract](kv-error-boundary-en.md) for classification, complete message changes and verification results. SDK/hostcalls do not consume the Rust KV trait and protocols are unchanged, so no signature updates are needed.

Start at [storage/kv.rs](../src/storage/kv.rs) and [SMS errors](../src/sms/services.rs). Define storage-only errors and update actual Memory/RocksDB, factory, serialization, and related callers. Convert errors at application-owned boundaries before protocol mapping.

This corrects dependency direction, not creates a storage-management layer. Do not move every `SmsError` variant into storage. Compare NotFound, Conflict, invalid-input, and underlying error-source semantics individually; explicitly identify any externally visible response changes. Move SMS-configuration-dependent tests out of storage and into SMS configuration tests.

**Acceptance:** both KV contracts, configuration errors, atomic batches, and pagination pass; HTTP/gRPC map the new error contract; storage has no application dependency. Update callers, SDKs, and samples without old error types, response converters, or compatibility aliases.

### P2.2 Gateway Use Cases

**Implementation:** admission, trigger submission and per-connection binding now live in gateway application modules. HTTP status mapping, upgrade and SSF frame I/O stay in the adapters. See the [implemented contract](endpoint-gateway-design-en.md#1-background--goals). Disconnect cleanup releases the local session and hub; it does not promise to undo a remote execution that was already submitted.

**Verification:** full `make test` passed: 1,092 WasmEdge and 1,096 Wasmi library tests, both integration suites, 242 Admin tests and 52 Console tests. Separately, 400 targeted Rust and 130 frontend tests passed. Formal publication for trigger `bad84ce6-7e6b-46a3-bf46-fe970feaa7bd` is blocked by `INPUT_UNBOUND` for inherited `task_repository.rs`, which contains both production code and inline tests. Of 13 resource scan locations, only binding reservation and candidate sorting were measured; these local checks do not establish overall memory bounds.

Extract admission, trigger submission, and session binding from [endpoint_gateway.rs](../src/sms/handlers/endpoint_gateway.rs) into gateway application modules. Keep HTTP upgrade and frame I/O in handlers.

**Acceptance:** no available node, cold-start waits, execution-visibility timeout, disconnect, cancellation, and repeated binding are covered. Connections must not bind another execution. Timeouts and frame/stream limits remain effective. Inject controlled responses through client boundaries rather than require the whole cluster.

### P2.3 AI Admin and Other Domains

The [HTTP adapter](../src/sms/web_admin/ai_backend_admin.rs) delegates to [request DTOs](../src/sms/web_admin/ai_backend_admin/requests.rs), [write mapping](../src/sms/web_admin/ai_backend_admin/mapping.rs) and [preflight orchestration](../src/sms/web_admin/ai_backend_admin/preflight.rs). Create and update still call the control-plane RPC and the same domain validator used by direct RPC clients. Preflight is advisory, never a storage write or credential lookup. Each request prepares one local or remote probe for the selected nodes; remote probes forward credential references, not decrypted credentials.

Targets are trimmed, sorted and deduplicated; sampled strict takes at most three. Probes run in order. Strict mode returns the prefix through the first negative result; best effort retains negative node results and returns a warning. Resolution, transport and mismatched-response-identity errors still terminate the request with any earlier results.

Separate request DTOs, mapping, and preflight orchestration in [ai_backend_admin.rs](../src/sms/web_admin/ai_backend_admin.rs), reusing AI Backend services. Organize Credentials, MCP, and Mailbox individually based on actual change frequency, not all at once. Do not force credential snapshots, encryption, and Watch state into a pure Repository identity.

**Acceptance:** local/remote mappings, preflight policy, node aggregation, credential references, and error mapping satisfy the new contract. Continue redacting secrets; direct RPC cannot bypass authoritative rules. Retain no legacy configuration parser branches.

**Exit:** migrated handlers do not manipulate domain persistence; BFF use cases and authoritative rules have explicit homes; KV dependencies point one way.

**Rollback:** adapter migrations roll back independently. Roll back error-type changes with their conversions, without retaining parallel error contracts permanently.

## 5. P3: Decompose Spearlet Execution Management

**Locations:** [manager.rs](../src/spearlet/execution/manager.rs), [manager tests](../src/spearlet/execution/manager/tests.rs), and existing runtime, scheduler, materializer, finalize, and reporter modules.

### P3.1 Constrain State Mutation Before Splitting Files

[Local execution state](../src/spearlet/execution/manager/state.rs) owns execution ID admission, response transitions, instance membership, pagination and expiry. Duplicate submissions are rejected while their ID is retained; manager clones share the automatic ID sequence. Cancellation becomes observable immediately but does not mean native work has exited. The existing TTL can reclaim a record only after the invocation worker returns and the runtime finishes. Removing the last member and its empty set uses one instance-map entry operation.

The [pending completion table](../src/spearlet/execution/manager/completion.rs) registers before calling the runtime. If notification arrives first it keeps only the first event; if `Running` returns first it keeps the context. Only their pairing claims cleanup, archive finalization and reporting. Unknown IDs and duplicate notifications cannot finalize again. Async context owns the concurrency permit through local finalization; SMS network delivery is not exactly once. Instance policy, process shutdown and the SDK are outside this change.

`PendingCompletions` holds only unpaired executions. Each starts at `Awaiting::Both`; `register_context` arriving first leaves `Awaiting::Event(ctx)`, while `record_completion` arriving first leaves `Awaiting::Context(ev)`. The second arrival takes the pair and removes the slot before calling `finish_async_execution` outside the lock. See the [two arrival orders](./diagrams/completion-inbox-sequence-en.svg).

Both orders settle the outcome, close streams and release instance bindings, record instance metrics, flush and seal the logs, report final state to SMS, clear the WASM log buffer, then record the final response locally.

[Dispatch](../src/spearlet/execution/manager/dispatch.rs) selects an [outcome handler](../src/spearlet/execution/manager/outcome.rs) from the runtime result: `Err` finishes locally and returns the original error; `Running` transfers the concurrency permit and returns a running response; other statuses settle immediately and return the final response. An immediate response keeps the runtime metadata; only the SMS report is enriched with duration and error details.

Before final log I/O, the execution record orders cancellation against finalization. An earlier cancellation retains its reason; a later cancellation cannot change the outcome. Terminal SMS reporting is initiated after flushing runtime logs, appending the completion line and attempting to seal the archive. A `Running` acknowledgement does not increment completion counters; normal returns, runtime errors and async notifications count once at termination.

`Running` acknowledges runtime handoff rather than providing a live status snapshot; an early completion may already be queryable. After the scheduler removes an instance, async context retains the original instance for log flushing and execution-marker cleanup without registering it again.

**Acceptance:** interleaved success, failure, cancellation, runtime fatal, duplicate completion, and Task deletion; resources released once, no permit leaks, correct archive/finalization ordering, and no terminal regression. Multiple event paths produce only target-contract-permitted effects; do not invent network exactly-once guarantees.

**Batch verification:** the targeted report recorded 412 passing cases (5 added or modified). A standalone rerun of `make test` passed: 1097 / 1101 WasmEdge / Wasmi library tests, both integration suites, 242 Admin tests and 52 Console tests. An earlier full run measured 60,440,576 bytes of RSS growth in the RocksDB resource test, above its 56 MiB limit; the threshold was unchanged and the cause of the variation was not established. The frozen allocation scan had no candidates; it does not establish repository-wide memory behavior.

### P3.2 Instance Coordination

In [replica reconciliation](../src/spearlet/execution/manager/replicas.rs), `ReplicaController` holds desired counts and per-task locks. Only assignments update targets; repair reads the current target under the lock and cannot write an obsolete target back. Repeated assignments preserve existing replicas. Only scale-down copies the instance list to choose retirement order. Direct creation, reconciliation, task deletion and idle task removal share the same task lock without adding another instance registry.

[Instance startup](../src/spearlet/execution/manager/instance_start.rs) reuses the existing materializer, runtime and scheduler. An admitted create or resize runs in a worker holding the task lock: dropping the caller does not interrupt registration in progress. Native startup failure or rejected registration attempts to stop and clean up the handle without leaving the failed instance in the task, manager or scheduler. The creation timeout still applies to `runtime.create_instance`; this introduces neither a retry policy nor remote atomicity guarantees.

The [instance retirement path](../src/spearlet/execution/manager/instance_controller.rs) serves scale-down, explicit deletion, fatal exit, health eviction, idle cleanup and manager shutdown. An idle scan nominates a candidate; retirement rechecks the idle threshold and active execution membership under the same instance lock as admission. Health eviction supplies a failed completion if native stop succeeds without a callback. Concurrent callers cannot stop the same registered instance twice after a successful stop. A failed stop keeps the instance registered and closed to new work; the health loop retries with the original cause. Late lifecycle events cannot reopen it. No second registry or process-wide lock is needed.

**Acceptance:** duplicate assignments do not over-create, concurrent reconciliation works, failed startup cleans up, destruction/execution races are handled, and repeated/late lifecycle events remain correct.

**Retirement batch verification:** 414 targeted cases passed, including two strengthened manager tests. Full `make test` passed both Rust backends (1097 WasmEdge and 1101 Wasmi library cases plus integration tests), Admin (242) and Console (52). This batch did not change replica targets or startup materialization.

**Reconciliation and startup verification:** all 416 targeted cases passed, including four tests strengthened for concurrent capacity checks, obsolete targets, empty snapshots and rejected registration. Dual-engine `make test` passed, including 1097 WasmEdge and 1101 Wasmi library tests, both integration suites, 242 Admin tests and 52 Console tests.

### P3.3 Invocation Workflow and Direct Entry Points

**Verification:** the published targeted report records 419 passes (two new cases and one strengthened). Full `make test` passed on independent rerun: 1099 WasmEdge and 1103 Wasmi library cases, both integration suites, 242 Admin and 52 Console cases. On the first full run the Wasmi RocksDB retained RSS difference was 60,506,112 bytes, above the existing 56 MiB limit; the rerun measured 39,059,456 bytes without threshold changes. The cause of the variation is undetermined. The admission test checks transfer of the original payload buffer, not total process allocation.

**Implementation:** RPC and local callers submit directly through the clonable [Invocation](../src/spearlet/execution/manager/invocation.rs) handle. RPC keeps its UUID normalization; local calls without an ID use the shared `req-N` sequence. Admission registers the pending record before sending the owned payload; a duplicate is not enqueued, and a closed sender marks the record failed. [Dispatch](../src/spearlet/execution/manager/dispatch.rs) rechecks cancellation after acquiring a permit, selects an existing instance, and registers async context in the pending completion table. `Running` acknowledges handoff, not completion. Manager still assembles workers; ownership and shutdown are P4 work. No wire or guest ABI changes.

Extract `Invocation` admission and execution steps, updating callers to the new entry points. Delete manager if it no longer orchestrates anything; otherwise keep real responsibilities only, not old API forwarding. Components receive only required collaborators. Engine-specific actions stay in adapters, common semantics in shared Host ABI.

**Acceptance:** sync/async invocation, timeout/cancellation, execution queries, dual-engine Host ABI, logs, and reporting satisfy target contracts. If interfaces or ABI change, update SDKs and rebuild samples together, without old-binary compatibility.

**Exit:** manager no longer implements multiple state machines and loop details; mutations have identifiable owners; a new instance policy does not require archive or HTTP changes.

**Rollback:** revert code, callers, and matching environments together, without compatibility layers retaining two execution paths. Leave queue capacity, scheduling, and retry policies alone unless explicitly needed by this batch.

## 6. P4: Explicit Lifecycle

**SMS periodic maintenance:** constructing `SmsServiceImpl` restores the service without starting periodic work. Task dependency validation uses the records already loaded and finishes its attempts before returning; a derived-state write failure still logs a warning. After MCP bootstrap, the SMS entry point starts one non-clonable [SmsMaintenance](../src/sms/maintenance.rs) owner for control-plane cleanup, assignment reconciliation and ProjectFS garbage collection. A heartbeat restores node liveness; a second scan no longer infers an online transition from elapsed time.

On normal shutdown no new pass starts, and an active pass may finish. The entry point joins the three workers within the same five-second deadline as the listeners; timeout returns an error rather than claiming a successful drain. This batch does not reorder transport shutdown or immediately supervise worker failures at process level.

**SMS maintenance verification:** 421 targeted cases passed, including a blocked cleanup that must finish before shutdown returns and a gRPC test covering construction, explicit startup and post-shutdown inactivity. Full `make test` passed both integration suites, 1100 WasmEdge and 1104 Wasmi library cases, 242 Admin and 52 Console cases. The existing RocksDB retained-RSS growth check passed on both backends with its original 56 MiB threshold.

**Spearlet execution workers:** the process starts [ExecutionWorkers](../src/spearlet/execution/manager/workers.rs) once; cloning a service does not create dispatch, event or maintenance tasks. Shutdown rejects new invocations, cancels requests still waiting for permits, and joins dispatched calls and active maintenance passes. Instance lifecycle and async completions stay live during native retirement; the lifecycle queue drains before the completion queue. Only normal return confirms all these workers have exited. The process shares one five-second deadline between execution workers and listeners; timeout is an error, not proof a blocking native call exited. Registration heartbeat, controller joins and ordered listener drain remain separate work.

**Execution worker verification:** 424 targeted cases passed (six new or strengthened). Full `make test` passed 1101 WasmEdge and 1105 Wasmi library cases, both integration suites, 242 Admin and 52 Console cases. RocksDB retained RSS grew by 58,589,184 and 35,651,584 bytes respectively, both below the original 56 MiB threshold. The first result left only 128 KiB of headroom; this does not establish that the historical variation is resolved.

**Spearlet controllers:** the process consumes the assembled controller group and retains one [RunningControllers](../src/spearlet/controller.rs) owner. With automatic registration enabled, heartbeat and reconciliation belong to the same group. Requesting SMS connectivity without automatic registration still enables reconciliation without heartbeat. Any early return or panic triggers process shutdown; an empty group waits for an external stop. Shutdown signals the whole group before waiting for active task reconciliation and local model cleanup. Controllers, execution workers and listeners share a five-second deadline; timeout is not a successful drain. MCP hostcalls read shared snapshots without starting or stopping synchronization. The next batch orders external HTTP and internal gRPC shutdown.

**Controller verification:** the published targeted report records 429 passes, including six new or modified cases. Independent full `make test` passed 1103 WasmEdge and 1107 Wasmi library cases, both integration suites, 242 Admin and 52 Console cases. RocksDB retained RSS differences between dataset sizes were 36,159,488 and 24,887,296 bytes respectively, both below the original 56 MiB limit.

**Transport listeners:** [ProcessListeners](../src/network/listeners.rs) owns the listener tasks in both binaries. Normal shutdown first drains the HTTP gateway and enabled Web Admin so inflight requests can still open internal RPCs. It then drains gRPC before stopping SMS maintenance or the Spearlet controllers and execution workers. All stages share one five-second deadline. An early listener exit triggers process shutdown; a timeout is not a successful drain. This batch neither guarantees that upgraded WebSocket sessions exit nor treats launching a listener task as readiness.

**Transport verification:** the published report records 432 targeted passes. The three new [transport tests](../tests/transport_drain_tests.rs) verify a fresh RPC from an admitted HTTP handler during drain, a shared deadline across gateway, Admin and gRPC, and peer shutdown after a bind failure. Independent `make test` passed both integration suites, 1103 WasmEdge and 1107 Wasmi library tests, 242 Admin and 52 Console tests. The RocksDB retained RSS differences were 32,194,560 and 41,254,912 bytes respectively, below the original 56 MiB limit.

**Listener startup:** SMS and Spearlet use [BoundListeners](../src/network/bound_listeners.rs) to bind gRPC, HTTP and enabled Admin ports before starting their serving loops, periodic maintenance or execution workers. If a later bind fails, earlier sockets are released without first handling requests. Servers take ownership of the original sockets without rebinding; gateways connect to the assigned gRPC port. Successful binding establishes port ownership, not control-plane readiness.

**Startup verification:** all 435 targeted cases passed, seven new or modified. Real-socket tests cover HTTP and Admin bind conflicts, immediate retry after failure, and an inflight request using the prebound SMS gRPC server. Independent `make test` passed 1103 WasmEdge and 1107 Wasmi library tests, both integration suites, 242 Admin and 52 Console cases. Both RocksDB RSS differences remained below the existing 56 MiB threshold.

**Mandatory SMS recovery:** the [service constructor](../src/sms/service.rs) returns a `Result`. Opening KV, initializing credentials and file stores, restoring the persisted MCP registry, Task membership and registry, and rebuilding file consumer protection must succeed before binding ports. An unreadable MCP record is not an empty registry. Failures retain the stage and underlying cause without resetting databases or falling back to memory. Derived operational state refresh, orphan cleanup and stale execution reconciliation remain best effort, not readiness prerequisites.

**Recovery verification:** [subprocess tests](../tests/sms_recovery_tests.rs) seed corrupt Task and MCP records separately and deliberately occupy the gRPC port. The real SMS binary exits with code 1 and the repository decode error, not a bind failure or panic. Reopening RocksDB confirms that both the corrupt record and an unrelated key retain their original bytes. A separate test verifies that a locked index KV releases the previously opened metadata KV. All 438 targeted cases passed. Independent `make test` passed 1104 WasmEdge and 1108 Wasmi library tests, both integration suites, 242 Admin and 52 Console cases; both RocksDB RSS checks passed their original threshold.

**Gateway readiness:** the SMS and Spearlet HTTP gateways expose `GET /readyz`. The probe reuses the business clients' local gRPC channel and calls `grpc.health.v1.Health/Check`. Only a process-level `SERVING` reply within one second returns HTTP 200. RPC errors, timeouts, non-serving replies and probes withdrawn during drain return 503; after the HTTP listener exits, it is unreachable. This checks the local HTTP-to-gRPC request path, not remote SMS registration, model backend availability or Web Admin reachability. Helm uses `/readyz` for readiness and retains `/health` for liveness.

**Readiness verification:** [real gateway tests](../tests/gateway_readiness_tests.rs) exercise both processes' transports. With a bound but non-serving gRPC port, `/health` returns 200 and `/readyz` returns 503; once RPC serving starts, the same gateway returns 200 from `/readyz`. Additional tests cover non-serving replies, recovery and a probe interrupted by drain. All 450 targeted cases passed. Independent `make test` passed 1106 WasmEdge and 1110 Wasmi library tests, both integration suites, 242 Admin and 52 Console cases. Helm lint and rendered probe checks passed for both Spearlet workload kinds.

This is a separate behavior-sensitive phase; moving code and compiling tests is insufficient acceptance.

1. **Structure batch:** extract SMS/Spearlet composition and order initialization directly by target dependencies, removing implicit constructor spawns. Reuse useful factories without universal repository containers or old startup entry points.
2. **Ownership batch:** introduce one lifecycle owner retaining task handles; clonable services provide access only. Define cancellation, exit errors, and joining for every process loop. Execution owners manage per-execution tasks.
3. **Shutdown batch:** stop new work, drain inflight requests, and retain internal gRPC dependencies still needed by HTTP/Admin. Stop dependencies only after writes reach existing completion boundaries, then release storage. Abandon unclosed ProjectFS handles without committing.
4. **Startup/recovery batch:** define the new version's own recovery and readiness, without old-data conversion. Clean up started components on failure. Start with explicit initialization-complete signals; add finite replay high-water marks/checkpoints only for actual replay dependencies, not a speculative recovery framework.

**Shutdown acceptance matrix**

| Scenario | Verified behavior and boundary |
|---|---|
| Normal and repeated shutdown | [Real processes](../tests/process_shutdown_tests.rs) receive SIGTERM after readiness, exit successfully and release their HTTP ports. SIGINT uses the same one-shot shutdown path; consuming owners cannot be joined twice. Draining Task writes again returns immediately. |
| Partial startup and mandatory recovery failure | [Bind failures](../tests/transport_drain_tests.rs) release previously bound sockets; [corrupt records](../tests/sms_recovery_tests.rs) return the underlying error before binding without clearing storage. |
| Background panic or early exit | An [SMS maintenance panic](../src/sms/maintenance/tests.rs) or [early Spearlet controller exit](../src/spearlet/controller/tests.rs) can trigger supervision; peers must still be joined. |
| Inflight requests and total deadline | [Transport tests](../tests/transport_drain_tests.rs) open a new internal RPC during HTTP drain. Listeners share one five-second budget; a timeout is not success. |
| Admitted writes holding locks | [TaskMutationTracker](../src/sms/tasks/mutation_tracker.rs) covers registration, observations, deletion requests and finalization. Dropping the RPC does not cancel the write. After listeners and maintenance producers exit, close write admission and wait for the last commit or compensation. A [paused commit](../src/sms/tasks/registration/tests/persistence.rs) verifies lock ownership, durable results and rejection of late work. |
| Blocked Wasm and unpublished files | [Guest contracts on both engines](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/execution_cancellation.rs) exercise instance stop during blocked ASR I/O and join the worker. [ProjectFS tests](../src/sms/project_fs/runtime_tests.rs) show unclosed writes are not published on exit. This does not imply arbitrary native code is interruptible. |

All 453 targeted cases passed. Independent `make test` passed 1107 WasmEdge and 1111 Wasmi library tests, both integration suites, 242 Admin and 52 Console tests, without changing the RocksDB RSS threshold. Five seconds bounds application drain, not OS process exit: dropping the Tokio runtime can still wait for non-interruptible native work. Upgraded WebSocket sessions are outside the HTTP listener drain guarantee.

Verify that critical loops actually exit, not just that cancellation flags change; report remaining components after timeout. Tokio abort may not stop native blocking work. A process-exit escalation policy may be needed but requires a separate decision.

**Exit:** owner inventory covers migrated tasks; readiness follows required recovery and listener readiness; shutdown admits no new writes or implicit file commits; startup failure preserves data.

**Rollback:** restore matching code and environments as in Section 1. Do not hide recovery failures by swallowing initialization errors or clearing new-version data. There are no legacy migration guards or upgrade branches to maintain.

## 7. P5: Frontend Sharing and Modularity

### P5.1 Neutral Shared Package

Both apps consume the private [@spear/web-ui package](../packages/web-ui/package.json) via `file:../packages/web-ui` and its explicit exports. Each owns its lockfile, React installation, business catalogs and build; neither imports the other's source.

Vitest reuses each application's Vite JSX and resolution settings. Tailwind scans the shared source; CSS enters via the package export. The package has no application API dependency. Theme choices persist only in `SP_THEME`; peer tabs apply changes without writing them back.

**Acceptance:** both apps install/build/test independently; native button events, keyboard focus, dark theme, four font sizes, language switching, same-origin preference synchronization, and narrow layouts work. New-version preferences persist, without importing or supporting old keys.

**Browser verification:** with both production pages on one origin, Tab and Enter activated the focused theme button. The peer page applied dark mode, all four sizes and Chinese, retained the preferences after reload, and neither document overflowed a 390px viewport at the largest size.

**P5.1 accepted.** Both apps passed independent installs and production builds. `make test` passed: 1,107 WasmEdge and 1,111 Wasmi library tests, integration suites, 244 Admin and 53 Console tests. Both Dockerfiles built through `web_builder` (not a full runtime image test). The targeted report `32767d0d-3f6f-4623-b617-421afed85652` recorded 456 passes, including 25 new or modified cases.

### P5.2 Task Page

[TasksPage](../web-admin/src/features/tasks/TasksPage.tsx) owns routing, list queries and the active dialog; [TaskTable](../web-admin/src/features/tasks/TaskTable.tsx) renders rows without copying server state. The [creation dialog](../web-admin/src/features/tasks/create/CreateTaskDialog.tsx) owns one [draft](../web-admin/src/features/tasks/create/useTaskDraft.ts) per mount. It reuses template payload conversion and reads the MCP catalog only after a template is chosen. A successful mutation invalidates the tasks query family, including its summaries.

**Acceptance:** Project selection, template changes, MCP defaults/explicit empty selection, drafts retained on submission failure, delete confirmation, pagination/filtering, and URL state.

**Verification:** the [page tests](../web-admin/src/features/tasks/TasksPage.test.tsx) exercise retry, template changes, explicit MCP selections, project filters, pagination and deletion confirmation. Headless Chrome loaded the production bundle at 390px against an isolated HTTP fixture: a 503 retained the draft, retry sent the same payload, and success dismissed the dialog.

**P5.2 accepted.** Admin production build, TypeScript and scoped lint passed. Independent `make test` passed both Rust engines (1,107/1,111 library tests), integration tests, Admin (247) and Console (53). Targeted report `1a001952-cce8-409d-993a-095c295292a2`: 459 passed, including four new or strengthened cases.

### P5.3 Console Connections

[useSpearConnection](../web-console/src/hooks/useSpearConnection.ts) owns live clients by conversation, [assistantTurn](../web-console/src/models/assistantTurn.ts) transforms messages without I/O, and [streamProtocol](../web-console/src/streamProtocol.ts) supplies SSF metadata to the existing client. A retired socket cannot clear its replacement's pending reply. Only the conversation store holds the transcript.

**Acceptance:** connect/intentional disconnect/failure, conversation switching, streaming message ownership, late chunks, dialog dismissal, and keyboard interactions. Refactoring must not remount the entire application.

**Verification:** [lifecycle tests](../web-console/src/hooks/connectionLifecycle.test.tsx) cover interleaved conversations, deferred updates, replaced connections, partial sends and unmount. In Chrome at 390px, the production bundle dismissed the drawer with Escape, opened both SSF streams, sent a text turn, rendered the reply and recorded a 1011 close. This used an isolated loopback WebSocket endpoint, not a deployed SMS.

**Exit:** no cross-app source imports or shared-to-app dependencies; pages/hooks have clear state ownership. Run lint, type checking, production builds, and component/browser regressions.

**P5.3 accepted.** A browser switch to a new chat before delivery left it empty; the reply appeared only in the original chat. Both apps passed lint, type checking and production builds. Independent `make test` passed the WasmEdge/Wasmi library suites (1,107/1,111), integration tests, Admin (247) and Console (59). Targeted report `b959ffb6-6801-4c95-8eb8-e8a6ee38d1ee`: 468 passed, including nine new or modified cases.

**Rollback:** revert the shared package and both apps' dependencies together; page and connection changes may roll back independently. Old versions need not read new preferences or conversation formats. Use isolated test profiles without automatically clearing users' browser data.

## 8. P6: Constraints, Documentation, and Legacy Cleanup

Start the inventory in P0 and tighten it after each phase, not only at the end.

- Protect migrated modules with Rust visibility. Add targeted checks preventing storage-to-application, shared-UI-to-app, and migrated-domain-rule-to-transport dependencies.
- Record each exception's owner, scope, and removal phase. Block new violations; warn about historical size. Do not lower lint standards or skip tests to remove warnings.
- Update bilingual module entry guides and test entry points. Distinguish Current, Proposed, and Historical documentation, with explicit supersession notices.
- Delete old entry points, duplicate mappers, unused imports, and unreachable paths within each feature batch. P6 checks omissions; do not defer compatibility-facade removal until the end.
- Split crates only for demonstrated reuse, build cost, or isolation benefits. SDK, protocol, and Host ABI contracts matter more than directory uniformity.

**Exit:** migrated boundaries have no unexplained reverse dependencies; mutation entry points and task owners are discoverable; docs distinguish plans from implementation; common extensions have clear homes.

**Acceptance:** the [module ownership map](module-owners-en.md) identifies mutation entry points, background tasks, transport adapters, and their tests. The existing `make test` target discovers the Rust and frontend boundary checks. They inspect direct source dependencies in migrated modules; they do not expand Rust macros or prove the full transitive graph is acyclic.

- `make test NOCAPTURE=1` passed: the WasmEdge and Wasmi library suites with RocksDB passed 1107 and 1111 tests respectively, and both integration stages completed. Retained RSS grew by 34.0 and 30.5 MiB respectively between the 8 MiB and 64 MiB datasets, below the unchanged 56 MiB limit.
- The final Rust guard was also verified with `--locked` under each engine with RocksDB. Both tests passed in each configuration, including fixture coverage for inline-module relative paths and generated gRPC client imports.
- Admin passed 250 tests (including 3 boundary checks); Console passed 60 (including 1 boundary check). Both passed `tsc -b` and lint independently. This batch did not change business protocols or validate live model services requiring external configuration.

**Rollback:** withdraw and correct inaccurate checks when necessary, without expanding production exceptions or deleting valid tests. Do not create empty directories for unimplemented modules.

## 9. Testing and Correctness Gates

| Change | Minimum checks per batch | Phase integration checks |
| --- | --- | --- |
| Pure rules/use cases | Rules, failure branches, compensation, idempotency, adapter contracts | Relevant SMS or execution integration tests |
| Storage errors/repositories | Memory and real RocksDB contracts, mapping, recovery, pagination | Relevant persistence/resource tests |
| Execution/Host ABI | Completion, cancellation, terminal races, handle release | Separate Wasmi and WasmEdge runs |
| Lifecycle | Partial startup failure, cancellation/join, draining, timeout | Process startup/shutdown and actual engines |
| Frontend | Components, hooks, language/theme/font size, request contracts | Both builds/lints, browser accessibility and narrow-layout regressions |

Existing repository command entry points:

```bash
# Default matrix: both engines and web tests / 默认矩阵：双引擎及前端测试
make test
# Per-engine acceptance / 分引擎验收
make test-wasmi RUN_WEB_TESTS=0
make test-wasmedge RUN_WEB_TESTS=0
# Frontend acceptance / 前端验收
make test-web
make web-admin-build web-console-build
make web-admin-lint web-console-lint
```

`make test` defaults to both engines only when extra `FEATURES` are unset. With `FEATURES`, the Makefile selects one backend. One successful run does not prove every feature combination, and `--all-features` does not replace the supported engine matrix.

For RustFS changes, follow [ProjectFS validation](project-filesystem-validation-en.md) and [storage constraints](storage-backend-cleanup-en.md), enabling `sms-rustfs` and real-service acceptance. State missing-environment blockers explicitly rather than count unexecuted checks as passes. Do not clear user databases or delete volumes.

Each PR validates target interfaces, serialization round trips, new-version restart recovery, mutual exclusion/commit order, permissions, resource limits, and consistency across affected callers. Add no legacy-format reads, mixed-version, old-data migration, or data-preserving downgrade tests. Update invalidated tests according to their original validation goals rather than delete assertions or skip cases; use barriers/notifications or controlled fakes for failures. Coverage cannot replace concurrency and recovery contracts.

## 10. First Batch and Completion Criteria

**Consolidate event mechanisms before P0 + P1.1, without migrating the entire repository at once.**

Prerequisite batches follow responsibilities:

1. Assignment: implemented [authoritative queries, immediate RPC hints, and independent periodic reconciliation](assignment-reconciliation-en.md), removing assignment event publication and subscription.
2. Task: [lifecycle polling and full deletion compensation](task-events-subscriber-en.md) are implemented, removing the Spearlet subscriber/cursor. Zero replicas do not mean deletion is complete. Live configuration replacement is not added; public Task event publication has also been removed.
3. Instance/Execution: records, history indexes, and instance views now use explicit atomic commits; background projectors are removed. See the [commit contract](instance-execution-index-commits-en.md).
4. Cleanup implemented: no production subscribers remain; public streams, event publishing, protocol DTOs and the bus are removed. Reliable records and specialized watches remain; see [public event transport retirement](event-transport-retirement-en.md).

Then the Task registration pilot has three reviewable deliverables:

1. Document Task registration steps and failure matrix, with a relevant test baseline.
2. Implement registration directly and update RPC and related callers. Adjust models/persistence where needed, remove old entry points, and validate commit and concurrency correctness.
3. Narrow state access for that use case, update module documentation, and demonstrate tests without full SMS startup.

Each PR briefly describes target responsibilities/invariants, state owners, necessary breaking changes and updated callers, actual tests, old-code removal, and environment requirements. No additional compatibility checklist or separate ADR is required; add dedicated explanations only when a decision's impact is unclear.

If the pilot only moves functions but still requires the whole `SmsServiceImpl` or publicly exposed internals, it **has not achieved the architecture goal**. Adjust boundaries before replication. Success means less code must be understood and changed together, not a deeper directory tree.
