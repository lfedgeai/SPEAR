# Code Coverage Testing Guide

## Current Entry Points

Coverage measures executed code, not test quality by itself. The current [B7 ledger](project-filesystem-acceptance-2027-01-02-en.md) separates backend, SDK, application, shared UI and actual-process evidence.

Use the installed `cargo-llvm-cov 0.8.5` and matching `llvm-tools-preview`. Scripts check the version and fail if prerequisites are missing; they do not install tools, fall back to tarpaulin, delete earlier reports or suppress failures.

```bash
make coverage                         # wasmi,rocksdb; complete spear-next package
make coverage COVERAGE_LANE=direct    # wasmi,rocksdb,sms-rustfs; complete package
make coverage-quick                   # explicit ProjectFS-related selection
make coverage coverage-html coverage-lcov  # one collection, all three exports
bash scripts/coverage.sh default /tmp/spear-default-new
bash scripts/coverage.sh direct /tmp/spear-direct-new
bash scripts/quick-coverage.sh /tmp/spear-project-fs-new
```

An explicit output directory must not exist. Otherwise a fresh directory is created below `COVERAGE_DIR` (Make defaults to `target/coverage`). Each run saves `run.txt`, `exclusions.txt`, `summary.json`, `lcov.info` and `html/`. Use `make coverage-open COVERAGE_REPORT=<actual-html-index>` to open one report explicitly.

Wasmi and WasmEdge are mutually exclusive; never use `--all-features` for this matrix. `default` and `direct` cover `--lib --bins --tests`; `project-fs` is filtered, not a whole-repository measurement. One `--no-report` collection feeds three `report` exports. The [script contracts](../tests/coverage_scripts_test.py) verify selection, failure propagation and report preservation.

Feature flags apply only to collection. `report` reuses the collected artifacts with package/lock selection and export options; forwarding compile-only feature flags caused the first real B7 export to fail despite passing tests. The corrected script passes 11 contracts, including cleanup failure and cross-lane profile isolation. With tool 0.8.5, the HTML index is at `html/html/index.html` under the run directory.

`COVERAGE_BUILD_DIR` may reuse a compatible local dependency cache, but only one coverage run may own it through collection and all exports. Before every collection, `cargo llvm-cov clean --locked --workspace` removes workspace instrumentation artifacts and profiles while preserving dependency caches and earlier reports. Cleanup failure stops the run. `run.txt` records the build directory and cleanup mode. Keep shared-cache lanes sequential and retain separate output directories; `--no-report` alone accumulates profiles and does not isolate runs.

Earlier B7 shared-cache reports lacked that cleanup and mixed feature-lane hits. A profile-only cleanup corrected hits but left old binary coverage maps: default still emitted the sms-rustfs-only `storage/content/upload.rs`. Workspace cleanup isolates both numerator and denominator; profile-only cleanup is insufficient. Earlier exports remain historical evidence but are invalid as independent baselines; use only the final reruns identified in the [acceptance ledger](project-filesystem-acceptance-2027-01-02-en.md).

The final inventory audit also excludes cfg(test)-registered `tests_*` directories and `test_utils.rs`, not only conventional `tests/` and `*_tests.rs` files. This removes five previously counted test-only files. The exclusion contract explicitly keeps mixed production files such as `upload_backend.rs`; their inline test contribution remains a disclosed denominator limitation.

## Denominators

- Rust export excludes known test-only paths, not their execution. Mixed production/inline-test files remain counted; do not call the result purely production-only. `exclusions.txt` records the actual expression.
- Sum covered and executable lines by source path before division, never average percentages. Retain per-file inventories when comparing a rename or move.
- LLVM regions are not branches. Rust branch coverage is not collected by this entrypoint.
- Native SDK tests, Wasm guest execution, harness coverage and daemon coverage are distinct. A successful guest or daemon test does not establish instrumented guest or daemon source coverage.
- The frontend includes application `src` and `packages/web-ui/src`, including unimported executable files. Test files and type declarations are excluded. Vitest resolves linked UI sources to canonical paths and deduplicates React and i18n.
- Report application and shared UI separately. Admin and Console consumption of shared UI can have different emitted denominators; do not sum or average them into a union.

Run the two applications sequentially with installed lockfile-selected dependencies:

