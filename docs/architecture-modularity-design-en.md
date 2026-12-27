# Spear Modular Architecture Improvement Design

Status: design rationale. Its before/after diagrams describe the original proposal, not a live dependency graph. For what shipped, use the [current module owners](module-owners-en.md) and the phase-by-phase verification below the [roadmap](architecture-modularity-roadmap-en.md) milestones. This is not an exhaustive defect audit or performance assessment.

[中文](architecture-modularity-design-zh.md) · [Phased implementation details](architecture-modularity-roadmap-en.md)

## 1. Main Recommendation

**Start with responsibility, state mutation authority, and runtime ownership, not another storage layer.**

Keep the existing SMS and Spearlet deployment boundaries. Within each process, use a modular monolith: organize modules by business capability, connect workflows through a small number of explicit application services, and protect boundaries with private implementations and directional dependencies. Share infrastructure capabilities, not access to all business state.

The objective is not more directories, interfaces, or patterns. Developers should be able to answer:

1. Which module owns a particular rule?
2. What steps does a request execute, and where do side effects occur?
3. Who writes and reads each state, and how does failure recovery work?
4. Can a new implementation stay within its adapter and composition entry point?
5. How does a component start, stop, and run in an isolated test?

This proposal replaces the earlier [SMS dependency proposal](sms-dependency-lifecycle-design-en.md) as the current architecture direction. **It does not require `StorageResources`, `SmsRepositories`, or a unified storage container.** Keep the clear `metadata_kv` naming and useful implementations, without preserving the old architecture or data formats.

**Implementation premise: no compatibility with the old architecture, interface versions, or data.** Update affected code, protocol callers, SDKs, frontends, and samples together. Keep no legacy facades, aliases, forwarding layers, dual reads/writes, format migrators, or compatibility switches. Adopt new KV keys, encodings, paths, or browser storage formats directly when needed, without historical-data branches; permission to break compatibility is not a reason for gratuitous changes.

Use an empty environment for the new version's initial deployment and acceptance, without importing or restoring old-version data. **The new version must still provide reliable persistence, restart recovery, compensation, concurrency, and authorization.** This is not authorization to delete actual data now: use isolated new environments or explicitly designated empty namespaces, and confirm destructive deletion separately. Deploy matching versions; mixed-version operation and data-preserving downgrades are out of scope.

### 1.1 Before-and-After Architecture Comparison

Consolidate event mechanisms before broader modularization: Assignment state reconciliation → Task synchronization and full deletion → Instance/Execution index commits → removal of event infrastructure without consumers. The first two batches reuse immediate RPCs and independent polling without a new global event framework. Task configuration hot replacement is not added. Instance/Execution now use [explicit atomic commits](instance-execution-index-commits-en.md), with background projectors removed; unused public event infrastructure is also removed (see [public event transport retirement](event-transport-retirement-en.md)). The diagram describes the broader target, not completed replacement of every event flow.

![Spear architecture comparison: pre-refactor structure on the left, original target on the right](diagrams/architecture-modularity-comparison-en.png)

[Open scalable SVG](diagrams/architecture-modularity-comparison-en.svg) · [Open PNG](diagrams/architecture-modularity-comparison-en.png)

The diagram compares SMS, Spearlet, and frontend responsibilities row by row, omitting network links and secondary modules. Solid arrows represent calls, usage, or imports, not a complete static dependency graph. Dashed arrows represent composition and lifecycle management. A box may summarize several independent modules; it does not mandate shared state containers or new classes. Section 4 describes static dependency direction for domain interfaces.

| Comparison | Pre-refactor structure | Original target | Phase |
| --- | --- | --- | --- |
| SMS use-case boundaries | RPC and central service combine rules, writes, and compensation | Transport adapts protocols, complete use cases orchestrate, domains protect state | P1, P2 |
| KV dependency direction | Generic KV depends on SMS error types | KV owns storage errors; application boundaries convert them | P2 |
| Execution and lifecycle | Manager concentrates execution concerns and starts loops in constructors | Separate invocation, instances, and completion; independent owners start and stop tasks | P3, P4 |
| Frontend sharing and pages | Console imports Admin source; some pages concentrate responsibilities | Both apps depend on a neutral package; pages separate responsibilities | P5 |

