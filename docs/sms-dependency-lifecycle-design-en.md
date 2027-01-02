# SMS Dependency Organization and Lifecycle Design

Status: historical proposal, superseded by the [modular architecture design](architecture-modularity-design-en.md) and [phased roadmap](architecture-modularity-roadmap-en.md). It is no longer the current implementation plan. The body is retained for reference; structures such as `StorageResources` and `SmsRepositories` are neither requirements of the new proposal nor claims of implementation.

[中文](sms-dependency-lifecycle-design-zh.md)

## 1. Decision and Scope

Use a **Composition Root, explicit constructor injection, cohesive domain boundaries, and process-level lifecycle ownership**.

This is not a StorageManager that handles every operation, nor a requirement to add interfaces to every type. Storage resources, domain repositories, application services, and background tasks have distinct responsibilities; the startup entry point connects them.

This design addresses three problems:

- The `SmsServiceImpl` constructor creates dependencies, restores data, and starts background tasks, making independent reasoning and testing difficult.
- `SmsRuntimeStores` mixes repositories, services, and indexes under an inaccurate name.
- Shared-instance identity and background-task ownership are partly implicit in construction and `Arc` references, without a complete shutdown contract.

Unchanged: RPC/HTTP contracts, KV keys and serialization, Objects/ProjectFS namespaces, credential encryption format, RocksDB/Memory selection, and existing cache budgets. No Moka, DI framework, new database, generic transaction framework, or multiple-SMS-writer support is introduced.

## 2. Current Implementation and Evidence

| Location | Actual responsibility | Design implication |
| --- | --- | --- |
| `SmsRuntimeStores` / `build_runtime_stores` in [runtime.rs](../src/sms/runtime.rs) | Opens two KV resources and constructs repositories, credentials, execution indexes, and the filesystem | Evolve the existing composition entry point instead of adding a parallel path |
| `new_with_process_shared_state` in [service.rs](../src/sms/service.rs) | Extracts dependencies, constructs Mailbox, Objects, and Task context, restores state, and starts tasks | Separate phases; reducing local variable count is not the sole objective |
| [tasks/domain.rs](../src/sms/tasks/domain.rs) | Groups TaskRegistry, repositories, and validation | Preserve this cohesive boundary |
| [admin_credentials.rs](../src/sms/admin_credentials.rs) | Snapshot persistence, memory state, encryption, validation, and Watch | Currently a service/state object, not something to merely rename Repository |
| [main.rs](../src/apps/sms/main.rs) | Creates one SMS service, shares Objects dependencies with HTTP/Admin, and manages listeners | Production already shares instances; do not claim every listener reopens databases |
| [ProjectFS lifecycle](../src/sms/project_fs/maintenance.rs) | Internally spawns a worker with a weak reference; index projectors have been replaced by [atomic commits](instance-execution-index-commits-en.md) | Weak references avoid one retention pattern but do not provide awaitable shutdown |

`SmsProcessSharedState` currently groups only assignment, backend registry, and placement. Passing the same bundle to multiple full constructor calls does not also share other database handles, filesystem services, or worker loops.

`Arc::clone()` does not copy databases or business data. The concern is composition and lifecycle, not substantial memory overhead caused by these clones.

## 3. Target Architecture

```mermaid
flowchart TD
    Main["SMS main / process host"] --> Runtime["SmsRuntime / composition and lifecycle owner"]
    Runtime --> Storage["StorageResources / metadata_kv + index_kv"]
    Storage --> Repos["SmsRepositories / assembly-only bundle"]
    Repos --> Domain["Domain services and contexts"]
    Content["OpenDAL content adapters"] --> Domain
    Runtime --> Workers["Managed background tasks"]
    Workers --> Domain
    Main --> Adapters["gRPC / HTTP / Web Admin"]
    Adapters --> Domain
```

Arrows denote creation or use, not a requirement for every layer to retain entire bundles. HTTP/Admin retain their existing gRPC clients; the in-process Objects sharing path stays unchanged. Architectural consistency must not introduce additional network hops.

### 3.1 StorageResources: Infrastructure Resources

