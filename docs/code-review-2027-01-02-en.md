# Repository Structure And Maintainability Review

Date: 2027-01-02. Baseline: HEAD `3b433c366ee6ae729816381c478a01bde8b1e722` plus the current worktree, including untracked source.

[中文](code-review-2027-01-02-zh.md) | [Five Priority Findings: HTML](code-review-findings-2027-01-02-en.html) | [Findings: Markdown](code-review-findings-2027-01-02-en.md)

[ProjectFS Layering Backlog](#project-fs-layering) | [Implementation Plan](project-filesystem-refactor-plan-en.md) | [Production/Test Boundaries](#test-code-boundaries) | [Coverage Policy](#coverage-plan)

## 1. Correctness First

These five findings form the formal priority list. All are P1 with static confidence 10/10; no P0 was confirmed. Confidence indicates strong code-path evidence, not executed reproduction. Pre-existing means present at the baseline; introduced means added by the current worktree, not by this review.

| Finding And Location | Concrete Impact | Recommendation And Acceptance |
| --- | --- | --- |
| Pre-existing: [Kubernetes execute](../src/spearlet/execution/runtime/kubernetes.rs#L588-L602) swallows inner errors | `timeout` returning `Ok(Err(error))` matches `Ok(_)`; callers still receive Completed | Handle `Ok(Ok(()))`, `Ok(Err(...))` and elapsed timeout separately; apply-success/get-failure must never return Completed |
| Introduced: [TaskFilesClient::abort](../src/spearlet/task_files.rs#L203-L217) removes write identity prematurely | If the first AbortWrite fails before server handling, retry falls back to read-only Abort and falsely succeeds | Retain bounded trusted-owner pending-abort identity; both attempts must use AbortWrite and end ABORTED without publication |
| Pre-existing: [Makefile test-ui](../Makefile#L333-L343) cleans unowned processes | Before starting test services, it kills existing port 8080/8081 occupants | Clean only retained PID/Child objects; fail on occupation or use dynamic ports; verify foreign processes receive no signal |
| Pre-existing: [Kubernetes manifest](../src/spearlet/execution/runtime/kubernetes.rs#L324-L343) misindents environment | An ordinary nonempty environment produces invalid YAML; empty-map substring tests miss it | Serialize structured values; assert `containers[0].env`, headers, quoting and multiline values |
| Introduced: [ProjectFsBrowser pending](../web-admin/src/features/projects/ProjectFsBrowser.tsx#L94-L100) cannot exit | After a lost commit response and session forgetting, Retry/Cancel both return 404 while refresh, navigation and changes remain disabled | Distinguish transient, terminal and forgotten outcomes; allow acknowledged exit and refresh, never treating 404 as success or replaying append |

The fifth finding does not mean all writes expire after five minutes: terminal results default to 300-second retention; active sessions first expire and then enter retention. Owner cleanup and remote expiry are fallbacks, not proof of successful single-handle abort.

## 2. Assessment And Scope

**The architecture is directionally sound, but cross-module contracts are less readable than the implementation requires. Prefer local changes protected by behavioral tests, not a rewrite.**

| Dimension | Assessment | Best Improvement |
| --- | --- | --- |
| Modularity | ProjectFS separates control/content and underlying storage, but use-case orchestration, state rules and coordination mechanisms remain mixed; maturity varies across the repository | Prioritize ProjectFS responsibility boundaries, alongside composition modules, backend bindings and frontend async state; see [Section 12](#project-fs-layering) |
| Code Location | Mostly responsibility-aligned, with migration leftovers | `commit.rs` no longer commits writes; gateway reaches into handlers; some tests live outside their registering module |
| Naming | Most domain verbs are appropriate; resource types and control parameters are vague | `Owner/Write/State/Admission`, the coordination pair, positional guards and boolean commands |
| Clarity | Important concurrency blocks have bilingual explanations; contracts still span files | Resource ownership, release points, retry rules and uncertain-outcome convergence |
| Comments | Neither “missing everywhere” nor “already sufficient” is accurate | Function-level rustdoc at boundaries, particularly SDK methods and shared fixtures |
| Best Practices | Preserve control/content separation, stable IDs, explicit states, ownership and error classification | Async errors cannot imply success; cancellation cannot lose identity; cleanup needs ownership; prerequisites cannot masquerade as passing tests |
| Tests And Docs | Meaningful failure injection, real scenarios and boundary tests already exist | Feature matrices, SDK wrapper execution, diagnostic retention, and current/history separation |

The inventory contains 1,426 source, configuration and documentation files, totaling 289,486 lines. This is not a claim of line-by-line reading. Deduplicated substantive reading records cover 370 files, including selected sections. The 92-file ProjectFS/storage group and 36-file Spearlet files/Wasm group were read as complete current files; other backend, frontend, testing, deployment and documentation areas were sampled.

Generated bundles, dependencies, lockfiles, runtime data and logs were excluded. Most AI adapters, ASR, communication internals, placement policy, admin pages and historical Chinese documents were not exhaustively read; additional defects may remain.

No Cargo, Docker, Kubernetes, browser or full-suite execution occurred. Checks were limited to the listed Shell scripts' `bash -n`, candidate JSON/line validation and parsing a minimal same-indentation YAML fragment. Historical passing counts are not verification for this review. Source, tests, dependencies and configuration were unchanged; no commit was made. Only these review deliverables were added.

## 3. Architecture To Preserve

```text
Wasm / MCP -> Spearlet TaskFilesClient -> shared ProjectFilesRuntime
                                      -> local Buffer -> direct object-store PUT
                                      -> SMS write-control API
Web Admin -> admin control API + separate signed PUT

SMS ProjectFileSystem
  -> authorization / Task lease / domain lock plan / session orchestration
  -> ProjectFsRepository
       -> layout / indexes / WriteBatch / durability recovery barrier
       -> RocksDB
```

- Keep file bytes separate from the control plane; do not restore an SMS byte relay.
- Preserve stable node IDs and distinct `revision`/`content_revision`; renaming is not a content change.
- Preserve optimistic lock discovery, total-order acquisition and guarded rereads; no Project-wide write lock.
- Keep shared healthy publication admission and exclusive recovery after Unknown; neither is a general transaction or business lock.
- Retry frozen writes with the same write ID/spec/bytes. Close explicitly publishes; Drop, abort and maintenance do not.
- Atomically update nodes, references and outcomes while releasing pins; permanent tombstones continue fencing late PUTs.
- Native/image suites share real Wasm/RPC scenarios; fixtures own only their Child, container IDs or Compose project.
- Preserve independent storage errors, business-free shared UI and existing AST architecture guards.

These guarantees currently rely on one SMS metadata authority. Concurrent Spearlets do not imply support for multiple SMS processes mutating one RocksDB store.

## 4. Names And Locations

Start with internal mechanical changes, without simultaneously changing algorithms, protocols or lifetimes. Everything below is proposed, not implemented.

| Current Location/Name | Proposed | Reason |
| --- | --- | --- |
| `src/sms/project_fs/commit.rs` | Prefer merging into the read module; use `read_close.rs` if separation is useful | It contains only `close_read/finish`; write commit lives in `session_commit.rs`. Do not preserve a misleading file just for two methods |
| `src/sms/project_fs/coordinator.rs` | `domain_locks.rs` | Resource keys, lock registry and guards, not business orchestration |
| `src/sms/project_fs/coordination.rs` | `lock_plan.rs` | Path discovery, lock-set planning and revalidation |
| `task_files/runtime.rs::Owner` | `ExecutionFileOwner` | An execution resource-lifetime owner, not a file permission owner |
| `Write / State / Admission` | `LocalWriteSession / LocalWriteState / WriteAdmission` | Distinguish local buffers, durable remote sessions and admission permits |
| `execution / admit / projects` | `get_or_create_execution_owner / try_admit_write / cleanup_projects` | Expose side effects, nonblocking admission and pending-cleanup scope |
| Positional `PublicationGuards` tuple | Named `membership / mutations / task_access` fields | Make roles and ownership transfer visible; destruction order still needs review |
| `Operation::Session(id, bool)` | Named quota argument or small enum | The boolean controls WriteQuota, not general writability |
| `resolvePending(abort: boolean)` | `retryPendingWrite / cancelPendingWrite` | Separate user intentions and result handling |
| `tests/testcontainers_e2e.rs` | `mounted_binary_e2e.rs` | It now mounts binaries using Docker CLI; name the actual execution mode |
| `generate_job_manifest` | `build_job_spec` in `kubernetes/job_spec.rs` | Build a structured Job rather than concatenated YAML |

Keep accurate domain names such as `move_node`, `close_read`, `expire_writes` and `PublicationBarrier`; improve their contracts and glossary instead. Clarify `max_write_buffer_bytes` as an uploaded-file limit, distinguishing SMS upload policy, Spearlet aggregate budget and Wasm per-call transfer limits.

Honor the established no-backward-compatibility requirement: any public configuration/protocol rename needs an explicit one-time switch with callers, docs and tests updated, not aliases, legacy entrypoints or dual paths. Internal cleanup should not silently expand into public API redesign.

## 5. Modules And Functions

| Area | Minimal Reorganization | Boundaries And Verification |
| --- | --- | --- |
| [ProjectFileSystem](../src/sms/project_fs/service.rs) | Extract narrowly dependent lock planning and pure session rules; group read/namespace/write/maintenance use cases as described in [Section 12](#project-fs-layering) | Preserve the facade, shared repository and coordinator; do not merely scatter impl blocks or add wrapper Services holding the entire facade |
| [SMS service](../src/sms/service.rs) | Keep the object graph at the facade; split RPCs by existing proto service; move MCP file import to bootstrap | Preserve RPC -> use case -> repository; no DI or Service framework |
| [Gateway/handlers](../src/sms/handlers/stream.rs) | Put upstream resolution in `gateway/upstream.rs`, shared by handlers and hubs | Remove the back-reference into handlers; retain binding Drop and shared deadlines |
| [Configuration loaders](../src/sms/config.rs) | Make source application, file loading, CLI overrides, operational env overrides and validation explicit | Preserve actual precedence exceptions with conflict-matrix tests; do not standardize env precedence silently |
| [Spearlet task_files](../src/spearlet/task_files/write.rs) | Retain current files; extract only `load_append_base` and make close's status/prepare/commit phases readable | Do not move `OpenCleanup`, fixed deadlines or byte-budget Drop ownership |
| [Wasmi backend](../src/spearlet/execution/runtime/wasm/backends/wasmi.rs) | Separate bindings/GuestMemory from execution, following the existing lifecycle module | Keep one registry, backend parity and real guest cancellation tests |
| [Wasm facade](../src/spearlet/execution/runtime/wasm.rs) | Move inline tests first, then consider configuration types | Correct simulated metadata/cache descriptions; cached bytes are not compiled engine modules |
| [Process/Kubernetes](../src/spearlet/execution/runtime/process.rs) | Separate Process logs; separate Kubernetes job spec from commands/polling | Do not impose one unsuitable resource state machine on all runtime engines |
| [AI composition](../src/spearlet/ai/mod.rs) | Explain node-control versus execution AI and consolidate static assembly | Keep Router/IR/adapters in execution; preserve identity validation and preflight before Ready |
| [Cchat](../src/spearlet/execution/host_api/cchat.rs) | Move redaction into capture and response metadata/decoding into response | Preserve guest ABI names; no additional ChatService |
| [ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) | A domain hook owns transfer/retry/cancel/dispose; Browser keeps directory queries and rendering | Use a small discriminated state and numeric progress separate from copy; no state-machine library |
| [Console App](../web-console/src/App.tsx) | Task-detail requests own request identity; extract a domain hook only as useful | Check identity in success/error/finally; do not replace a large component with an equally large hook |
| [SDK Boa](../sdk/rust/crates/spear-boa/src/lib.rs) | On relevant changes, split private loader, binding-family and tool-runtime modules | Keep explicit composition, without a generic registration framework |

Large files have different causes: roughly 1,962 lines of Wasmi combine production responsibilities; the 916-line MCP client has only about 208 production-facade lines; long OpenAPI/router functions are largely declarative. Do not split mechanically at 80 lines or make one file per hostcall.

Named PublicationGuards do not prove the correct lock set. Gradually decoupling domain errors from `tonic::Status` can be future work, but a repository-wide error rewrite is not justified now. Tests must first fix wire codes, errno and Rejected/Unknown semantics.

## 6. Comments To Add

Prioritize concise bilingual function contracts at cross-module entrypoints, not narration of assignments:

| Location | Required Contract |
| --- | --- |
| [PublicationBarrier](../src/sms/project_fs/repository/barrier.rs) | Difference from domain locks; attempt requires active admission; only successful recovery clears Unknown; one page does not create a cross-page snapshot |
| [publish/apply](../src/sms/project_fs/repository/publication.rs) | Guards transfer to the worker; request cancellation does not release them early; no promise that workers survive process termination |
| [commit_write](../src/sms/project_fs/writes/commit.rs) | HEAD outside locks, then guarded reread/reauthorization; COMMITTED retry returns the historical outcome, not today's node |
| [collect_garbage](../src/sms/project_fs/maintenance.rs) | Recovery/expiry, guarded protection check plus Deleting claim, unlocked remote deletion; late PUT and permanent tombstones |
| [Runtime ownership](../src/spearlet/task_files/runtime.rs) | Short client Drop is not execution end; owner fence; distinct release points for buffers, permits, frozen bytes and results |
| [SDK File](../sdk/rust/crates/spear-wasm/src/fs.rs#L45-L112) | Per-call 64 KiB versus whole-file limits; caller chunking; EOF/counts; pread cursor behavior; retained failed-close FD; abort-only Drop |
| [E2E fixtures](../tests/common/project_fs_daemon.rs) | Ready is not assignment readiness; forced restart preserves DB; graceful stop; process/log ownership |

Correct the [execution module](../src/spearlet/execution/mod.rs) description of DashMap as lock-free: distinguish sharded locking from selected atomic metrics. Accuracy matters more than bilingual line counts.

Add one lifecycle table instead of further scattered descriptions:

| Resource | Owner/Release Contract |
| --- | --- |
| Buffer reservation | Returned only after the final owning bytes clone drops, not on registry removal |
| Two-level write admission | Owned by pending opens, Writes and cleanup; current Committed Writes retain permits too |
| COMMITTED result | Same-ID queries return historical outcomes; retention and active quota are different concepts |
| Owner fence | Shared across short-lived clients to block new writes for a cancelled execution |
| Durable pins/tombstone | SMS durable metadata, not in-memory locks or publication authorization |

Retaining 32 Committed Writes can exhaust one execution's current owner allowance. This is an explicit capacity tradeoff, not automatically a defect. First add sequential-close boundary tests and documentation, then decide whether lightweight outcomes should be separated from active admission.

## 7. Tests And Documentation

Classify verification by guarantees rather than treating one command as complete coverage:

| Layer | Improvement |
| --- | --- |
| Default features | Preserve read, directory, metadata and the existing unsupported-upload contract; do not duplicate that test |
| `sms-rustfs` feature | Explicitly execute migrated direct-upload write tests, preserving revocation, rename and historical-outcome assertions; do not ignore them to pass |
| Rust failure injection | First AbortWrite never handled, lost close response, concurrent rename/commit and Unknown recovery |
| Frontend components | Status/Abort both 404, mounted retry cancellation, nonempty API base URL and reordered InfoDialog requests |
| SDK wrapper guest | Compile a real Rust File guest covering 0/65536/65537, append size, close retry and abort-only Drop |
| Native/image/Compose | Keep shared real scenarios; fail explicit missing prerequisites; preserve restart/panic logs; clean only owned resources |
| Release combinations | Distinguish unified ARM64+Wasmi from split images, x86_64 and WasmEdge; one does not certify another |

Reuse the existing documentation structure:

1. Make `docs/README-en.md` and `docs/README-zh.md` the sole maintained catalogs; reduce generic INDEX/README files to entrypoints.
2. Treat API and indexes documents as current contracts; mark SMS-buffer design and staged delivery notes as history, without presenting historical counts as current passes.
3. Add a small bilingual glossary for publication, guard, barrier, pin, Unknown, identities and owner.
4. Add ProjectFS/SDK to module-owners, connecting responsibilities, source and first verification entrypoint.
5. Normalize substantive README names to `-en/-zh`, with relative links; correct `coverage-quick` and Compose's `E2E_IMAGE` prerequisites.

## 8. Implementation Batches

| Batch | Scope | Completion Criteria |
| --- | --- | --- |
| A: Correctness | Fix five priority findings independently; align the default-feature test lane | Failure-path regressions; no naming changes mixed in; default and target-feature tests genuinely run |
| B: Contracts | Module roles, critical rustdoc, glossary and lifetime table | Equivalent EN/ZH; claims match behavior; error codes, lock order and cancellation remain unchanged |
| C: Internal Cleanup | ProjectFS filenames/types, named guards, test ownership and compilation isolation | Separate mechanical moves from behavior; no legacy aliases; preserve assertions; normal builds must not depend on test support |
| D: Hotspots | First extract ProjectFS lock planning and state rules following [Section 12](#project-fs-layering), then address use-case boundaries, backends, domain hooks or composition modules individually | Clearer dependencies; unchanged shared-lock and atomic-publication semantics; no new framework; focused tests and relevant build matrix pass |
| E: Delivery | Logs, navigation, feature/image/ABI verification matrix, coverage denominator and baseline | Diagnosable failures; missing prerequisites never imply pass; docs match execution; reproducible domain metrics and explicit missing data |

Not recommended now: splitting every crate, adding DI/workflow/general CRUD frameworks, wrapping every ID, adding a second write path, using a Project-wide lock, or expanding this cleanup into transparent large-file chunking.

## 9. Remaining Candidates And Decisions

Eleven functional candidates were checked; the formal report shows only the five prioritized findings. Six remain as follow-up work, separate from naming preferences:

- [Default-feature write-test mismatch](../src/sms/project_fs/service_tests.rs#L139-L147): the direct-upload fixture is installed only with `sms-rustfs`, while default tests unconditionally reach BeginWrite. The static path is confirmed, not an observed CI failure; preserve the existing unsupported-upload test.
- [Objects base URL](../web-admin/src/api/objects.ts#L190-L201): list/head use the common client while upload/delete/actions/get bypass its configured origin. This is not a missing-token issue; signed PUT must still bypass admin authentication.
- [Stale Console response](../web-console/src/App.tsx#L217-L222): A can overwrite reopened B's details. Request identity matters more than introducing a hook layer.
- [In-page retry cancellation](../web-admin/src/features/projects/ProjectFsBrowser.tsx#L158-L164): the button depends on progress, but retry reports only committing after PUT, leaving no upload-time control. Unmount cancellation already exists.
- [Explicit RustFS false-green](../tests/rustfs_blobstore_e2e.rs#L73-L75): direct `--ignored` execution returns normally without Docker. Default `make e2e` already fails fast; do not broaden the claim to that entrypoint.
- [Native log loss](../tests/common/project_fs_daemon.rs#L103-L104): restart truncates the log and panic removes TempDir without exporting daemon evidence. This hurts diagnosis, not pass/fail reliability.

Product decisions are needed only for genuine tradeoffs such as whether retained Committed outcomes should occupy write admission. Clear defects do not need architecture discussion in place of fixes. These are recommendations, not implemented changes or executed tests.

<a id="test-code-boundaries"></a>

## 10. Supplement: Production/Test Boundaries

Readers should recognize test purposes from **directories, module names, type names and module headers**, while **compilation conditions and dependency direction** enforce exclusion from normal product code. Renaming a file to `mock.rs` does not establish isolation.

### 10.1 Consistent Classification

| Category | Suggested Identification | Verification |
| --- | --- | --- |
| Product runtime logic | Domain directories and ordinary business names | Normal module graph, features and callers; Test/Mock names alone do not determine production status |
| Unit tests | Local `tests.rs` or `tests/`, registered with explicit `#[cfg(test)]` | Test modules participate only in the corresponding Rust test harness, not normal libraries/binaries |
| Test support | Domain-local `test_support/`; types named `*Fixture`, `Fake*`, `Mock*` or `Test*` according to role | Registration also requires `#[cfg(test)]`; restrict visibility and forbid production dependencies on support |
| Integration/E2E drivers | `tests/*_integration.rs`, `tests/*_e2e.rs`, shared helpers in `tests/common/` | Separate Cargo test targets, not SMS/Spearlet product entrypoints |
| Frontend tests/support | `*.test.ts(x)`, `test-support/` | Normal application imports must not reach test modules; Vitest exclusion alone does not establish build isolation |
| Examples, benchmarks, development tools | `examples/`, `benches/`, purpose-named scripts | Classify separately from runtime libraries; generated guest examples may be shipped/executed, so not every example artifact is irrelevant to the product |

An important Rust distinction: integration tests generally consume the library compiled **without `cfg(test)`**. Do not expose private test support unconditionally just to make it accessible to integration tests. Prefer composing public APIs in `tests/common/`; consider a separate support package only for demonstrated cross-crate reuse, not a speculative `test-utils` feature.

### 10.2 Minimal Layout

Keep production modules in place. First collect support for each domain in a clearly named directory rather than moving all tests to the repository root.

```text
src/sms/project_fs/
  service.rs
  sessions.rs
  repository/
    publication.rs
    tests/                 # Repository-private tests / 仓储私有测试
  tests/                   # Domain tests / 领域测试
  test_support/            # Test-only fixtures / 仅测试夹具
    mod.rs
    write_client.rs
    upload_server.rs
    process_backend.rs
    process_harness.rs

tests/
  project_fs_daemon_integration.rs
  project_fs_image_e2e.rs
  common/
    project_fs_client.rs
    project_fs_scenario.rs
```

This is a proposed layout, not directories moved by this review. Small tests can remain inline in `#[cfg(test)] mod tests`; extract complex fixtures and substantial inline suites. Preserve Cargo's top-level discovery entrypoints and execution modes.

Use concise bilingual headers for support modules:

```rust
//! Test-only ProjectFS fixtures; excluded from normal product builds.
//! 仅供 ProjectFS 测试使用的夹具，不参与正常产品构建。
//! Uses the public write-control path; does not implement a second writer.
//! 调用公开写控制链路，不实现第二套写入逻辑。
```

The statement must match actual `cfg` registration. Paths and comments help readers; compilation boundaries provide enforcement. `cfg!(test)` is a boolean expression, not a replacement for excluding code with `#[cfg(test)]`.

### 10.3 Naming And Acceptance

- Use `*Fixture` for owned servers, directories and clients; `Fake*` for simplified implementations; `Mock*` for configurable behavior or interaction expectations. Real service clients driven by tests are not automatically mocks.
- Inside `test_support`, clear local verbs such as start/seed/open remain appropriate. Hooks that must stay beside production types should use `*_for_test` with `#[cfg(test)]`; do not mechanically prefix every test helper.
- Prefer explicit fields such as `fixture.sms` and `fixture.runtime_client`; avoid Deref or same-named open/write/close methods that hide the actual call path.
- Extend existing architecture tests to prevent normal production dependencies on test support. Account for modules and cfg context rather than substituting string matching for compilation semantics. Reuse frontend source-boundary checks.
- Execute the same unit/integration targets and feature combinations before and after moves, preserving assertions and discovery. Check normal builds separately from test builds; passing tests alone do not prove product dependency isolation.

Simulation or transitional code reachable in normal builds is **temporary implementation on a product path**, not test-only code. Do not hide it by relocating it into test support or excluding it from coverage. Retirement requires caller and replacement analysis, not a naming heuristic.

### 10.4 Concrete Repository Mapping

The table retains the roles and recommendations recorded during review. Links for files moved in B2 now point to their current locations; see the [refactor plan](project-filesystem-refactor-plan-en.md#b2-align-test-purpose-and-compilation-isolation) and [test code map](e2e-testing-en.md#projectfs-test-code-map) for implementation status and verification.

| Current Code | Verified Role | Minimal Cleanup |
| --- | --- | --- |
| [process_backend.rs](../src/sms/project_fs/test_support/process_backend.rs), [process_support.rs](../src/sms/project_fs/test_support/process.rs) | Compiled only with `test + sms-rustfs + rocksdb`; real components do not make these fixtures production code | Move into domain-local `test_support/`; rename Server to TestRpcServer and Worker to TestWorkerProcess; document all three gates |
| [test_support.rs](../src/sms/project_fs/test_support/mod.rs), [transport_test_support.rs](../src/sms/project_fs/test_support/http.rs), [write_fixture.rs](../src/sms/project_fs/test_support/write_driver.rs) | All registered under parent `cfg(test)`; not the legacy SMS write path | Consolidate as `test_support/{mod,http,write_driver}.rs`; rename Harness to HttpTestHarness and TestFiles to WriteTestDriver |
| [runtime_lifecycle_tests.rs](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) | Physically at the ProjectFS root, logically registered by repository.rs and relying on super::test_kv | Move to `repository/tests/runtime_lifecycle.rs`, retaining repository registration and gate rather than changing the parent |
| [repository/test_kv.rs](../src/sms/project_fs/repository/test_support/observed_kv.rs), [commit_test_support.rs](../src/sms/project_fs/repository/test_support/upload_server.rs) | Repository support gated by test and test + sms-rustfs respectively | Optional `repository/test_support/{observed_kv,upload_server}.rs`; rename HeadServer to TestUploadServer without broadening visibility |
| [task_files/test_support.rs](../src/spearlet/task_files/test_support.rs) and runtime observation methods | Extensions on production types remain parent- or individually test-gated | Keep the already clear structure; move observations only if useful, preserving runtime ancestry, private access and feature gates |
| [MCP inline tests](../src/spearlet/mcp/client/mod.rs#L210-L916), [Wasm inline tests](../src/spearlet/execution/runtime/wasm.rs#L1156-L1832) | Large gated blocks coexist with product code; the whole file is not test-only | Extract into local tests directories, preserving logical module names and gates; do not classify everything after the first tests block as test code |
| ProjectFS client, daemon, image, scenario and image_resources in [tests/common](../tests/common/) | Cargo integration support, even when calling real product services | The existing directory is already clear and can remain; describe integration-only inclusion; optionally rename Resources to TestImageResources |
| [WasmModuleHandle / WasmInstanceHandle](../src/spearlet/execution/runtime/wasm.rs#L174-L211), [load_wasm_module](../src/spearlet/execution/runtime/wasm.rs#L394-L435) | **No test gate; part of the normal Wasm product path** despite Mock comments | Keep their production location; accurately describe metadata, instance state and placeholder behavior; retain them in product coverage scope |

These conclusions come from [ProjectFS registration](../src/sms/project_fs/mod.rs#L38-L59), [repository registration](../src/sms/project_fs/repository.rs#L12-L42) and direct callers, not builds performed this round. Repository.rs registers both product and test children and must not be classified wholesale as test code.

Preserve the [process-test exact selector](../src/sms/project_fs/process_tests.rs#L12): child processes restart themselves using a fully qualified test name and --exact. Prefer physical moves with stable logical names; ancestry changes require updating selectors, super, pub(super) and callers. Do not change production APIs or weaken tests for directory aesthetics.

<a id="coverage-plan"></a>

## 11. Supplement: Code Coverage

This section contains static tool/configuration observations and recommendations. **No coverage was executed and no new coverage percentage was produced.** Earlier file-reading counts describe review scope, not coverage; historical scoped reports do not establish current repository coverage either.

### 11.1 Current State

| Scope | Confirmed Observation | Recommendation |
| --- | --- | --- |
| [Makefile coverage](../Makefile#L364-L406) | Prefers LLVM and falls back to Tarpaulin; HTML/LCOV recollect separately; coverage-no-fail masks failures | Consolidate on existing cargo-llvm-cov with pinned versions; collect once and export formats; no silent tool substitution or ignored failures in required gates |
| [Full script](../scripts/coverage.sh), [quick script](../scripts/quick-coverage.sh) | Still use Tarpaulin; quick does not explicitly narrow test selection; scripts install tools, clear output and open a browser | Define the quick scope; separate CI collection from installation, cleanup and preview rather than treating the entrypoint as a side-effect-free query |
| [tarpaulin.toml](../tarpaulin.toml) | Collection parameters reside under report; filtering uses include/exclude declarations; declared 35% is not proof of an effective gate | Validate semantics against a pinned version; report is not a collection configuration and package selection is not file filtering; do not treat declarations as measurements |
| [Coverage workflow](../workflows/coverage.yml), [active CI](../.github/workflows/core-build.yaml) | The former is outside .github/workflows; current active workflows do not collect/upload coverage | Add a real CI coverage job; neither the inactive 70% check nor local declarations establish an existing gate |
| [Admin Vitest](../web-admin/vitest.config.ts), [Console Vitest](../web-console/vitest.config.ts) | V8 coverage already includes all app src, including unimported files; no thresholds; ordinary test does not collect | Preserve the correct include policy and execute existing coverage scripts explicitly; do not propose adding already included unimported files |
| [Shared UI](../packages/web-ui/package.json), [SDK workspace](../sdk/rust/Cargo.toml) | Shared UI is outside each app's complete src denominator; SDK has an independent workspace | Assign explicit ownership or deduplicate normalized paths; select the SDK manifest and distinguish host from guest |
| [Wasm feature restrictions](../src/spearlet/execution/runtime/wasm.rs#L7-L11), [defaults](../Cargo.toml#L157-L163) | Wasmi/WasmEdge are mutually exclusive; defaults omit sms-rustfs; LLVM commands do not automatically use backend selection arguments | Avoid all-features; explicitly disable defaults and select backend/storage features for each lane |

These are entrypoint observations, not verification of installed tools or remote required checks. Tarpaulin may remain a same-scope nonblocking comparison temporarily, without directly comparing historical percentages. It also supports an LLVM engine; it is not inherently a ptrace-only predecessor.

### 11.2 Measurement Policy

- **Use first-party executable production code as the denominator.** Exclude verified fixtures, harnesses and generated code from production metrics while continuing to execute tests. Compiled but unexecuted production code retains zero hits; do not count only tested functions or imported modules.
- **Removed by cfg does not mean covered.** Other features, backends and wasm32-only SDK code belong in other lanes or an explicit unmeasured inventory. Absence from a report is not coverage.
- **Do not exclude mixed files wholesale.** Repository.rs and wasm.rs contain product code and gated tests. If the pinned toolchain cannot reliably exclude inline tests, disclose the denominator impact or extract tests later; never disable tests. Real failure handling, entrypoints, panic/todo and Mock comments on product paths are not exclusion reasons.
- **Make exclusions reviewable.** Record source inventories, reasons and policy version. Declare dependencies, static resources and handwritten build.rs separately. Handwritten build behavior needs build-contract checks, not a generated-code label.
- **Keep metrics distinct.** Report Rust line/function/region and supported branch data separately from V8 line/statement/function/branch. Regions are not branches, and executed lines do not prove assertions or concurrency correctness.
- **Make data traceable.** Record commit/worktree, manifest, target, features, tool versions, test filters, executed/ignored/skipped counts and artifact inventory. Missing/stale reports or lanes mean failure/incompleteness, not substituted 0%, 100% or a passing empty denominator.

### 11.3 Minimal Matrix

| Lane | Scope | Important Distinction |
| --- | --- | --- |
| Rust default behavior | Root library plus SMS/Spearlet binaries, wasmi/rocksdb | Preserve disabled-upload rejection behavior; do not restrict collection to lib only |
| Rust uploads/backends | wasmi/rocksdb/sms-rustfs; independent wasmedge/rocksdb/sms-rustfs | Disable defaults and choose explicitly; one backend cannot certify the other |
| SDK native | Explicit sdk/rust/Cargo.toml workspace, with crate/module reports | Native fallbacks do not cover wasm32 FS APIs; do not double-weight shared spear-ssf paths |
| Rust SDK guest contracts | Compile a guest using spear-wasm File and execute on relevant backends | Existing handwritten WAT does not execute the Rust wrapper; host metrics are not guest source coverage |
| Admin/Console/shared UI | Existing application V8 scopes plus explicit shared-UI ownership and path deduplication | Jsdom percentages are not browser acceptance; dependency inlining is not coverage inclusion |
| Native/image E2E | Existing real scenarios with service instrumentation and child-profile collection | Harness hits do not establish hits inside daemons or image services |

For E2E, instrument the actual tests and sms/spearlet binaries in a dedicated environment and verify CARGO_BIN_EXE resolves to them. Propagate a unique writable absolute LLVM_PROFILE_FILE to children. Containers additionally require environment/mount setup and artifact collection, retaining matching binaries/objects for reporting. Wait for normal child exits before merging. Forced-restart tests may lose profiles; do not change crashes into graceful exits for metrics. Add graceful collection separately and state crash-data limits.

Report guest source percentages only after validating wasm-target instrumentation, profile export and source mapping; otherwise use **N/A plus guest contract results**. Rust branches likewise need pinned, validated tooling, potentially in a separate nightly experimental lane. Without branch data, retain line gates and the behavioral checklist rather than pretending branches are measured.

### 11.4 Test Priorities

Related tests already exist. This is a checklist for complete hit and assertion verification, not a claim that every path is currently uncovered:

| Priority | Scenario | Required Assertions |
| --- | --- | --- |
| First | Retry after unhandled/failed AbortWrite, owner cancellation, lost close response | No false success or publication; stable write identity/frozen bytes; eventual resource release |
| First | Historical commit outcome, revocation/rename/conflict after HEAD, incomplete prepare | Return matches durable state; at most one same-base winner; authorization is rechecked |
| First | Publication success/Rejected/Unknown, failed recovery/retry, GC late PUT | No premature guard release; unknown is not rejected; no unsafe deletion before recovery; tombstones prevent resurrection |
| Second | SDK 0/65536/65537, append total, invalid FD, pread, failed close and Drop | Boundary errno, cursor contract, retained failed-close handle, abort-only Drop |
| Second | Frontend double 404, cancellation during retry, reordered responses, API base URL | Pending recovery, stale-response rejection, no admin authentication on signed PUT |
| Second | Kubernetes inner/outer errors and nonempty env, test prerequisites/cleanup | No false Completed; parsed structure; no false-green missing prerequisites; no foreign-resource cleanup |

Coverage locates untested code. Failure injection, positive/negative assertions and real storage/process scenarios validate behavior. Neither replaces the other.

### 11.5 Gradual Gates

1. Unify tooling, denominators and feature lanes first, then establish baselines across stable CI runs. Do not immediately require repository-wide 90% or 100%.
2. Consider 80% for new/changed executable production lines and 70% for frontend changed branches as initial proposals, not current values or deployed rules. Review uncovered paths individually for changes below ten executable lines; critical authorization, state transitions and cleanup require review even when percentages pass.
3. Ratchet SMS, Spearlet, storage, SDK and frontend modules against comparable baselines, normally without regression. Exceptions need an owner and follow-up date, not reduced thresholds or expanded exclusions to pass.
4. Compute PR changed coverage on added/modified executable lines relative to the merge base. Documentation-only, deletions and no executable changes are N/A. Stable CI job names must summarize genuine success, failure, skipped and unmeasured outcomes.
5. Merge only same-revision data with compatible toolchain/target/source mapping. Preserve independent backend gates rather than replacing them with a union. Normalize paths, union hits and deduplicate; do not average percentages or double-add counts. Keep languages and incompatible branch mappings separate.

This round only adds recommendations and navigation. It does not move tests, modify coverage configuration, install tools, add tests or regenerate measured data.

<a id="project-fs-layering"></a>

## 12. Supplement: ProjectFS Layering Backlog

This section adds future refactoring recommendations. **It does not describe implemented changes or add functional defect findings.** Scope extends beyond sessions.rs to the SMS filesystem, shared repository/object storage, Spearlet local sessions and admin transfer state. The goal is focused responsibilities and dependencies, not mechanically reducing method counts.

### 12.1 Diagnosis

In the inspected version, ProjectFileSystem implementations span ten files and contain 37 associated functions/methods with sms-rustfs enabled, including new but excluding free functions and Plan methods. Without that feature there are 36. This is not evidence of exceeding a method-count threshold: the issue is one type combining request orchestration, authorization, lock discovery, state transitions, handle management and GC coordination.

Impl blocks in different files still operate on the same dependencies. Shorter files do not automatically establish encapsulation: understanding commit requires navigating session lookup, upload verification, authorization, lock planning and repository publication. Internal mechanisms and externally meaningful use cases share the same method surface.

The architecture is not wholly unlayered. ProjectFsRepository, ContentStore, HandleRegistry, MutationCoordinator and the shared S3UploadStore already provide valuable boundaries. A unified facade also prevents RPC/HTTP callers from assembling authorization and publication themselves. Preserve these foundations and first relocate rules and mechanisms that do not belong on the facade.

### 12.2 Responsibility Changes

The findings below retain their review-time context. B3 has extracted [LockPlanner](../src/sms/project_fs/lock_plan.rs), and the former coordinator now lives in [domain_locks.rs](../src/sms/project_fs/domain_locks.rs). B4 places Prepare/Renew/Abort rules on [WriteSession](../src/sms/project_fs/write_session.rs) and shared identities/results in [types.rs](../src/sms/project_fs/types.rs), retaining use-case IO and authorization. See the [refactor plan](project-filesystem-refactor-plan-en.md) for implementation results.

B5 now places read close/expiry with reads, stat/list with directory operations, and write controls/commit/maintenance/tickets under writes. Backend construction no longer depends on the facade; repository queries and mutations use the single publication/recovery entrypoint. Historical filenames below link to their current owners. See the [current responsibility map](project-filesystem-distributed-write-en.md#44-use-case-ownership-and-read-lifetimes); review-time method counts and coverage values are not remeasured here.

B6 applies the suggested local ownership names, extracts append-base loading, and moves browser transfer/retry/disposal into [useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts). The page now exposes mounted retry cancellation before PUT responds, using phase rather than waiting for progress text. See the [resource lifetime table](project-filesystem-distributed-write-en.md#45-spearlet-ownership-and-browser-transfer-lifetimes). Earlier naming and cancellation observations describe the review-time implementation, not the current layout.

| Current Area | Layering Or Reading Problem | Minimal Direction | Preserve |
| --- | --- | --- | --- |
| [service.rs](../src/sms/project_fs/service.rs), [directories.rs](../src/sms/project_fs/directories.rs) | Construction, access context, authorization, queries and namespace use cases share one type; helpers and external operations are hard to distinguish | Retain assembly and public use cases at the facade; make namespace authorization, coordination and repository calls explicit. Define access-policy contracts before optionally extracting a small component | Do not push authorization into the storage repository or duplicate namespace rules in RPC/HTTP |
| [coordination.rs](../src/sms/project_fs/coordination.rs), [former coordinator.rs](../src/sms/project_fs/domain_locks.rs) | Lock registration is separate, but path tracing and lock planning remain facade methods; the two names are easily confused | Move plan/trace/ancestors into a planner depending only on the repository and required configuration; initially retain one coordination entrypoint | Total order, shared/exclusive modes, guarded rereads and full release/retry on set changes; no separate lock registry per component |
| [sessions.rs](../src/sms/project_fs/writes/mod.rs), [write_session.rs](../src/sms/project_fs/write_session.rs) | change_write combines locking, identity, authorization, Prepare/renew/Abort rules and persistence; the domain type owns only some rules | Evolve WriteSession with pure state behavior using explicit time and limits; retain IO, authorization and publication in the write use case | No repository access, signing or locking inside state methods; preserve wire/schema and existing state semantics |
| [session_commit.rs](../src/sms/project_fs/writes/commit.rs), [uploads.rs](../src/sms/project_fs/upload_backend.rs) | Upload configuration/error mapping, ticket orchestration, HEAD and publication span files without a prominent main flow | Distinguish configuration assembly, storage adaptation and write use cases; make prepare/upload/commit phases visible while reusing upload storage | HEAD outside guards, then reread and revalidate authorization/epoch/spec; tickets bounded by leases; durable conflicts and historical COMMITTED results |
| [io.rs](../src/sms/project_fs/reads.rs), [commit.rs](../src/sms/project_fs/reads.rs), [handles.rs](../src/sms/project_fs/handles.rs), [read_pins.rs](../src/sms/project_fs/read_pins.rs) | Read open/read, close, expiry and content protection are scattered; commit.rs misdirects readers | Group read-snapshot lifecycle and merge the small close implementation into the read module; keep registry and protection mechanisms separate | Snapshot identity, active protection and retained close outcomes differ; establish append-base pins before releasing guards; do not unify read/write handle protocols |
| [lifecycle.rs](../src/sms/project_fs/maintenance.rs), [session_maintenance.rs](../src/sms/project_fs/writes/maintenance.rs) | Read-handle expiry, session expiry and object GC have different lifetimes but can appear to be one generic cleanup operation | Keep explicit maintenance use cases and document scan, guarded protection/durable claim and remote deletion stages; consider a separate collector only once dependencies are clear | Recovery before reclamation; guarded DELETING publication and unlocked remote deletion; terminal retention differs from permanent tombstones; maintenance never publishes writes |
| [repository.rs](../src/sms/project_fs/repository.rs), [repository/](../src/sms/project_fs/repository/) | Paths, indexes, session/pin validation, batches and recovery are widely distributed with unclear call preconditions | Define internal query/path, atomic domain-write and publication/recovery groups; name guard fields and document entrypoint contracts | One authoritative repository and shared recovery barrier; do not break cross-record atomicity with separate NodeStore/SessionStore instances; page reads are not cross-page snapshots |
| [rpc.rs](../src/sms/project_fs/rpc.rs), [rpc_writes.rs](../src/sms/project_fs/rpc_writes.rs), [admin adaptation](../src/sms/web_admin/project_fs_writes.rs) | Further mixing DTO conversion, identity resolution and domain operations invites duplicated rules across entrypoints | Restrict adapters to transport identity, request/result conversion, error expression and invocation of shared use cases | No duplicated quota, conflict, state-transition or GC decisions in RPC/HTTP; no repository-wide tonic::Status rewrite now |
| [task_files.rs](../src/spearlet/task_files.rs), [task_files/runtime.rs](../src/spearlet/task_files/runtime.rs), [task_files/write.rs](../src/spearlet/task_files/write.rs) | Short-lived clients, execution owners, local buffers, frozen outcomes and durable remote sessions are different layers obscured by generic names | Keep control flow in the client, shared resource lifetimes in runtime and byte budgeting in Buffer; distinguish local/remote state with names and lifecycle tables | Do not merge local State and SMS WriteState into a generic state machine; registry removal cannot release budget still owned by bytes |
| [ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) and admin API | Presentation, progress, retry/cancel and uncertain remote outcomes can become one component state | Let a domain hook own one transfer lifetime; keep directory/rendering in the page and admin API separate from signed PUT | Local cancellation does not prove remote Abort success; 404 is not commit success; retry the same ID/spec/bytes without replaying append |

### 12.3 Target Responsibilities And Dependencies

```text
RPC / HTTP adapters
  -> ProjectFileSystem: read / namespace / write / maintenance use cases
       -> WriteSession / Node: domain state and invariants
       -> access policy / lock planner: shared coordination mechanisms
       -> ProjectFsRepository / ContentStore / S3UploadStore: persistence and IO
```

This is a responsibility diagram, not a requirement for four trait layers or a Service per noun:

- **Adapters** do not decide durable state; Wasm/MCP/Spearlet/Web entrypoints use the same server-side semantics.
- **Use cases** expose ordering and side effects while owning or transferring required guards. Do not hide entire workflows in generic with_transaction/with_access wrappers.
- **Domain rules** determine legal changes from supplied state, time and limits, without depending back on the facade or transport.
- **Coordination mechanisms** use only necessary repository/configuration/shared-registry dependencies. Lock planning may query metadata and must not be described as a pure, IO-free function.
- **Persistence** owns layout, indexes, consistency validation, atomic batches and recovery. Do not remove transactional invariants and leave only generic CRUD.

Extracted components must not hold the entire ProjectFileSystem and forward every operation back to it. Prefer narrow references or existing shared ownership, not another all-purpose Context, cyclic Arc graph, coordinator or publication barrier.

### 12.4 First Write-Session Example

change_write is a suitable first extraction point for state rules. Its target main flow is:

1. Acquire membership, Task lease and domain guards.
2. Load the current session and check the original owner.
3. Apply operation-specific authorization and validity checks. Abort differs from Prepare/Renew; do not normalize them into one stricter check.
4. Invoke domain behavior with explicit time/limits. Repeated Prepare must match the frozen spec; Renew cannot exceed the maximum deadline; Abort must not rewrite committed outcomes.
5. Transfer old/new records and guards to atomic repository persistence, retaining pin/index updates and worker ownership after request cancellation.

prepare/renew/abort are candidate method names, not APIs added this round. Begin target resolution, Commit's unlocked HEAD/guarded revalidation and GC's durable deletion claim remain IO use cases rather than forced additions to pure WriteSession methods.

### 12.5 Implementation Order

Perform Section 8 batch A correctness fixes first. Layering changes then proceed in small batches, separately from defect fixes:

| Order | Work | Completion Check |
| --- | --- | --- |
| 1 | Fix module roles, key contracts and behavioral tests; record the pre-refactor coverage scope | Distinguish product/test, use case/mechanism and memory/durable state; no prerequisite for a repository-wide percentage |
| 2 | Extract lock planning, then session state rules independently | Narrower dependencies without the whole facade; unchanged lock sets, error codes, terminal/renewal semantics and serialized layout |
| 3 | Group read, namespace, write and maintenance; address misleading filenames and positional guards | Isolate mechanical moves as reviewable changes; no fixed method-count splitting; retain logical test modules, selectors and visibility |
| 4 | Clarify upload assembly/adaptation, repository entrypoints, Spearlet ownership and frontend transfer hooks | One boundary at a time; no second upload/publication path and no merging of inequivalent local/remote states |

Independent change scopes mean independently reviewable work, not authorization to create Git commits. No such code changes were implemented this round.

### 12.6 Acceptance And Coverage

- Preserve the established membership -> Task lease -> domain guards -> authorization -> publication admission coordination order and each use case's existing early checks. Generic authorization wrappers must not remove owner-based Abort/status access after Task deletion.
- Retain existing assertions for rename/commit concurrency, one same-base winner, revocation/epochs, Unknown recovery, continued in-flight durable publication after cancellation, GC late PUT and permanent tombstones.
- Add small table-driven tests for extracted state rules: Open/Prepared/terminal, matching/different specs, idle/max deadlines and append minimum size. Pure-rule tests do not replace repository, RPC or real object-storage verification.
- Lock-planning tests compare full resource sets and shared/exclusive modes and preserve changed-set retries. Reuse AST boundary checks rather than relying only on filenames or strings.
- Follow [Section 11](#coverage-plan) denominators and feature/backend lanes: map moved production logic to its new path without raising metrics through test-directory moves, broader exclusions or duplicate counting. Unexecuted lanes remain unmeasured.
- Success means more cohesive use-case flows, narrower internal dependencies and callers that do not assemble locks/state themselves, not fewer methods. This documentation update ran no behavioral tests or coverage and did not change product layering.