Orange marks coupling identified before the refactor, not components that must be rewritten. Blue marks foundations to retain and evolve. Green marks the boundaries originally proposed. See the [roadmap](architecture-modularity-roadmap-en.md) for what shipped, acceptance evidence, and rollback by phase.

## 2. Pre-refactor Evidence

These are structural observations, not claims that every listed component has runtime defects. Line counts include comments and inline tests; they locate reading costs rather than dictate extraction.

| Observation | Current evidence | Problem to address |
| --- | --- | --- |
| Central SMS object has multiple responsibilities | [service.rs](../src/sms/service.rs), approximately 2,240 lines; `new_with_process_shared_state` creates dependencies, restores state, and starts loops; other `impl SmsServiceImpl` blocks live in RPC files | Splitting files has not necessarily created independent business boundaries |
| Task workflows depend on transport | [task_rpc.rs](../src/sms/task_rpc.rs) contains creation defaults, projection changes, snapshot persistence, consumer protection, compensation, and event publication | Complete use cases are difficult to understand and validate independently of tonic |
| Spearlet execution orchestration is concentrated | [manager.rs](../src/spearlet/execution/manager.rs), approximately 2,541 lines, covers admission, instance coordination, completion, archives, statistics, and background loops | One type has too many reasons to change and too broad a mutation surface |
| Lifecycle and shared handles are mixed | The same manager starts tasks in `new`, while its `Clone` does not carry the shutdown sender; [SMS main](../src/apps/sms/main.rs) starts another cleanup loop | Distinguish clonable access handles from the unique runtime owner |
| Gateway and Admin contain application orchestration | [endpoint_gateway.rs](../src/sms/handlers/endpoint_gateway.rs) handles admission, node selection, invocation waits, session binding, and WebSocket forwarding; [ai_backend_admin.rs](../src/sms/web_admin/ai_backend_admin.rs) combines request models, mapping, and multi-node preflight | Different reasons to change share entry-point files; not everything belongs in a generic handler |
| Infrastructure dependency is inverted | [storage/kv.rs](../src/storage/kv.rs) imports `sms::services::error::SmsError` | A generic KV error contract depends on SMS and constrains independent reuse |
| Frontend shared ownership is unclear | [Console i18n](../web-console/src/i18n/index.ts) and [ConsoleButton](../web-console/src/components/ConsoleButton.tsx) import `web-admin/src/shared` directly | Two applications consume shared capabilities located under one application |
| Pages owned several UI concerns | Before P5.2, the 901-line Tasks page contained both the list and the creation form | [TasksPage](../web-admin/src/features/tasks/TasksPage.tsx) now delegates form and table rendering; see [P5.2](architecture-modularity-roadmap-en.md#p52-task-page) |
| Documentation mixes history and current state | [Earlier architecture overview](project-architecture-overview-en.md) still describes historical elements such as Docker runtime; several topic roadmaps coexist | Clearly distinguish facts, proposals, and historical records to avoid extending obsolete architecture |

Existing foundations worth preserving:

- [AI Backend](../src/sms/ai_backends/mod.rs) already separates models, validators, services, and repositories.
- [ProjectFS](../src/sms/project_fs/mod.rs) encapsulates repositories, content, handles, and commits behind a domain entry point.
- [TaskDomainContext](../src/sms/tasks/domain.rs) already groups related collaborators; narrow its access rather than replace it wholesale.
- [Shared Host ABI](../src/spearlet/execution/runtime/wasm/shared_host_abi.rs) already separates shared semantics from dual-engine adapters.
- [TaskFilesClient](../src/spearlet/task_files.rs) already shares execution identity and file transport between MCP and Wasm.

## 3. Principles and Trade-offs

| Principle | Concrete application | Overengineering to avoid |
| --- | --- | --- |
| High cohesion, low coupling | Keep a capability's rules, use cases, persistence adapters, and tests together | Repository-wide controller/service/repository directory silos |
| Single responsibility | Separate protocol, workflow, persistence, and lifecycle by reason to change | Line-count-driven `impl` files that still access every field |
| Information hiding | Export business operations and required types; keep state private | Treating `pub(crate)` as an API for every module |
| Dependency inversion | Rules do not depend on HTTP, tonic, or engines; adapters perform conversion | A redundant trait for every struct |
| Explicit dependencies | Constructors receive actual collaborators; composition connects them | Global `AppContext`, universal Manager, or string-based service lookup |
| One state authority | Distinguish durable records, projections, and node observations | Copying shared state or adding parallel writes in the name of decoupling |
| Incremental refactoring | Move one workflow, switch its entry point, remove old logic | Moving directories, changing models, and changing behavior together |
| Simplicity first | Prefer functions, concrete types, and Rust visibility | Premature event frameworks, workflow engines, or plugin platforms |

**Modular monolith describes organization within a process. It neither merges SMS with Spearlet nor creates additional network services.** Keep the current main Rust crate initially. Consider splitting crates only after boundaries stabilize and independent reuse or build benefits justify it.

**Minimal-design constraints:**

- A function or cohesive struct is enough for a simple capability; do not create command, handler, service, and port types for every CRUD operation.
- Add traits only for actual interchangeable implementations or necessary external-failure test boundaries. Use concrete repositories and the existing Memory backend when sufficient.
- Do not require every domain to have model/application/policy/repository files. Split real responsibility conflicts, without empty modules.
- Add no generic lifecycle framework, global event bus, DI framework, or automatic data upgrader. Use existing Tokio capabilities and explicit calls.
- Phases limit understanding and validation scope, not keep old implementations online. Update callers and delete replaced logic within each batch.

## 4. Target Dependency Structure

```text
apps/sms                 apps/spearlet
  | composition/lifecycle  | composition/lifecycle
  v                       v
SMS transport adapters    Spearlet transport adapters
  | HTTP / gRPC / WS        | gRPC / HTTP / Host ABI
  v                       v
Application use cases     Execution and AI use cases
  |                       |
Domain rules, state owners, explicit collaborator interfaces
  ^
Persistence / RPC client / engine / external Provider adapters
  |
storage, protocol contracts, genuinely neutral shared types
```

Arrows represent static dependencies. Adapters implement the interfaces needed by business logic; composition may depend on both and inject implementations. Simple modules may use concrete repositories directly; do not invent layers merely to complete the diagram.

### 4.1 Boundary Rules

1. `storage` must not depend on `sms`, `spearlet`, Axum, or tonic. KV owns storage errors; SMS/Spearlet boundaries convert them. Move application-configuration tests out of storage modules to their application owners.
2. Pure business rules do not accept `Request`, `Response`, HTTP extractors, or `GatewayState`. Use cases accept explicit command/query inputs and return business results.
3. HTTP/gRPC/Host ABI adapters extract identities, parse inputs, map protocols, and produce outputs. Shared business entry points enforce authorization and mutation rules, not UI validation alone.
4. Cross-capability callers use narrow interfaces, not another module's internal maps, locks, or repositories. One explicit application use case coordinates a cross-capability workflow.
5. Start with private `mod`, widen to `pub(super)` where needed, and use `pub(crate)` only for actual cross-module entry points. Add no wildcard re-exports.
6. Shared code must not depend on either application. Shared types contain contracts genuinely needed by both, not an expanding `common` collection.

Existing proto types and `tonic::Status` usage do not justify a repository-wide rewrite. **Create these boundaries only in the workflows being migrated**, record remaining exceptions, and prevent their spread.

### 4.2 Capability Boundaries

| Boundary | Owns | Does not own |
| --- | --- | --- |
| Projects | Project identity, hierarchy, depth limits, membership coordination, deletion conditions | File content or Task execution state machines |
| Tasks | Registration and changes, deletion protocol, snapshots, operational-state derivation | Engine execution, HTTP status codes, file-handle implementation |
| Objects | Object content, metadata, reference protection, safe deletion | ProjectFS trees |
| ProjectFS | File trees, permissions, handles, close-time commits, content reclamation | Global Task lifecycle |
| AI control plane | Backends, placements, observations, preflight use cases; Credentials/MCP retain their boundaries | Actual model invocation loops on Spearlet |
| Gateway sessions | Trigger admission, invocation correlation, session/stream binding | Authoritative Task state or engine instance management |
| Spearlet execution | Invocations, instances, terminal execution states, finalization, reporting | SMS project-management rules |
| Spearlet AI / Host API | Normalized requests, tool orchestration, Provider and engine adapters | Duplicated common orchestration or authorization in every Provider |

These are responsibility boundaries, not eight services or crates that must be created immediately.

### 4.3 Suggested Layout Evolution

The following paths are proposed. Missing directories are not implemented components; introduce them incrementally.

```text
src/sms/
  bootstrap.rs             # Composition; reuse existing runtime.rs factories
  lifecycle.rs             # Owned process-level background tasks
  tasks/
    mod.rs                 # Small domain-facing API
    application.rs         # Registration, mutation, and deletion use cases
    policy.rs              # Independently testable rules
    repository.rs          # Existing Task persistence implementation/contract
    rpc.rs                 # tonic mapping; may move later
    tests/
  projects/                # Evolve from projects.rs when actually changed
  ai_backends/             # Preserve existing organization
  project_fs/              # Preserve existing organization
  gateway/                 # Add use cases under gateway.rs submodules

src/spearlet/execution/
  manager.rs               # Keep only for real orchestration; otherwise remove
  invocation.rs            # Admission and one execution workflow
  completion.rs            # Execution state and terminal commit
  instance_controller.rs   # Replica reconciliation and instance lifecycle
  lifecycle.rs             # Start, stop, and await background loops
  runtime/                 # Preserve engine abstraction and adapters
```

Use standard Rust module rules, without new `#[path]` indirection. Implement target responsibilities directly, update callers, and remove old entry points in the same batch, without transitional facades. A refactored domain must not keep a parallel implementation under `sms/services`. The directory diagram is optional organization, not a template to fill.

## 5. Refactoring the Key Workflows

### 5.1 Tasks: Complete Use Cases Instead of Central-Object Methods

Use Task registration as the first pilot:

```text
Task RPC -> RegisterTask input mapping -> Tasks application service
  -> Creation defaults and validation
  -> Validate Project within shared membership coordination
  -> Update consumer protection, projection, and snapshot under an explicit commit protocol
  -> Compensate failures without exposing partially completed state
  -> Publish events at an explicit commit boundary
  -> Business result -> RPC response
```

Use [task_rpc.rs](../src/sms/task_rpc.rs) to understand existing invariants, not freeze the old steps. Simplify ordering, types, and data layout where useful, proving the new commit protocol with failure and concurrency tests. Refactor the complete invariant-preserving workflow, not a few writes that the RPC must reassemble.

Reuse `TaskDomainContext` directly if cohesive; otherwise replace it and update callers, without retaining it as a compatibility container. Expose business methods, not projection write locks. Project deletion and Task registration must share membership coordination; Objects deletion and reference changes must share reference protection. Lock implementation and ownership may change, but duplicating locks or independently reopening KV must not undermine mutual exclusion.

If cross-domain dependencies form a cycle, introduce a narrow read interface or lift orchestration into a use case. **Do not hide the cycle by replacing synchronous invariants with eventually consistent events.** Interfaces must preserve the lock scope or equivalent atomic checks, avoiding check-then-write races.

### 5.2 Spearlet: Separate Responsibilities, Preserve One Finalization Protocol

Assign `TaskExecutionManager` responsibilities directly to their components and update callers, without forwarding layers to preserve old public entry points:

- `Invocation` handles input, admission, runtime selection, and execution startup.
- `InstanceController` handles materialization, desired replica reconciliation, and instance start/stop, reusing scheduler and materializer components.
- An execution-state owner controls responses, inflight records, instance/execution associations, and terminal commits. Completion orchestration changes state only through its operations.
- Preserve `SmsReporter` and `ExecutionArchiveWriter`; do not create a second reporting/archive abstraction.
- A lifecycle owner manages loops, request tasks, and shutdown rather than hiding ownership in a clonable manager.

Do not wrap every map in another Manager, or give every extracted component the full `TaskExecutionManager`. First document state transitions, permit release, log commit, and reporting order. Normal completion, cancellation, runtime fatal events, and Task deletion must enter the same terminal-state protocol.

The work queue currently uses an unbounded channel. Moving to a bounded queue is a **separate behavior change**: define overload responses, wait/reject policy, cancellation, and shutdown draining. Do not silently change queues while moving code, and do not block completion delivery in a way that prevents resource release.

### 5.3 Gateway and AI Admin: Distinguish BFF Orchestration from Authoritative Rules

Keep HTTP upgrades and WebSocket frame I/O in adapters. Extract trigger admission/submission and session association into testable application use cases. Continue using the existing SMS gRPC client; do not change deployment or network paths for refactoring.

AI Admin HTTP bodies and JSON/proto mapping can first move to adjacent private modules. Multi-node preflight is real orchestration, not a Repository responsibility. Extract it within the gateway application boundary first; move rules into the AI control plane only when every entry point must enforce them. A thin handler must not be achieved by dumping its long function into `utils`.

### 5.4 Frontend: Neutral Shared Package and Capability-Based Pages

[The private UI package](../packages/web-ui/package.json) owns the primitives, theme, language and font preferences consumed by both applications. Consumers use its explicit exports.

- Use a local package dependency; preserve both build entry points and independent deployment. A full npm workspace conversion is not required at the same time.
- React, i18next and react-i18next are peers; rendering with React DOM belongs to each app. Vite, Vitest and TypeScript resolve the same package, and Tailwind scans its sources.
- The package contains no Admin routes, domain APIs, query caches, or application catalogs. Each app registers its catalogs; preference keys may follow the new model without legacy browser-data compatibility.
- Split `TasksPage` into page orchestration, creation dialog, form state/pure conversions, and list presentation. Reuse `taskTemplateStrategies`.
- Expose reused ProjectSelect and ObjectPicker through stable feature exports; do not move all business components into the generic UI package.
- Separate Console connection transport, conversation transitions, and React hooks. Keep the existing stream client and avoid a second conversation-state authority.

## 6. State Authority and Consistency

| State | Authority and boundary | Required of the new implementation |
| --- | --- | --- |
| Task snapshot | Durable SMS Task record | Projection is not a second independent authority; keep recovery and compensation |
| Task operational state | Derived from dependency validation | Do not conflate Unknown and Blocked |
| Instance/execution index | SMS read model from reported events; Spearlet owns local execution state | Observed SMS state is not live engine state; retain freshness and reconciliation |
| Objects consumers | Reference protection and shared coordination | Failed commits must not release protection for objects still in use; define commit/compensation order |
| ProjectFS | Distinct metadata, content, and write-handle roles | Close commits; terminating an unclosed handle abandons it, never implicitly commits |
| Gateway session/stream | Gateway association state | Does not replace Task/Execution authority; retain binding rules and capacity limits |

A shared database does not imply transactions across all stores. Preserve existing atomic batches and domain recovery. Do not introduce a generic Unit of Work, distributed transactions, global event sourcing, or outbox here. Stronger persistence/event-delivery guarantees require a separate design; structural refactoring does not create exactly-once behavior.

## 7. Lifecycle, Types, and Readability

### 7.1 Lifecycle

Composition creates explicit dependencies. Clonable service handles provide business access; one owner starts, cancels, and awaits execution. Target stages are `build -> restore -> start -> ready -> drain -> stop`, ordered directly by actual dependencies rather than retaining implicit startup in old constructors. `restore` handles the new version's own restart recovery, not old-version data conversion. Components needing no recovery gain no empty recovery stage.

Existing Tokio/tokio-util capabilities suffice. Give process loops, per-execution tasks, and engine workers their respective owners rather than one global task registry. Startup failure cleans up started resources. Shutdown stops new work, retains dependencies needed for inflight writes/events, and releases storage last. Report components that exceed deadlines; `abort` does not guarantee termination of native blocking calls.

### 7.2 Types and Errors

Start where misuse actually repeats: Task/Execution/Instance IDs, state enums, necessary validated inputs, and storage errors. Do not wrap every string without a demonstrated confusion risk. Convert only at real boundaries rather than duplicate identical DTO fields. Persisted encodings and owned wire schemas may change with the design; update affected callers together without legacy conversion chains.

Domain errors distinguish invalid input, conflict, not found, failed preconditions, and infrastructure failures. Adapters map them to HTTP/gRPC/errno. Preserve sources and operation context for unexpected errors; do not branch on error strings. Renaming `SmsError` and moving its whole contents into `common` does not remove the underlying coupling.

### 7.3 Readability Guidelines

- Name functions after business actions. Top-level use cases show clear steps; separate pure rules from I/O.
- Roughly 200–400 lines per new production file and 40–60 per function are review signals, not CI limits. Exclude generated code, declaration tables, and separate tests; explain cohesion when exceeding them.
- Do not fragment one state machine to meet a limit. Conversely, splitting files is insufficient if every component can still mutate all state.
- Bilingual comments explain invariants, lock ordering, compensation, and rationale rather than restate assignments.
- Migrated module documentation records entry points, dependencies, state owners, lifecycle, errors, and key tests.

## 8. Demonstrating Architectural Improvement

Use observable outcomes, not file or abstraction counts:

1. Migrated Task use cases run without listeners; RPC no longer writes projections or coordinates rollback.
2. `storage` production code and tests assigned to that module no longer depend on application modules.
3. Each invariant has one mutation entry point; related maps/locks are hidden from unrelated modules.
4. Every changed background task has an identifiable owner, cancellation path, join behavior, and failure policy.
5. New Host capabilities add common semantics to the shared layer, engine-specific differences to adapters, and pass dual-engine contract tests.
6. Admin and Console no longer import each other's source; their shared package has no reverse application dependencies.
7. Changing a rule does not require changing duplicates across transport entry points. Record the change surface of real extension PRs rather than promise a fixed file count.

Enforce boundaries first through visibility and focused static import checks. Existing exceptions have a rationale and removal phase; prohibit expanding them. `rg` checks are useful signals, not proof of an acyclic Rust dependency graph. Stronger independence is validated later through compilation boundaries or dedicated dependency checks.

## 9. Explicit Non-Goals

- No unified storage layer, universal state container, DI framework, or new database/cache.
- No new service decomposition, immediate repository-wide crate split, or forced transport unification.
- No replacement of existing ProjectFS, AI Backend, Runtime, or shared Host ABI for architectural appearance.
- No compatibility facades, version branches, dual reads/writes, or data migrators for old architecture, data, or clients. Allow necessary breaking changes, not unrelated rewrites.
- Incompatibility never means weaker permissions, exposed credentials, mixed Objects/ProjectFS spaces, or automatic deletion of user data.
- No blanket fail-fast conversion or behavior fixes disguised as structural refactoring.
- No single large cleanup campaign; migrate workflows using the [roadmap](architecture-modularity-roadmap-en.md).

## 10. Related Contracts

- [Task deletion validation](task-deletion-validation-en.md)
- [ProjectFS design](project-filesystem-design-en.md)
- [Objects safe deletion](object-safe-deletion-design-en.md)
- [Type-model evolution](repo-type-model-refactor-roadmap-en.md)
- [Wasm dual-engine design](wasm-dual-engine-runtime-design-en.md)
- [Existing storage constraints](storage-backend-cleanup-en.md)

These documents contain existing contracts or pending proposals; not every plan is implemented. Resolve discrepancies by checking current code and tests before recording an explicit decision.