- Private to composition; holds shared `metadata_kv` and `index_kv` handles, preserving configuration validation and cache-budget allocation.
- Within one SMS application instance, initialize each configured physical database once; grouping types must not accidentally merge distinct logical storage paths.
- Opens and supplies resources without knowing Task, Credential, or Project business semantics.
- Existing Objects/ProjectFS factories create OpenDAL adapters from their respective configurations; the two data namespaces must remain separate.
- Exposes neither raw KV to handlers nor dynamic lookups such as `get_repository(name)`.

### 3.2 SmsRepositories: A Typed Assembly-Only Bundle

Collect the existing AI Backend, MCP, Mailbox, Task snapshot, Task operational-state, Project, and Object consumer repository handles.

The bundle simplifies construction and wiring; it is not a global container passed to every business module. Assembly may consume it, while actual consumers retain repositories through `Arc`.

Repository implementations stay in their domain directories. Reuse interfaces such as `AiBackendRepository`; do not mandate a trait/implementation pair where neither substitution nor test isolation requires one. Keep ProjectFS's internal repository encapsulated rather than exposing it to make the list look uniform.

### 3.3 Domain Services and Contexts

| Domain | Organization in this refactor | Responsibilities it should not acquire |
| --- | --- | --- |
| Task | Reuse `TaskDomainContext`, with explicit cross-domain validation dependencies | Opening databases or starting global workers |
| Objects | Preserve paired assembly of `SharedBlobStore` and the same `ObjectConsumerRepository` | Managing the ProjectFS tree |
| ProjectFS | One `ProjectFileSystem` coordinates metadata, content, handles, and locks | Managing Objects lifecycles |
| AI Backend | Reuse existing Repository / Service separation | Fetching the global runtime |
| Mailbox | Retain its three explicit constructor dependencies | Receiving all SMS repositories |
| Credentials | Retain `AdminCredentialsState` as a service for now | Pretending to be a pure repository for naming consistency |
| Indexes | Preserve atomic record/index ownership | Being forced into a generic CRUD repository |
| Global settings | Keep the existing lightweight implementation | Introducing an empty Context around one object |

Introduce another domain Context only when several collaborators share real invariants and travel together at multiple call sites. Do not mechanically create `XxxManager` types based on field count.

### 3.4 SmsRuntime and Transport Adapters

`SmsRuntime` is the lifecycle owner held by the process host, not a freely accessible Service Locator. It builds, restores, starts, and stops components, exposing clonable RPC service handles and explicitly scoped gateway dependencies.

`SmsServiceImpl` may continue implementing the existing tonic service traits; phase one need not split it into dozens of RPC types. Its constructor takes assembled dependencies, without opening databases or implicitly starting loops. Business modules must not depend on the entire `SmsRuntime` or reference the process host.

Initially retain existing RPC service fields where useful and migrate access domain by domain. Do not hide every dependency behind one `runtime` field merely to shrink the top-level field count.

## 4. Ownership and Consistency

| Object | Ownership and sharing rule |
| --- | --- |
| KV / OpenDAL handles | Created per resource configuration and shared by consumers, not recreated per request or listener |
| Objects consumer coordinator | BlobStore, Task reference updates, HTTP, and Admin use the same instance and lifecycle lock |
| Project repository / ProjectFS | All entry points share membership coordination and file handles; sharing KV while recreating locks is insufficient |
| TaskRegistry / execution index | Share one set of instances within the SMS application |
| Credential state and Watch | One state instance owns one revision sequence; do not copy snapshots per listener |
| Worker handles and cancellation signals | Managed exclusively by the process-level owner; cloning RPC handles never restarts workers |

A shared database is not a shared application lock, and a shared bundle provides no atomic transaction across KV stores or content storage. Preserve domain locks, existing atomic batches, lock ordering, content publication, and failure recovery protocols.

The single-SMS-writer boundary remains. Multiple processes require separate lease, fencing, or CAS design; this refactor does not establish active multi-writer support.

## 5. Explicit Startup Protocol

The target is `build -> restore -> start -> serve`, implemented incrementally. Reordering startup must not be presented as a purely structural change.

1. **Build**: Validate configuration, open storage, and construct repositories and domain services. Return a contextual `Result` identifying the stage and component; never hide failures through Memory fallback. Start no persistent workers. Explicitly preserve and document existing side effects such as bucket checks and index initialization.
2. **Restore**: Perform data validation and recovery required before serving. On failure, do not admit business traffic or erase data and retry.
3. **Start**: Start registered, cancellable, awaitable workers. If listener binding or worker startup fails, reclaim already-started resources belonging to this application.
4. **Serve**: Announce readiness only after required recovery completes and listeners bind successfully. Cloning services clones handles only.

