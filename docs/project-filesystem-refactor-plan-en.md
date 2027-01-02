# ProjectFS Optimization Plan

Status: ProjectFS B0-B7 implementation and local acceptance complete, 2027-01-02. Unmeasured environments and later repository hotspots remain explicitly separate; coverage CI and percentage gates are not deployed.

[中文](project-filesystem-refactor-plan-zh.md) | [Repository Review](code-review-2027-01-02-en.md) | [Layering Rationale](code-review-2027-01-02-en.md#project-fs-layering)

## 1. Scope And Principles

The first delivery focuses on ProjectFS across SMS, Spearlet, admin UI, relevant tests and coverage. Other repository hotspots are separate follow-ups, not prerequisites for restructuring every module at once.

- Preserve RocksDB, one SMS metadata authority, direct Spearlet uploads, fine-grained locking and one production write path.
- Preserve public RPC/HTTP/Wasm contracts, persisted schema, content versions and append conflict semantics. Update internal references together without legacy entrypoint aliases.
- Do not add dependencies, change lockfiles, delete user data or automatically commit/push. Surface any additional necessary change and its impact before proceeding.
- Keep behavioral fixes separate from mechanical moves. Update bilingual comments, current documentation and related tests with every batch.
- Do not optimize solely for method/file counts or coverage percentages. Never disable tests or broaden exclusions to obtain passing results.

## 2. Target Responsibilities

| Owner | Responsibility After Cleanup | Explicitly Excluded |
| --- | --- | --- |
| ProjectFileSystem | Public file use cases, authorization/locking/IO order and guard transfer | Lock-set algorithms, every state-transition detail, object-storage protocol implementation |
| Lock planner | Discover complete resource sets from operations and metadata | Uploads, authorization decisions, metadata writes or an independent lock registry |
| WriteSession | Prepare/Renew/Abort rules for supplied time, limits and state | Repository access, Task queries, signed tickets or background publication |
| ProjectFsRepository | Paths/indexes, atomic domain writes, pins, publication and recovery | RPC DTOs, frontend state or duplicated access policy |
| TaskFilesClient / runtime / Buffer | Control flow / execution resource lifetimes / byte budgets | Combining local and durable remote states into a generic state machine |
| Admin domain hook | One transfer's retry/cancel/unmount lifetime | Directory rendering or mixed authentication for admin API and signed PUT |

A facade legitimately retains business methods. The goal is fewer internal mechanisms depending on it, not an empty facade surrounded by forwarding Services.

## 3. Batches And Dependencies

The scoped B0 baseline needed for B1.1, the B1.1-B1.4 fixes, B2 ProjectFS organization, B3 lock-planning/guard layers, B4 pure state rules, B5 use-case/repository organization and B6 local ownership/admin transfers are complete. B7 now completes the B0 behavior/ownership matrix, independent local coverage baselines and real-backend acceptance. Each batch may contain multiple independently reviewable changes, not one large PR or authorization to create Git commits.

| Batch | Scope | Prerequisite | Completion |
| --- | --- | --- | --- |
| B0 | Behavior, tests and responsibility baseline | None | Record existing failures, unmeasured scope, product/test identity and critical invariants |
| B1 | Known correctness findings | B0; reproducible regression first | Fix relevant failure paths, retain assertions and establish a post-fix baseline |
| B2 | Product/test boundaries | Relevant B1 test lanes are usable | Normal builds exclude support; tests remain discovered and executed |
| B3 | Lock planning and named guards | B2 | Narrow planner dependencies with unchanged complete lock sets and guard lifetimes |
| B4 | Session state rules | B3 | Clear use-case flow, table-driven pure-rule tests and unchanged durable state |
| B5 | Read/namespace/write/maintenance and repository organization | B4 | Cohesive flows without changing atomic storage boundaries or the single write path |
| B6 | Spearlet and frontend responsibilities | B1; combined regression follows B5 | Explicit local ownership, independent transfer state and reliable cancellation/retry |
| B7 | Coverage, real acceptance and delivery | B2-B6 | Reproducible domain reports, explicit build/backend acceptance and implementation-aligned docs |

B1 Kubernetes and legacy test-entrypoint fixes are independent correctness work, not technical dependencies of lock-planner extraction. Prioritize them as separately schedulable work without mixing them into ProjectFS mechanical cleanup.

## 4. Detailed Work

### B0: Fix Behavior And Reading Maps

1. Record the worktree, feature combinations, discovered tests and product/test registrations. An uncommitted baseline is not simply HEAD.
2. Map Begin/Prepare/Commit/Abort/Read/GC, marking reauthorization, unlocked IO, guarded rereads, guard transfer and atomic publication.
3. Run relevant Section 5 baselines, distinguishing pre-existing failures, missing prerequisites and new regressions. Missing Docker, WasmEdge or coverage tools means unverified scope.
4. Fix the coverage denominator and tool versions; collect scoped baselines when available. Running only direct-upload features must not conceal default-feature failures.

Deliver execution records, behavior/test inventories and the dependency map. Historical passing counts do not replace this baseline.

### B1: Fix Behavior Without Renaming

| Item | Code Scope | Acceptance |
| --- | --- | --- |
| B1.1 Abort retry | [task_files.rs](../src/spearlet/task_files.rs), [runtime.rs](../src/spearlet/task_files/runtime.rs), related tests | First AbortWrite fails before execution; retry still uses AbortWrite. Retain bounded trusted-owner pending-abort identity without relying on ordinary get removing cancelled Writes; finish remotely ABORTED without publication |
| B1.2 Unknown outcome recovery | [ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx), [transfer API](../web-admin/src/api/project-fs-transfer.ts) | After Status/Abort both return 404, allow acknowledged exit and directory refresh without claiming a save or replaying append |
| B1.3 Trustworthy tests | Default/direct-upload fixtures, [RustFS E2E](../tests/rustfs_blobstore_e2e.rs), [daemon fixture](../tests/common/project_fs_daemon.rs) | Preserve default unsupported behavior and a genuine direct-upload lane; explicit E2E fails on missing prerequisites; restart/panic logs survive in artifacts |
| B1.4 Independent repository fixes | [Kubernetes](../src/spearlet/execution/runtime/kubernetes.rs), [Makefile](../Makefile) | Distinguish nested Results; serialize structured Jobs with nonempty env coverage; tests clean only owned processes, never occupants selected by port |

Strengthen existing assertions where coverage exists instead of adding synonymous tests. Establish failing regressions for P1 fixes, implement minimal corrections and retain a post-fix baseline.

B1.1 implementation record:

- The real RPC regression first reproduced a rejected AbortWrite followed by a successful retry while the remote session remained OPEN.
- Reuse the existing Write registry entry: local cancellation releases buffers and rejects write/close, but preserves the ID/owner and both admission permits for AbortWrite retry. Confirmation removes it; idle/absolute expiry still reclaims it, without a new registry or background RPC.
- 24 runtime/RPC regressions plus one depth and one architecture-boundary regression passed, covering dropped requests, client reconstruction, owner takeover, identity isolation, deadlines and quotas. No whole-repository run, live Docker acceptance or coverage measurement was performed.
- See [distributed-write section 40](project-filesystem-distributed-write-en.md#40-single-handle-abort-retry) for the behavior.

B1.2 implementation record:

- Initial regressions reproduced swallowed HTTP status and the missing acknowledgement exit after an append's commit response was lost.
- Retain the original error, distinguish unavailable sessions from other failures, and require explicit acknowledgement before releasing local pending state and refreshing. Never claim success, roll back content or replay append.
- All 37 scoped frontend tests and the 26 inherited Rust regressions passed; typechecking and changed-file lint passed. No new dependencies, compatibility path or second uploader were introduced.
- See [distributed-write section 41](project-filesystem-distributed-write-en.md#41-missing-browser-write-sessions). This is not the completed structural refactor.

B1.3 implementation record:

- The initial default ProjectFS run passed 62 tests and failed 35, all related to tests requiring direct-upload capability. Only actual upload cases move into the `sms-rustfs` lane, retaining every existing case and assertion. Default depth validation now exercises the metadata control directly while preserving the direct-upload entry assertion.
- The default lane passed 66 tests, including new RPC/HTTP unsupported-upload, exact binary-read and deleted-identity isolation regressions. Direct-lane verification exposed one stale concurrent-abort assertion after B1.1; it now checks `Cancelled` before confirmation, `NotFound` after confirmation and remote `ABORTED`.
- Native fixtures write each log generation directly to `E2E_ARTIFACT_DIR/native-<UUID>/`, while configuration and databases remain in independently cleaned temporary directories. New regressions cover restart, normal shutdown, startup failure and panic, without port scans or an extra log-copying path.
- Explicit RustFS E2E fails without Docker. A subprocess regression isolates PATH without changing the host environment. CI now runs default, direct-upload and diagnostic contract entries separately; workflow YAML validation passed.
- All 142 direct-upload/runtime regressions, one architecture check, three daemon diagnostic regressions and one missing-Docker regression passed. All 35 baseline failing test names ran successfully in the direct-upload lane; none were deleted. The library's two existing Docker tests remain ignored and are not counted as passes.
- The unified dispatcher actually ran `storage,project-fs`: RustFS checksum/immutable-upload/CORS, BlobStore lifecycle, and SMS plus two Spearlets with concurrent append and RocksDB restart recovery all passed, three tests total. This macOS run produced conflicts `[0,-70]`, content version 2 and final bytes `00 ff 0d 0a 41`.
- Four daemon logs survived normal shutdown (two SMS generations and one per Spearlet), together with two suite logs. This run's RustFS containers were removed; existing local development containers were untouched. Formatting, diff whitespace and workflow YAML checks passed.
- See [E2E organization](e2e-testing-en.md#local-projectfs-contract-lanes) for execution boundaries. Product logic, dependencies and lockfiles are unchanged; the whole repository, release image and coverage were not rerun.

B1.4 implementation record:

- Distinguish `Ok(Ok(()))`, `Ok(Err(error))` and the outer timeout. Return query errors unchanged after best-effort Job deletion; deletion failure cannot replace them. Only confirmed completion returns success, and the timeout response is unchanged.
- Construct the complete Job with existing `serde_json`, placing environment variables inside the container and preserving quotes, newlines, backslashes and Unicode. Resource configuration, commands and defaults are unchanged; successful log bytes retain CRLF and trailing blank lines.
- Initial tests also reproduced a manifest left behind after failed apply. The same batch now cleans it before propagating the apply error, without changing its contents.
- `test-ui` reuses `web-admin-test`, removing port/name-based termination of external processes, unrelated bundle builds and Playwright installation. Four entrypoint regressions verify a foreign listener survives, no process scan occurs, install/test failures propagate and missing npm fails explicitly. CI runs these checks.
- All nine Kubernetes unit tests, six isolated public-entry tests, 26 inherited Rust regressions and 37 inherited frontend regressions passed, plus four UI entrypoint tests. The subprocess-only helper is explicitly invoked by parent cases, not counted as skipped feature coverage.
- Rust formatting, diff whitespace and workflow YAML validation passed. Dependencies and lockfiles are unchanged. No real Kubernetes cluster, RustFS/image acceptance or repository-wide coverage was run. See [runtime and UI contracts](e2e-testing-en.md#runtime-and-ui-contracts) for behavior and commands.

### B2: Align Test Purpose And Compilation Isolation

1. Collect ProjectFS write/HTTP/process fixtures in domain-local test_support while preserving actual cfg(test) and feature gates.
2. Move repository-private tests/support into repository/tests and repository/test_support. Handle large MCP/Wasm inline suites separately in their own modules.
3. Use accurate names such as Fixture, TestRpcServer and WriteTestDriver. Mock comments do not turn reachable production paths into tests.
4. Prefer physical moves with stable logical module names. Ancestry changes require updating super, visibility, path registration and process self-restart --exact selectors.
5. Compare test names/counts before and after moves; run normal builds, test builds and AST/source-boundary checks.

Acceptance: support does not enter product dependencies, and integration tests continue using public APIs without widening production visibility to reach helpers.

B2 implementation record:

- Moved 16 test-only files into domain-local `test_support/`, `repository/tests/` and `repository/test_support/`. `#[path]` preserves logical parents, private access and existing feature gates, without broader production visibility, compatibility aliases or another write path.
- Named helpers `WriteTestDriver`, `HttpTestHarness`, `TestRpcServer`, `TestWorkerProcess` and `TestUploadServer` to express their roles. Existing assertions, full test names and the process restart selector remain unchanged.
- Added four AST boundary checks for every moved file's registration, test/feature isolation and exact subprocess selector, including negative feature-only/optional-test conditions. They passed alongside the two existing architecture checks and are included in CI.
- All 66 default and 127 direct-upload full test names match before and after the move. All 66 default tests passed; the direct-upload selection plus SMS, Spearlet and Wasm callers passed 152 tests. Two original Docker tests remain ignored in the fast run and are not counted as passing.
- `cargo check --lib --bins` passed with both default and `sms-rustfs` configurations, separately validating isolation between normal product builds and test builds.
- Explicitly ran and passed `process_tests::distributed_writes_across_processes` separately, using real RustFS, independent OS children and RocksDB to verify a single concurrent-append winner, owner cleanup, process loss and database reopen. This confirms that the moved fixtures retain working `--exact` self-restarts.
- See the [test code map](e2e-testing-en.md#projectfs-test-code-map) for locations and compilation boundaries. Current design documents and historical review links point to the new files; historical findings retain their original context.
- Boundary-test formatting, diff whitespace, 458 relative file links and workflow YAML validation passed. Dependencies and lockfiles are unchanged; this batch did not measure coverage or rerun image/Compose acceptance or whole-repository regression.
- This batch covers ProjectFS test organization only. Large inline MCP/Wasm suites in other domains remain separate module-level work, without expanding this batch's source refactor.

### B3: Extract Planning And Make Guard Ownership Explicit

1. Extract planning from [coordination.rs](../src/sms/project_fs/coordination.rs) into [LockPlanner](../src/sms/project_fs/lock_plan.rs), using the repository and required depth configuration; move plan/trace/ancestors while initially keeping coordinate at the facade.
2. Preserve optimistic discovery, total-order acquisition, guarded replanning and whole-set retry, including the eight-attempt limit. The planner must not hold the entire facade.
3. Place planning in lock_plan.rs while retaining the short coordination.rs entrypoint; mechanically rename coordinator.rs to domain_locks.rs. Express Session quota intent without changing requested resources.
4. Convert PublicationGuards to named fields in a separate change, checking acquisition order, transfer, destruction order and worker guard retention.

Tests cover complete resources and shared/exclusive modes for Read/List/Create/Move/Remove/Begin/Session/Publish, same-ID retry, append's two-content protection, namespace-change retry and guards during Unknown/cancellation. Reuse [domain_locks_tests](../src/sms/project_fs/domain_locks_tests.rs) and [repository/coordination_tests](../src/sms/project_fs/repository/tests/coordination_tests.rs).

B3 implementation record:

- LockPlanner holds only the shared repository reference and max_depth, not the facade. It performs no authorization, upload, metadata mutation or lock acquisition. Metadata IO is permitted, so this is not described as pure logic. coordination.rs retains roughly 50 lines for discovery/acquisition/revalidation, with the same eight-attempt limit and whole-set release/retry.
- DomainLocks replaces the MutationCoordinator name with unchanged resource order, cancellation release and entry reclamation, without compatibility aliases or a separate registry. Session / MaintainSession replace the boolean flag and make the latter's WriteQuota ownership explicit.
- PublicationGuards uses three named ownership fields for membership, domains and task_access, preserving destruction order and whole-value transfer to the background worker. There is no early destructuring/release or publication-admission change.
- Added seven complete planning-contract tests, strengthened the existing cancelled-publication test for retention/release of all three guards, and added one architecture dependency check. The first architecture run misclassified visibility and self as dependencies; AST handling was corrected with positive/negative cases retained and no weakened product assertions.
- All 73 default ProjectFS tests and 179 direct-upload/caller tests passed. Two original explicit Docker cases remain ignored in the fast channel. Three architecture checks, four isolation checks and 37 inherited frontend tests passed.
- Normal product `cargo check --lib --bins` passed for both default and `sms-rustfs` configurations. The explicit live RustFS multi-process test also passed, covering a single concurrent-append winner, owner cleanup, process loss and RocksDB reopen, without substituting mocked uploads for object-storage acceptance.
- Related Rust formatting, diff whitespace and 418 relative file links passed; dependency declarations and lockfiles are unchanged. Image/Compose and remote CI were not rerun in this batch.
- See [lock planning and guard layers](project-filesystem-distributed-write-en.md#42-lock-planning-and-guard-layers). Historical reviews retain their original findings with current implementation locations added. This batch did not measure coverage or run whole-repository regression.

### B4: Extract State Rules And Preserve IO Ordering

1. Extend [WriteSession](../src/sms/project_fs/write_session.rs) with pure Prepare/Renew/Abort behavior using explicit time and limits, without a state-machine dependency.
2. Simplify [change_write](../src/sms/project_fs/writes/mod.rs) to locking, loading, owner checks, operation-specific validation, state calculation and atomic save. A generic write-permission check must not block Abort/status.
3. Move shared data types referenced by the domain model out of service.rs into the existing model or one small types.rs, removing the model's facade-module dependency without a file per type.
4. Begin target resolution, Commit HEAD/revalidation and GC claims remain IO use cases, not state-object responsibilities. Preserve persisted record format.

Tests cover Open/Prepared/all terminal states, matching/different frozen specs, append total size, idle/max deadlines, repeated Abort and post-Task-deletion status/abort, with unchanged RPC codes and serialization.

B4 implementation record:

- WriteSession::prepare/renew/abort take explicit time and required limits, returning a new value without clock or repository access. Prepare preserves liveness/epoch, specification, append length, frozen equality and deadline validation order; failures leave the source unchanged.
- change_write retains membership, Task leases, domain guards, owner checks, operation-specific authorization/epoch reads and atomic save. Terminal Abort returns without republication, and the original owner can still use Status/Abort after Task deletion.
- A small types.rs holds FsAccessContext, FileInfo and DirectoryPage. Consumers import the new location directly with no old-path alias/re-export. Fields, serde attributes and durable state formats remain unchanged. Begin, Commit and GC IO stays outside the state object.
- Added eight pure-rule tests, three serialization tests, three repository use-case boundary tests and one architecture check, totaling 15. They cover six states, monotonic/capped/overflowing deadlines, error precedence, frozen fields, idempotent cleanup, JSON escaping and unknown fields. Pure tests start no services and use no clock.
- The first run passed 193 direct-upload/caller tests, four architecture checks, four isolation checks and 37 inherited frontend tests. Existing RPC/HTTP, RocksDB reopen, cancelled-publication and pin tests continue to run without disabling or weakening assertions.
- All 87 default ProjectFS tests passed, as did normal product `cargo check --lib --bins` in both configurations and separately invoked live RustFS multi-process acceptance. The two original Docker tests retain their ignored markers in the fast channel.
- Related Rust formatting, diff whitespace and 440 relative file links across six bilingual documents passed. Dependencies and lockfiles are unchanged. Coverage, whole-repository regression, image/Compose and remote CI were not run.
- See [pure WriteSession state rules](project-filesystem-distributed-write-en.md#43-pure-writesession-state-rules). This batch introduces no state-machine library, whole-facade rewrite or coverage claim.

### B5: Group Use Cases, Repository And Read Lifetimes

1. Merge read close from commit.rs into the read module to remove write-commit ambiguity; distinguish snapshot identity, active pins and retained close outcomes.
2. Group existing read, namespace, write-session and maintenance use cases. Writes may use a writes directory with entrypoints/commit/maintenance, but directory grouping alone does not complete responsibility extraction.
3. Separate upload assembly, UploadError mapping, ticket generation and publication use cases. Reuse S3UploadStore and do not restore SMS byte writes.
4. Expose repository query/path, atomic domain-write and publication/recovery groups while retaining one KV, shared recovery and cross-record batches rather than separate NodeStore/SessionStore instances.
5. Preserve GC recovery/expiry, guarded protection plus DELETING claim, and unlocked deletion. Do not create a general-purpose GC Service without a demonstrated independent lifetime.

Tests cover idempotent read close, snapshots after rename, read authorization after deletion, append read pins, one same-base winner, historical COMMITTED results, quota, tombstones/late PUT and no early guard release on failures.

B5 implementation record:

- reads.rs now owns open/read/abort/close/expiry; directories.rs owns stat/list and namespace mutations. service.rs retains shared construction, identity, authorization and settings; types.rs owns OpenFile and FileInfo conversion alongside existing records.
- writes/ groups durable controls, commit, maintenance and upload-ticket use cases. upload_backend.rs only assembles the existing S3UploadStore and maps errors, without a facade dependency. Old modules are removed with callers updated directly, not preserved as aliases.
- Repository queries.rs and mutations.rs separate lookup from domain batches. publication.rs owns all native KV access, admission, recovery and detached execution. The same KV, barrier, cross-record batch and transferred guards remain; no NodeStore/SessionStore or second uploader was introduced.
- Five new lifecycle/recovery tests distinguish opened snapshots, active pins and retained close outcomes, verify rename/deletion/owner behavior and paused-read expiry, and ensure queries cannot bypass uncertain-publication recovery. Two AST checks constrain method ownership and native KV access. Existing assertions remain enabled.
- All 92 default ProjectFS tests, 198 direct-upload/caller tests, six architecture checks, four isolation checks and 37 frontend tests passed. The fast direct-upload run retains two existing explicit Docker ignored markers, not counted as passes.
- Normal product builds passed for both default and sms-rustfs configurations. The separately invoked live RustFS multi-process test passed, covering concurrent append, owner cleanup, process loss and RocksDB reopen.
- Related Rust formatting, diff whitespace and relative file links passed; dependencies and lockfiles remain unchanged. Existing dead-code warnings remain. No whole-repository coverage, fresh image/Compose, remote CI or WasmEdge acceptance was run.
- See [use-case ownership and read lifetimes](project-filesystem-distributed-write-en.md#44-use-case-ownership-and-read-lifetimes). Historical review/coverage values retain their original time and path semantics, while source links lead to current modules.

### B6: Clarify Spearlet Ownership And Admin Transfers

1. Mechanically rename Owner/Write/State/Admission in an independent change to express execution ownership, local sessions and permits; add a lifetime table.
2. Extract load_append_base from write.rs while preserving OpenCleanup, fixed deadlines, freeze timing and budget ownership until the final bytes clone drops.
3. Extract a transfer/retry/cancel/dispose domain hook while reusing existing API coordination rather than implementing another uploader. Separate business phase, numeric progress and display copy.
4. Keep directory queries/rendering in Browser. Signed PUT must not carry admin authentication or inherit the admin API base URL.

Tests cover owner/global permits, pending open/close/owner cancellation, buffer release and same-ID/spec/bytes retries, plus mounted retry cancellation, unmount, late responses and unknown-outcome exit. Do not change the Committed-admission capacity tradeoff by default.

B6 implementation record:

- Owner/Admission/Write/State are now ExecutionFileOwner/WriteAdmission/LocalWriteSession/LocalWriteState, with no aliases. The [lifetime table](project-filesystem-distributed-write-en.md#45-spearlet-ownership-and-browser-transfer-lifetimes) distinguishes client, owner fence, permits, frozen bytes and retained results.
- [load_append_base](../src/spearlet/task_files/append.rs) owns bounded original-base assembly and remote renewal, inside the unchanged fixed opening deadline. OpenCleanup and freezing remain in write.rs; byte-budget ownership is unchanged.
- [useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts) owns same-ID pending retry, cancellation, disposal and late-response isolation, with numeric progress and structured notices. Browser retains metadata/query/render/translation/download URL responsibilities and reuses the existing API coordinator.
- Mounted retry exposes a phase-driven cancellation button before PUT responds, verified in English and Chinese. Tests also preserve same Blob/spec/ID retries, missing-session acknowledgement and no publication after cancellation.
- Ten new cases passed: two local lifetime/input tests, six hook tests and two localized browser cases. Four inherited Rust tests received only type-name adaptations; their original assertions remain enabled.
- Default related Rust 111, direct-upload/caller 200, architecture six, test isolation four and frontend 45 tests passed. Both normal lib+bins product builds and separately invoked real RustFS multi-process acceptance passed. Two existing explicit Docker cases remain ignored in the fast library run, not counted as passes.
- TypeScript, changed-file ESLint, related Rust formatting, whitespace and relative links passed. Existing dead-code warnings remain; no dependencies/lockfiles changed. No new coverage, full B0 matrix, fresh Linux image/Compose, remote CI or WasmEdge acceptance is claimed.

### B7: Coverage And End-To-End Acceptance

1. Consolidate existing cargo-llvm-cov/V8 entrypoints with fixed versions, features, source inventories and exclusion reasons; collect once and export HTML/LCOV.
2. Stabilize reproducible local reports before adding active CI gates. Report Rust backends, SDK host/guest and Admin/Console/shared UI separately; no all-features command.
3. Keep comparable scope across production moves and distinguish harness, daemon and guest hits. Without instrumentation evidence, guest metrics remain N/A.
4. After relevant default/upload tests, AST boundaries and native E2E pass, validate a Linux image freshly built from current source rather than claiming an old image certifies new changes.
5. Update current API/indexes/distributed-write, module-owners, E2E and coverage docs while retaining the historical review, and publish an unmeasured-scope list.

Enable coverage gates gradually after stable baselines: module non-regression, changed-line gates and critical-path review. Proposed thresholds in [review Section 11](code-review-2027-01-02-en.md#coverage-plan) are not deployed by this plan.

Implementation record (2027-01-02):

- Fixed cargo-llvm-cov 0.8.5 lanes clean workspace instrumentation and profiles, collect once and export three formats without suppressing cleanup/test/export failures. All 11 coverage contracts and 21 tooling contracts pass. Earlier invalid report arguments, cross-lane profiles and stale binary maps are recorded, corrected and independently rerun; old reports remain retained but do not supply current baselines.
- V8 inventories include canonical shared-UI paths and separate consumption by Admin/Console. Admin 299 and Console 79 tests pass; both production builds and final TypeScript checks pass.
- Default complete package 1,358 and direct complete package 1,436 tests pass; SDK native 43 pass. Two existing Wasm tests now exercise default EIO rejection and direct success while retaining return/trap cleanup and completion markers. No production error mapping was changed.
- Real RustFS storage, native SMS/two-Spearlet, newly built Linux ARM64 runtime and isolated Compose acceptance all pass. The image is built from current business sources, not an old release; cleanup and restart artifacts are retained.
- Formal UT trigger `2711709e-565a-4274-b65f-f138452dfb01` published 84 unique passing cases and four reverified fixed historical issues. B3-B6 reports remain unchanged.
- The [B7 ledger](project-filesystem-acceptance-2027-01-02-en.md) completes the behavior/ownership matrix and records domain denominators, evidence and unmeasured scope. All three workspace-clean LLVM lanes exported JSON, LCOV and HTML; full default/direct line coverage is 77.47%/78.63%. The portable inventory records each lane separately, with default excluding direct-only source maps. Remote coverage CI/gates, WasmEdge and guest/daemon instrumentation are not claimed complete.

## 5. Verification Entrypoints

Run these commands from the repository root. The implementation records above identify each batch's actual verification; listing an entrypoint does not claim it has all been completed. Check tools, system libraries and Docker prerequisites first. Focused tests do not replace full-package regression.

```bash
bash scripts/cargo.sh check --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib --bins
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib sms::project_fs
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib sms::project_fs
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib spearlet::task_files
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --test architecture_boundaries --test project_fs_test_boundaries
npm --prefix web-admin run test -- src/features/projects/ProjectFsBrowser.test.tsx src/features/projects/useProjectFsTransfer.test.ts src/api/project-fs-transfer.test.ts --maxWorkers=2
npm --prefix web-admin run build
E2E_SUITES=storage,project-fs bash scripts/e2e.sh
```

Final package regression:

```bash
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib --bins --tests --no-fail-fast
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib --bins --tests --no-fail-fast
```

Ignored/external-service tests require their existing explicit entrypoints; these commands do not certify them. WasmEdge uses its corresponding feature in a separately provisioned environment. Image/Compose require an explicitly selected fresh E2E_IMAGE. Use the [current coverage guide](code-coverage-en.md) for B7's fixed tools, scope and failure-propagating entrypoints, not the retained historical commands.

## 6. Stop Conditions And Follow-Up

- Stop at the current batch if critical assertions fail instead of stacking refactors. List missing environments as blockers; do not delete/ignore tests.
- Treat quota, retention, protocol, schema or dependency changes as separate decisions, not hidden mechanical cleanup.
- Preserve existing user changes. Any withdrawal must affect only identified batch-owned edits, never reset the entire worktree.
- After initial ProjectFS delivery, separately address Wasmi bindings/execution, SMS composition/gateway direction, configuration phases, Console request identity and SDK Boa hotspots.

Each later hotspot follows contracts/tests, one responsibility extraction and build/behavior verification, without speculative frameworks. **B7 local acceptance is complete**; future CI gates and the repository hotspots above require their own scope rather than extending this ProjectFS batch.