```bash
COVERAGE_REPORT_DIR=/tmp/spear-admin-new npm --prefix web-admin run coverage -- src source-boundaries.test.ts --maxWorkers=2
COVERAGE_REPORT_DIR=/tmp/spear-console-new npm --prefix web-console run coverage -- src source-boundaries.test.ts --maxWorkers=2
```

V8 exports HTML, LCOV and `coverage-summary.json`; the latter is the per-file inventory. Its aggregate includes shared UI, so it is not the application-only percentage.

## Gate Status

No active coverage CI job or percentage gate is introduced by B7. Establish stable local results and denominators before adding incremental gates. Existing tests remain enabled; missing prerequisites, a failed collection or an unmeasured lane must remain visible. The historical 70/80/90 percent targets below were suggestions/configuration, not deployed guarantees.

## Historical Baseline

### Earlier Modular Refactor

The following commands and values record the earlier modular-refactor run, before B7's feature matrix, exclusions and shared-UI inventory. They are retained for provenance, not current reproduction:

```bash
npm --prefix web-admin run coverage -- --maxWorkers=2
npm --prefix web-console run coverage -- --maxWorkers=2
CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_TEST_INCREMENTAL=false bash scripts/cargo.sh llvm-cov --locked --no-default-features --features wasmi --lib --json --summary-only --output-path target/coverage/wasmi-lib.json -- --test-threads=1
```

Create `target/coverage` first when running Rust alone. The V8 reports include unimported `src` TypeScript/TSX, excluding test files and type declarations. Each app writes HTML, LCOV and JSON summaries to its own directory under `target/coverage`. Shared UI is a separate package, outside both app denominators. Default `make test` does not enable coverage.

| Suite | Tests passed | Lines | Branches |
| --- | ---: | ---: | ---: |
| Rust library, Wasmi only | 1070 | 52,554/69,143 (76.01%) | Not collected |
| Of which: SMS (`src/sms/`) | Not counted separately | 23,167/29,914 (77.45%) | Not collected |
| Of which: Spearlet (`src/spearlet/`) | Not counted separately | 28,657/38,101 (75.21%) | Not collected |
| Admin | 266 | 1,931/2,738 (70.52%) | 2,209/3,409 (64.79%) |
| Console | 76 | 722/961 (75.13%) | 506/781 (64.78%) |

Both module rows use the same `wasmi-lib.json`: sum covered and executable lines by source directory before dividing, rather than averaging file percentages. Both are included in the Rust library total; neither represents a separate end-to-end service test. The remaining Rust sources account for 730/1,128 lines.

The voice and object API batch changed neither production code nor coverage settings. Thirteen Console cases cover capture cleanup, resampling, PCM bytes and per-utterance sending. Sixteen Admin cases cover metadata and pagination, binary transfers, lifecycle requests and error responses. Against the preceding baseline, Console gained 128 lines and 40 branches; Admin gained 45 lines and 71 branches. The tests simulate browser devices and HTTP boundaries, not a physical microphone or deployed storage service. The Rust figure is from the preceding run.

Rust uses LLVM's default file set, **including compiled test code**; this is not production-only coverage or the WasmEdge/RocksDB/integration matrix. Console previously covered 586/961 lines and 456/781 branches. Three [connection lifecycle cases](../web-console/src/hooks/connectionLifecycle.test.tsx) raised the connection hook from 71 to 79 of 79 lines and from 17 to 25 of 31 branches, testing rejected sends, retry, and late events across reconnects. These figures are baselines, not thresholds.

We use `cargo-llvm-cov` as the primary code coverage tool. It works across platforms (macOS/Linux) and integrates well with LLVM-based tooling.

The remaining sections describe the old setup only. `tarpaulin.toml` remains a historical file, but the maintained scripts do not invoke it. Do not use its threshold or the obsolete commands below as the current workflow.

### Installing cargo-llvm-cov

```bash
cargo install cargo-llvm-cov
rustup component add llvm-tools-preview
```

## Historical Configuration

### tarpaulin.toml

The `tarpaulin.toml` file in the project root contains the legacy tarpaulin coverage configuration:

```toml
[report]
# Output formats: HTML report, LCOV format, JSON format
out = ["Html", "Lcov", "Json"]

# Output directory
output-dir = "target/coverage"

# Excluded files and directories
exclude = [
    "proto/*",           # Generated protobuf files
    "tests/*",           # Test files themselves
    "src/main.rs",       # Main entry point
    "src/bin/*",         # Binary entry points
    "examples/*",        # Example code
    "benches/*",         # Benchmark tests
]

# Included files and directories
include = [
    "src/config/*",
    "src/services/*",
    "src/sms/*",
    "src/spearlet/*",
    "src/storage/*",
    "src/utils/*",
    "src/lib.rs",
]

# Minimum coverage threshold
fail-under = 70

# Timeout setting (seconds)
timeout = 300

# Number of parallel test threads
jobs = 4

# Verbose output
verbose = true

# Skip cleanup
no-clean = false
```