Target recovery dependencies:

- Complete ProjectFS index initialization and legacy-state checks before file access or GC.
- Validate Task Project membership and restore Objects consumer protection before deletion or Task mutations become available.
- Restore TaskRegistry and ProjectFS file-consumer relationships before assignment or cleanup that depends on them.
- Restore persisted MCP records before loading configuration-directory entries, preserving the current override order.
- Index state is committed directly; no replay barrier remains. See [public event transport retirement](event-transport-retirement-en.md).

Index recovery depends on opening and, when required, synchronizing the authoritative KV store, not event replay.

### 5.1 Failure Policy

| Category | Target handling |
| --- | --- |
| KV opening, content initialization, authoritative Task/Project validation, consumer-protection restoration | Fail startup, remain unready, and preserve the original cause |
| Authoritative index storage cannot be opened or synchronized | Remain unready and return a diagnosable error instead of substituting an empty index |
| MCP restoration, derived-state scanning, orphan/stale execution cleanup | Phase one preserves current warn/retry or background policies; making these blocking requires an explicit change |
| One operational failure in a periodic worker | Preserve existing logging and next-iteration retry behavior; do not rebuild the entire runtime automatically |
| Unexpected exit or panic of a critical persistent worker | Add detection in the lifecycle phase, withdraw readiness, and initiate bounded shutdown without a generic auto-restart framework |

This structural refactor must not turn Task `Unknown` readiness into `Blocked`, or change the initial periodic tick to work around tests.

## 6. Background Tasks and Shutdown

Register the startup Task operational-state scan, cleanup, assignment reconciliation, ProjectFS maintenance, and the node-liveness task currently in main. Before merging the two node-cleanup paths, compare status and event semantics; do not simply delete one.

Use existing Tokio / tokio-util capabilities: cancellation signals and an owned collection of task handles suffice. Introduce no generic scheduler. Register process-level workers, not every request task in a global container.

Target shutdown order:

1. Withdraw readiness, stop admitting new external business requests, and stop periodic workers from initiating new operations.
2. Allow in-flight HTTP/Admin requests to drain; they may still need gRPC, so do not close their internal dependency first. Then drain direct gRPC requests. When they share a listener, distinguish admission at the request level rather than assuming separate ports.
3. Keep components needed by in-flight atomic writes alive until publication reaches a safe boundary. Cancellation must not simply drop a lock-holding persistence operation.
4. After requests drain, abandon remaining ProjectFS write handles without explicit close; shutdown is not a commit. Stop and await remaining workers.
5. Release storage handles last. Preserve existing durability/sync contracts; dropping handles is not a physical power-loss guarantee.

Use one overall shutdown deadline, initially reusing the existing exit-time budget. On timeout, report unfinished components and perform controlled abort. Aborting cannot guarantee that native storage calls already submitted to blocking threads stop; rely on their existing commit/recovery protocols. Unconfirmed outcomes after timeout must not be reported as success.

`Drop` provides cancellation/abort fallback only, not asynchronous draining. Production and integration tests explicitly await shutdown. The structural phase must not claim these shutdown concerns are already solved.

## 7. Module Layout and Naming

Follow standard Rust module organization and separate responsibilities beneath the existing runtime:

```text
src/sms/runtime.rs                 Small composition entry point, types, module declarations
src/sms/runtime/storage.rs         KV configuration, opening, StorageResources
src/sms/runtime/repositories.rs    Private repository bundle and construction
src/sms/runtime/assembly.rs        Domain service wiring
src/sms/runtime/recovery.rs        Startup recovery and dependency order
src/sms/runtime/background.rs      Worker registration and shutdown
src/sms/runtime/cache_budget.rs    Existing cache-budget implementation
src/sms/service.rs                 RPC service and thin construction entry point
```

This is the target responsibility map, not a demand to create every file immediately. Short, cohesive code may remain together. Repository implementations do not move into runtime, and domain rules do not move into assembly. Use `pub` only for entry points required by the separate binary crate; prefer private or `pub(crate)` elsewhere.

