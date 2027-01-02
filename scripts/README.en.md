# Scripts

This directory contains common helper scripts used in this repo for local development, coverage, and end-to-end (E2E) validation.

Chinese README: [README.md](./README.md)

## E2E / Integration

### e2e.sh

- Purpose: Unified E2E entrypoint with suite logs and prerequisite failures.
- Typical usage: `make e2e`
- Environment variables:
  - `E2E_SUITES=storage,project-fs,image,docker,compose` selects a comma-separated subset; `auto` means `storage,project-fs`
  - `E2E_IMAGE` is required by `image` and `compose`; `E2E_ARTIFACT_DIR` selects the log directory
  - `E2E_LINUX=1` (on non-Linux, run Linux binaries + Docker via `make e2e-linux`)
- Called by: Makefile `e2e` target.

### e2e-docker.sh

- Purpose: Run mounted Linux binary acceptance using the shared isolated Docker fixture. Missing prerequisites fail; non-Linux hosts must provide `E2E_BIN_DIR` or explicitly select `E2E_LINUX=1`.
- Typical usage: `make e2e-docker`
- Called by: `e2e.sh` or Makefile `e2e-docker` target.

### e2e-compose-rustfs.sh

- Purpose: Run the local topology with the E2E overlay under a generated project name, random ports and private data volumes; validate objects and credential persistence.
- Typical usage: `make e2e-compose E2E_IMAGE=spear:e2e`
- Notes:
  - Requires Compose 2.24.4+ and local runtime/RustFS images; never builds or pulls
  - Uses its own master key, ignores development project settings, refreshes SMS ports after restart
  - Saves logs/state and removes only its own project resources on success, failure or termination; cleanup failures remain failures
  - Calls `compose-credentials-smoke.py` for bounded readiness and credential create/recover/delete checks

See the [E2E guide](../docs/e2e-testing-en.md) for the suite matrix and cross-build requirements.

### compose-rustfs-smoke.sh

- Purpose: Validate a running local `deploy/docker/compose.local.yaml` stack end-to-end through the SMS admin object API and RustFS health endpoint.
- Typical usage: `make compose-rustfs-smoke`
- Notes:
  - Assumes the local compose stack is already up
  - Uploads a temporary object, validates retain/pin/unpin/release/delete semantics, then removes it

## Coverage

### coverage.sh

- Purpose: Collect once with installed `cargo-llvm-cov 0.8.5`, then export HTML, LCOV and JSON.
- Typical usage: `make coverage` or `make coverage COVERAGE_LANE=direct`.
- Lanes: `default` (`wasmi,rocksdb`), `direct` (adds `sms-rustfs`), `project-fs` (filtered tests).
- Each run uses a new report directory and records toolchain, features, worktree and exclusions. Failure stops export; no installation, fallback or old-report deletion.
- See the [coverage guide](../docs/code-coverage-en.md) for denominators and the [B7 ledger](../docs/project-filesystem-acceptance-2027-01-02-en.md) for measured scope.

### quick-coverage.sh

- Purpose: Run the explicit ProjectFS-related selection through the same collection/export script.
- Typical usage: `make coverage-quick`.
- Quick changes test selection, not failure handling or timeouts. It is not whole-package coverage.