## Historical Usage (Superseded)

### 1. Quick Coverage Testing

Use the provided quick script (tarpaulin-based):

```bash
# Run quick coverage test
./scripts/quick-coverage.sh

# Or use Makefile
make coverage-quick
```

### 2. Full Coverage Testing

Run complete coverage analysis:

```bash
# Run full coverage test
make coverage
```

### 3. Manual Execution

Use cargo-llvm-cov directly:

```bash
# HTML report (all features)
cargo llvm-cov --workspace --all-features --html --output-dir target/coverage

# LCOV report (all features)
cargo llvm-cov --workspace --all-features --lcov --output-path target/coverage/lcov.info
```

## Historical Output Formats

### HTML Report

- Location: `target/coverage/index.html`
- Provides detailed visual coverage reports
- View line-level coverage for each file

### LCOV Format

- Location: `target/coverage/lcov.info`
- Suitable for CI/CD integration and third-party tools

### JSON Format

Tarpaulin legacy output:

- Location: `target/coverage/tarpaulin-report.json`

## Historical Makefile Targets

The project provides the following Makefile targets:

```bash
# Comprehensive coverage (prefers cargo-llvm-cov when available)
make coverage

# HTML coverage report (llvm-cov)
make coverage-html

# LCOV coverage report (llvm-cov)
make coverage-lcov

# Quick coverage test (tarpaulin-based)
make coverage-quick

# Clean coverage data
make clean-coverage
```

## Historical Script Descriptions

### scripts/quick-coverage.sh

Quick coverage testing script:
- Check cargo-tarpaulin installation
- Clean old coverage data
- Run coverage test with default features
- Generate HTML and console output
- Automatically open browser to view report

### scripts/coverage.sh

Full coverage testing script:
- Support multiple feature combination testing
- Generate detailed coverage reports
- Include error handling and logging
- Generate summary reports

## Historical Coverage Suggestions

### Former Settings

- **Minimum coverage threshold**: 70%
- **Target coverage**: 80%+
- **Critical module coverage**: 90%+

### Coverage Categories

1. **Core Business Logic**: Requires 90%+ coverage
   - SMS services
   - Configuration management
   - Storage layer

2. **Utilities and Helper Modules**: Requires 80%+ coverage
   - Utility functions
   - Middleware

3. **Integration and Interface Layer**: Requires 70%+ coverage
   - HTTP routes
   - gRPC services

## Best Practices

### 1. Regular Execution

- Run quick coverage tests before each commit
- Run full coverage analysis weekly
- Integrate coverage checks in CI/CD pipelines

### 2. Focus on Quality over Quantity

- Focus on coverage of critical business logic
- Ensure testing of boundary conditions and error handling
- Avoid writing meaningless tests just for coverage

### 3. Analyze Reports

- Regularly review HTML reports to identify uncovered code
- Monitor coverage trend changes
- Develop improvement plans for low-coverage modules

## Historical Troubleshooting

### Common Issues

1. **Compilation Errors**
   ```bash
   # Ensure project compiles normally
   cargo check
   cargo test
   ```

2. **Permission Issues**
   ```bash
   # Ensure scripts have execute permissions
   chmod +x scripts/*.sh
   ```

3. **Dependency Issues**
   ```bash
   # Reinstall cargo-tarpaulin
   cargo install --force cargo-tarpaulin
   ```

### Performance Optimization

- Use `--jobs` parameter to adjust parallelism
- Exclude unnecessary files and directories
- Use `--skip-clean` to skip cleanup (when debugging)

## CI/CD Status

The previously referenced `.github/workflows/coverage.yml` is not an active workflow. The current local entrypoint and [E2E workflow](../.github/workflows/e2e.yaml) have separate purposes; E2E does not establish coverage gates.

## Related Resources

- [B7 acceptance and gaps](project-filesystem-acceptance-2027-01-02-en.md)
- [Module owners](module-owners-en.md)
- [E2E testing](e2e-testing-en.md)
