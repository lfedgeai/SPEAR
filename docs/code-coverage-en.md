# Code Coverage Testing Guide

## Overview

This document describes how to perform code coverage testing in the SPEAR Next project. Code coverage is an important metric for measuring test quality and helps us understand how well our code is tested.

## Tool Selection

### Reproducible baseline after the modular refactor

From the repository root, run each frontend independently after `npm ci` in its directory:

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

`cargo-tarpaulin` is still available as a legacy option (mainly for Linux environments).

### Installing cargo-llvm-cov

```bash
cargo install cargo-llvm-cov
rustup component add llvm-tools-preview
```

## Configuration Files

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

## Usage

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

## Output Formats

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

## Makefile Targets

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

## Script Descriptions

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

## Coverage Goals

### Current Settings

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

## Troubleshooting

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

## CI/CD Integration

Refer to the `.github/workflows/coverage.yml` file to understand how to integrate code coverage testing in GitHub Actions.

## Related Resources

- [cargo-tarpaulin Official Documentation](https://github.com/xd009642/tarpaulin)
- [Rust Testing Guide](https://doc.rust-lang.org/book/ch11-00-testing.html)
- [Code Coverage Best Practices](https://martinfowler.com/bliki/TestCoverage.html)