Naming: Repository denotes persistence access; Service denotes business use cases; Context denotes cohesive collaborators; Runtime denotes running-system ownership. Keep meaningful State/Index names rather than mechanically renaming the entire repository.

## 8. Subsequent Credential Separation

First place `AdminCredentialsState` in the correct architectural category. If separated later:

- `CredentialRepository` persists encrypted records and revisions; it does not offer a generic list returning plaintext by default.
- `CredentialService` owns encryption, validation, reference protection, and Watch.
- Initially preserve the single-key snapshot format; per-record storage or removal of whole-snapshot memory residency is a separate data-model decision.
- Persistence failure must not let memory state or Watch revisions claim success; deletion reference checks require coordination with reference writes.
- Layering must not increase secret exposure through HTTP/RPC views, or log plaintext, master keys, or credential-bearing configuration.

These are subsequent acceptance constraints, not claims that the current implementation meets all of them. Do not incidentally rewrite credential protocols during composition cleanup.

## 9. Incremental Delivery and Acceptance

| Phase | Change | Exit criteria |
| --- | --- | --- |
| A: Composition cleanup | Extract resource/repository assembly and recovery functions, reduce temporary field clones, replace mixed `SmsRuntimeStores` | Existing constructors may delegate to the new path; startup order, failure policy, and formats remain unchanged; shared-instance regressions pass |
| B: Runtime ownership | Main owns one runtime; construction starts no implicit workers; register cancel/join and failure cleanup | Multiple adapters neither reopen databases nor duplicate loops; failed startup and normal shutdown leave no workers |
| C: Startup readiness | Establish recovery dependencies, index readiness, admission, and staged draining | Deterministic index-recovery, recovery-failure, and request-drain tests; document every behavioral difference |
| D: Domain cleanup as needed | Separately assess credential layering and memory/persistence models | Independent design and tests, not a prerequisite for A-C |

During migration, old constructors may delegate only to the single assembly implementation, never retain a second build path. Tests must not hide owners in a global registry; fixtures explicitly own runtimes. Once callers migrate, remove unused bridges and superseded `SmsProcessSharedState`, preserving the intent of shared-state tests.

Acceptance matrix:

| Scenario | Required evidence |
| --- | --- |
| Instance sharing | `Arc::ptr_eq` for repositories, consumer coordinator, ProjectFS and indexes, plus consistent cross-entry read/write behavior |
| Test isolation | Independent Memory KV and temporary content directories per fixture; two runtimes share no state |
| Persistent recovery | Close and reopen temporary RocksDB; records and reference protection survive without path/key changes |
| Objects deletion | Concurrent reference updates and deletion remain protected; final counts alone are insufficient |
| ProjectFS | Preserve close-time commit, abandonment without close, owner cleanup, Project isolation, and GC contracts |
| Startup barrier | Pause recovery with notifications/barriers and verify no business admission before readiness; do not infer completion from sleep |
| Startup failure | Inject failures during storage, recovery, and listener binding; started tasks exit and data is not cleared |
| Shutdown and cloning | Clone starts no workers; cancellation completes joins; in-flight writes and dependent requests drain in order |
| Regression scope | Run default dual-engine `make test`; explicitly compile the `sms-rustfs` path and separately execute real RustFS tests |

Unavailable Docker, ignored tests not explicitly executed, or disabled live flags must be reported as unverified, never as actual E2E success. Retain meaningful assertions; do not narrow tests or suppress warnings to obtain a passing result.

## 10. Tradeoffs and Related Designs

- Explicit composition instead of a DI framework: compile-time-visible, navigable dependencies without runtime type lookup.
- Assembly-only bundles instead of a universal storage facade: centralize creation without erasing domain contracts.
- Existing domain boundaries instead of wrapping every repository in a Service: avoid forwarding layers without business meaning.
- Owned workers instead of scattered spawn calls: modest lifecycle code in exchange for verifiable shutdown and test isolation.
- Do not hide complexity merely to shorten `service.rs`; success means clear dependencies, correct sharing, diagnosable failures, and testable recovery and shutdown.

Related foundations: [metadata and caching](metadata-storage-cache-design-en.md), [Objects storage](objects-storage-en.md), [content storage](content-storage-en.md), [ProjectFS API](project-filesystem-api-en.md), [credential control plane](credential-control-plane-design-en.md), [module layout](rust-module-layout-en.md).
