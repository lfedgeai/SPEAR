# ProjectFS B7 Acceptance

## Scope

This is the B7 engineering ledger for the uncommitted worktree based on commit `3b433c366ee6ae729816381c478a01bde8b1e722`. It does not amend the closed B3-B6 unit-test reports. No dependency or lockfile changes are authorized. Backend, SDK, browser and actual-process evidence are separate lanes.

## Reproduction

- Rust: `rustc 1.91.1`, LLVM `21.1.2`, `cargo-llvm-cov 0.8.5`, macOS ARM64.
- Rust backend combinations: `wasmi,rocksdb` and `wasmi,rocksdb,sms-rustfs`, both with default features disabled. WasmEdge is a separate lane, never combined via `--all-features`.
- Frontend: lockfile-selected Vitest/V8 and Vite, two workers, application sources plus the shared UI package. Real paths and React deduplication prevent linked sources from being omitted as `node_modules`.
- Docker: Linux ARM64. A fresh `runtime` build uses current business sources and the Wasmi/direct-upload feature combination. A certificate problem may use only the [existing scoped public-CA secret](docker-local-guide-en.md), not disabled TLS verification.
- LLVM collection writes `run.txt`, the exclusion expression, summary JSON, LCOV and HTML to a new directory. Each run first clears workspace instrumentation and profiles with `clean --locked --workspace`, retaining dependency caches and prior reports. Shared-cache runs must remain sequential through all exports. No installation, report deletion, silent runner replacement or failure suppression occurs.

```bash
bash scripts/coverage.sh default /tmp/spear-cov-default-new
bash scripts/coverage.sh direct /tmp/spear-cov-direct-new
bash scripts/quick-coverage.sh /tmp/spear-cov-project-fs-new

COVERAGE_REPORT_DIR=/tmp/spear-admin-new npm --prefix web-admin run coverage -- src source-boundaries.test.ts --maxWorkers=2
COVERAGE_REPORT_DIR=/tmp/spear-console-new npm --prefix web-console run coverage -- src source-boundaries.test.ts --maxWorkers=2

bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb --lib --bins --tests --no-fail-fast
bash scripts/cargo.sh test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --lib --bins --tests --no-fail-fast
bash scripts/cargo.sh test --manifest-path sdk/rust/Cargo.toml --locked --workspace --no-fail-fast
E2E_SUITES=storage,project-fs bash scripts/e2e.sh
E2E_SUITES=image,compose E2E_IMAGE=spear-b7:20270102 bash scripts/e2e.sh
```

## Denominators

Known test-only Rust paths are excluded from report export, not from execution. Mixed production/inline-test files remain visible: these numbers are not a fully purified production-only denominator. Rust branches are not collected; LLVM regions are not branches. Handwritten build logic is verified by build contracts, not mislabeled generated code.

Each V8 source inventory is the complete per-file `coverage-summary.json`, not just imported application files. App rows exclude shared UI from their totals. Shared UI is shown per consuming app; different transforms may produce different executable-line counts, so these rows must not be summed or averaged into a union. A missing or non-emitted source is not automatically zero or 100% covered.

Daemon and guest execution results do not establish source coverage. Actual daemon profile propagation/collection and wasm guest instrumentation are separate unmeasured items unless explicitly recorded below.

## Behavior And Ownership Matrix

This closes the B0 reading/test map with current implementation evidence, not a reconstructed pre-change measurement. Test files below ran in the related/full lanes; external-process evidence remains separate.

| Contract | Responsibility | Regression Entry |
| --- | --- | --- |
| Begin/Prepare/Renew/Abort preserve owner, frozen specification, pins and terminal history | Write use cases authorize and persist; WriteSession owns pure rules | [Pure rules](../src/sms/project_fs/write_session_tests.rs), [durable sessions](../src/sms/project_fs/repository/tests/session_tests.rs), [authorization ordering](../src/sms/project_fs/repository/tests/session_transitions.rs) |
| Commit follows node identity across moves; same-base writers have one winner; retries return committed history | Commit rereads under domain guards and atomically publishes | [Content identity](../src/sms/project_fs/content_version_tests.rs), [commit contracts](../src/sms/project_fs/repository/tests/session_commit_tests.rs) |
| Unrelated files progress; path changes replan the whole lock set; no Project write mutex | LockPlanner discovers; DomainLocks acquires; use cases revalidate | [Coordination](../src/sms/project_fs/repository/tests/coordination_tests.rs), [guard lifetime](../src/sms/project_fs/domain_locks_tests.rs) |
| Uncertain publication requires recovery; request cancellation cannot release guards before atomic completion | Repository publication/barrier share the same KV | [Publication](../src/sms/project_fs/repository/tests/publication_tests.rs), [atomic deletion](../src/sms/project_fs/repository/tests/project_deletion_tests.rs) |
| Snapshot, active read pin and retained close result have distinct lifetimes | Read use cases and repository protection records | [Read lifecycle](../src/sms/project_fs/repository/tests/read_lifecycle.rs), [in-flight pins](../src/sms/project_fs/read_pin_tests.rs) |
| DELETING prevents republication/ID reuse, including forgotten sessions and late PUT after restart | Maintenance separates guarded protection decisions from object DELETE | [Persistent fences](../src/sms/project_fs/repository/tests/layout_tests.rs), [indexed GC](../src/sms/project_fs/repository/tests/nodes.rs) |
| Local cancellation, pending opening, admission and final body references release at the correct lifetime | Spearlet runtime, ExecutionFileOwner, LocalWriteSession and Buffer | [Local ownership](../src/spearlet/task_files/tests.rs), [RPC cleanup](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) |
| Pending transfer retries retain identity; disposal rejects late UI updates; only missing sessions permit dismissal | Transfer hook owns lifetime; Browser owns query/render/translation | [Hook](../web-admin/src/features/projects/useProjectFsTransfer.test.ts), [Browser](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx), [transfer API](../web-admin/src/api/project-fs-transfer.test.ts) |
| Default upload capability rejects with existing EIO mapping; both feature lanes clean up return/trap executions | Host ABI and existing error mapper, without a fallback writer | [Wasm contracts](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs) |
| Private fixtures stay out of normal builds; dependency direction remains inward | cfg(test) registration and architecture checks | [Architecture](../tests/architecture_boundaries.rs), [test isolation](../tests/project_fs_test_boundaries.rs) |

## Current Results

| Lane | Current Observation |
| --- | --- |
| Coverage entrypoint contracts | 11 passed: explicit lanes, one collection/three exports, compile/report parameter separation, cleanup/test/export failure propagation, profile isolation, source exclusions, version check and prior-report preservation; all 21 tooling contracts passed |
| Admin application | 299 tests passed; 2,066/2,871 executable lines; 2,343/3,546 branches |
| Shared UI through Admin | 124/133 lines; 81/87 branches; 14 emitted files |
| Console application | 79 tests passed; 724/968 executable lines; 510/791 branches |
| Shared UI through Console | 95/130 lines; 53/87 branches; 13 emitted files |
| Frontend production builds | Both passed; final TypeScript checks also passed |
| Default complete Rust package | 1,358 passed, zero failed, two ignored across 57 Cargo targets; library 1,177 passed. Child-process summaries are not counted twice |
| Direct complete Rust package | 1,436 passed, zero failed, nine ignored across 57 targets; library 1,251 passed/two ignored. The current full instrumented rerun after the Wasm test correction reproduced these totals |
| ProjectFS LLVM | Isolated rerun: 200 library, six architecture and four isolation tests passed; two explicit Docker library cases remained ignored. One collection exported summary JSON, LCOV and HTML successfully |
| Full direct LLVM | Workspace-clean rerun: 48,454/61,619 lines (78.63%), 64,308/82,406 regions; 345 emitted files; JSON, LCOV and HTML all exported |
| Full default LLVM | Workspace-clean rerun: 47,448/61,244 lines (77.47%), 62,936/81,908 regions; 343 emitted files; JSON, LCOV and HTML all exported |
| SDK native | Independent workspace: 43 passed, zero failed; this is not wasm guest source coverage |
| Fresh Linux image | Current-source `spear-b7:20270102`, Linux ARM64, built successfully using the existing scoped public-CA secret |
| Storage E2E | Two real RustFS contracts passed, explicitly enabling the external-service tests |
| Native ProjectFS E2E | One real SMS/two-Spearlet scenario passed, including rename, one append winner and SMS restart |
| Image E2E | Two passed, including scenario-panic cleanup and the shared publication/restart scenario |
| Compose E2E | Object lifecycle and encrypted credential recovery across SMS restart passed; owned containers/network/volumes were cleaned up |
| Formal UT report | Trigger `2711709e-565a-4274-b65f-f138452dfb01` published: 84 unique cases passed, including two modified Wasm cases; four inherited issues fixed, none open, no notices |

## Coverage Results

The Rust figures below come from workspace-clean reruns, isolating both profiles and binary coverage maps. All three lanes passed; JSON and LCOV line totals agree, and each HTML report exists. Earlier mixed-profile and profile-only exports are superseded rather than merged.

The [portable per-file inventory](project-filesystem-coverage-2027-01-02.json) retains relative source paths and tool counters for all three Rust lanes and both frontend consumers. These Rust rows are from the **ProjectFS-selected direct lane**, not full-package coverage:

| Domain | Emitted Files | Covered/Executable Lines | Covered/Total Regions |
| --- | ---: | ---: | ---: |
| SMS ProjectFS | 32 | 2,872/3,058 | 4,155/4,609 |
| Spearlet task_files | 6 | 764/798 | 979/1,047 |
| Shared storage content | 2 | 205/380 | 283/548 |

The ProjectFS-selected emitted Rust inventory has 345 files and 10,007/61,619 lines, including unrelated modules not selected for execution. Its 16.24% is **not** the repository's full-suite baseline. Rust branch counters are zero because branch coverage was not collected, not because every branch was missed.

Lane isolation is observable at [writes/commit.rs](../src/sms/project_fs/writes/commit.rs): direct covers 125/133 lines, while default covers 0/133. The earlier contaminated default report incorrectly inherited 125 covered lines. A zero here is expected for unsupported direct writes, not a reason to restore a fallback path.

The default inventory also excludes feature-only `src/storage/content/upload.rs` and `src/sms/blob_store_rustfs.rs`, which remain in direct. Feature-dependent blocks in shared files also change executable-line counts. Different lane denominators are intentional; do not average them into a union.

All 38 executable ProjectFS/task_files production files appear in this inventory. The only remaining non-test Rust file, [ProjectFS mod.rs](../src/sms/project_fs/mod.rs), contains module declarations and reexports only, so it has no executable-line coverage denominator.

## Evidence And Corrections

- Engineering evidence root: `/tmp/spear-b7-20270102`. Complete regression logs are `rust-default-final.log` and `rust-direct.log`; SDK is `sdk-native.log`. Final LLVM directories are `rust-project-fs-clean/`, `rust-direct-clean/` and `rust-default-clean/`, each with a matching `.log` and `html/html/index.html`.
- Frontend inventories are in `web-admin-canonical/` and `web-console-canonical/`. Application/shared-UI rows above deliberately have separate denominators.
- New image identity: `sha256:40c5b2b25ae0712170b780f73a03479f67e8b2312ded7cc5bab2ee2f0a08fe14`. `e2e-final/` retains storage/native/image logs, image identity, graceful-exit result, Compose state and checked cleanup.
- Initial default regression failed two stale upload assumptions. Existing tests now retain direct-write success and default EIO rejection, binary-content preservation and return/trap cleanup; a completion marker prevents an early assertion trap from masquerading as the expected trap. Production behavior was not changed to satisfy tests.
- The first LLVM collection passed all tests but rejected compile-only feature flags at `report`. Its failed log remains; the corrected script and new successful run prove all exports. Interrupted preliminary runs are not counted as failures or passes.
- Shared-cache `--no-report` later exposed accumulated raw profiles across lanes. The in-progress chain was stopped; earlier `rust-*-coverage/`, `rust-*-final-reports/`, `rust-project-fs-final/` and `rust-project-fs-exported/` exports remain historical evidence but are not independent baselines. Profile-only `rust-*-isolated/` runs separated hits but retained old binary coverage maps, including direct-only sources in default. Final collection therefore uses native workspace cleanup, retaining dependency caches but rebuilding workspace instrumentation. Five cfg(test)-registered helper/contract files are excluded from the final denominator, without skipping their tests.
- The first UT publication rejected overly broad test-directory bindings. Precise test-only paths were rerun, then the same trigger published with no errors/notices. Historical B3-B6 reports were not rewritten.

## PR 127 CodeQL Follow-up

CodeQL alert 82 (`rust/unsafe-deserialization`) identified unbounded newline reads followed by JSON decoding in the [process control fixture](../src/sms/project_fs/test_support/process.rs). This module requires `test`, `sms-rustfs` and `rocksdb`; it is not a production RPC endpoint. The finding is addressed in the fixture, without dismissing the alert or excluding it from analysis.

Both commands and replies now share a bounded reader: at most 64 KiB per frame, including its newline. Reception stops after at most one extra byte to reject oversized frames even if the peer neither sends a delimiter nor closes the connection. Length and frame completeness are checked before JSON decoding; unknown schema fields are rejected and serde_json's recursion limit remains enabled. Normal EOF is distinct from a truncated frame.

[Protocol regressions](../src/sms/project_fs/process_protocol_tests.rs) cover exact-limit and oversized messages, a still-open oversized sender, truncation, malformed data, unknown fields, nesting and preservation of binary command/reply ordering. Existing real-process acceptance remains enabled. The B7 totals and coverage above retain their original measurement; this test-fixture-only correction does not change production APIs or rewrite closed UT reports.

Local follow-up validation passed: eight protocol cases, four isolation checks and the existing real RustFS/multiprocess scenario. No CodeQL CLI is installed locally; alert resolution must be confirmed by the PR's new remote analysis, not inferred from unit-test success.

```bash
bash scripts/cargo.sh test --locked -p spear-next --no-default-features \
  --features wasmi,rocksdb,sms-rustfs --lib sms::project_fs::process_protocol_tests
bash scripts/cargo.sh test --locked -p spear-next --no-default-features \
  --features wasmi,rocksdb,sms-rustfs --test project_fs_test_boundaries
bash scripts/cargo.sh test --locked -p spear-next --no-default-features \
  --features wasmi,rocksdb,sms-rustfs --lib \
  sms::project_fs::process_tests::distributed_writes_across_processes \
  -- --ignored --exact --nocapture
```

## Unmeasured Scope

WasmEdge, wasm guest instrumentation, daemon profile propagation, remote CI execution and the mounted-binary Docker lane were not measured in this B7 run. SDK native tests do not certify the guest-only filesystem wrapper's source coverage. Coverage thresholds and active CI collection remain undeployed. Historical percentages in the [coverage guide](code-coverage-en.md) and [review](code-review-2027-01-02-en.md) retain their original point in time. Permanent tombstone compaction and large-file chunking remain separate unimplemented designs.
