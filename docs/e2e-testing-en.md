# E2E Test Organization

## Layers

Keep different failure domains separate. A storage integration test does not prove that a release image starts, and a connectivity smoke test does not prove write consistency.

| Layer / suite | Existing entry | Responsibility |
| --- | --- | --- |
| Fast contracts | [Dockerfile contracts](../tests/docker_image_contracts.rs), [dispatcher contracts](../tests/e2e_entrypoint_contracts.rs), [script lifecycle contracts](../tests/e2e_scripts_test.py) | Feature selection, invalid input, failure propagation and cleanup; no Docker needed |
| Storage / `storage` | [BlobStore](../tests/rustfs_blobstore_e2e.rs), [immutable uploads](../tests/project_fs_upload_integration.rs) | Real RustFS lifecycle, checksum, immutable PUT/retry and CORS |
| Native processes / `project-fs` | [daemon acceptance](../tests/project_fs_daemon_integration.rs) | Current host-built SMS, two Spearlets, Wasm ABI and RocksDB recovery |
| Release image / `image` | [image acceptance](../tests/project_fs_image_e2e.rs) | The same business contract against Linux runtime images, plus permissions and shutdown |
| Mounted binaries / `docker` | [connectivity test](../tests/testcontainers_e2e.rs) | Linux binaries, structured health/registration and graceful shutdown in isolated containers |
| Deployment smoke / `compose` | [Compose script](../scripts/e2e-compose-rustfs.sh) | Isolated real Compose topology, object storage and credential persistence |

Live model/provider tests, microphone/device tests and browser UI tests remain separate opt-in suites. They are not implicitly included in these isolated E2E runs and may require credentials, network services or hardware.

## Commands

Use the repository Rust toolchain and a running local Docker daemon. Native and image runners work on Linux and macOS; the image itself must be Linux and runnable by Docker. No new dependency or lockfile is required.

```bash
make test-e2e-contracts
make e2e-list
make e2e                     # storage + project-fs, not every optional suite
make e2e-storage
make e2e-project-fs

make image-spear-wasmi IMAGE_REPO=spear IMAGE_TAG=e2e USE_CARGO_MIRROR=0
make e2e-image E2E_IMAGE=spear:e2e
make e2e-compose E2E_IMAGE=spear:e2e
make e2e-docker              # Linux host; builds its local binaries
# On macOS, explicitly supply Linux binaries:
E2E_BIN_DIR=/tmp/linux-binaries E2E_DOCKER_IMAGE=spear:e2e make e2e-docker

E2E_SUITES=storage,project-fs,image E2E_IMAGE=spear:e2e make e2e
```

[The dispatcher](../scripts/e2e.sh) explicitly selects `wasmi,rocksdb,sms-rustfs`, uses `--locked`, and executes ignored tests with `--ignored --nocapture --test-threads=1`. Missing Docker, an absent image, an invalid suite or a failed test returns nonzero; it must not be reported as a skipped success.

### Local ProjectFS Contract Lanes

The default lane retains directory, metadata, read, authorization and unsupported-upload contracts. `Fixture::create` only seeds read data; it does not prove a production upload occurred. Tests requiring Spearlet buffers, signed tickets, PUT and Commit explicitly require `sms-rustfs`, with their existing assertions preserved. Mixed test modules remain enabled, including metadata publication, coordination and recovery in default builds.

```bash
bash scripts/cargo.sh test --locked -p spear-next --lib sms::project_fs::
bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --lib sms::project_fs::
bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs \
  --test project_fs_daemon_integration --test rustfs_blobstore_e2e
```

The second command uses a local HTTP backend fixture to exercise the real direct-upload client. It requires no Docker and does not replace RustFS acceptance. The third runs non-ignored daemon lifecycle and missing-Docker regressions; real backend cases still require explicit E2E selection. CI runs all three entries separately; a passing direct-upload lane cannot substitute for the default lane.

### ProjectFS Test Code Map

Everything below is test code and excluded from normal product builds. Directories express physical ownership; actual isolation comes from `cfg(test)` on the [ProjectFS registrations](../src/sms/project_fs/mod.rs) and [repository registrations](../src/sms/project_fs/repository.rs), not filenames or comments.

| Location / type | Purpose | Compilation gate |
| --- | --- | --- |
| [test_support/mod.rs](../src/sms/project_fs/test_support/mod.rs) / `Fixture` | Isolated projects, metadata and local content; seeds read data | `test` |
| [write_driver.rs](../src/sms/project_fs/test_support/write_driver.rs) / `WriteTestDriver` | Real Spearlet buffer, gRPC controls and direct PUT; not a second SMS write path | `test`; actual upload scenarios require `sms-rustfs` |
| [http.rs](../src/sms/project_fs/test_support/http.rs) / `HttpTestHarness` | HTTP contracts through the real admin router and gRPC service | `test` |
| [process_backend.rs](../src/sms/project_fs/test_support/process_backend.rs) / `TestRpcServer` | SMS authority and isolated RustFS assembly for process tests | `test + sms-rustfs + rocksdb` |
| [process.rs](../src/sms/project_fs/test_support/process.rs) / `TestWorkerProcess` | Owns test children and sends commands to the production `TaskFilesClient` | `test + sms-rustfs + rocksdb` |
| [observed_kv.rs](../src/sms/project_fs/repository/test_support/observed_kv.rs) / `ObservedKv` | Observations, blocking and fault injection over real MemoryKv | `test` |
| [upload_server.rs](../src/sms/project_fs/repository/test_support/upload_server.rs) / `TestUploadServer` | Controlled HEAD / conditional PUT backend; not proof of S3 signatures or RustFS compatibility | `test + sms-rustfs` |
| [repository/tests/](../src/sms/project_fs/repository/tests/) | Private repository contracts and [real RPC lifecycle tests](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) | `test`, preserving each module's existing feature gate |

Physical moves use `#[path]` to preserve logical modules, so private `super` access, full test names and the process restart `--exact` selector stay unchanged. `test_support/mod.rs` contains only the original `test_support` module; the other files in that directory keep separate registrations, without new re-exports or compatibility aliases. Process acceptance in `tests/common/` continues to drive products through public APIs, without widening production visibility for fixtures.

```bash
bash scripts/cargo.sh test --locked -p spear-next \
  --test project_fs_test_boundaries --test architecture_boundaries
bash scripts/cargo.sh check --locked -p spear-next --lib --bins
bash scripts/cargo.sh check --locked -p spear-next --features sms-rustfs --lib --bins
```

[AST boundary checks](../tests/project_fs_test_boundaries.rs) verify the one-to-one mapping of moved files to registrations, exact test/feature gates and the subprocess selector. Negative cases ensure `any(test, feature)` and feature-only conditions cannot pass as test isolation. CI includes these checks. Moves also require comparing default/direct-upload `--list` inventories by full name and actually running both lanes; compilation alone does not prove tests were retained.

### Runtime And UI Contracts

```bash
bash scripts/cargo.sh test --locked -p spear-next --test kubernetes_runtime_contracts
make test-ui-contracts
make test-ui WEB_TEST_WORKERS=2
```

[Kubernetes contracts](../tests/kubernetes_runtime_contracts.rs) exercise the public runtime using a fake `kubectl` only in isolated child processes. They check success log bytes, query errors, timeout, cleanup errors and the full parsed Job, including nonempty environment values with quotes, newlines and Unicode. No real cluster is contacted. A status-query error is returned after best-effort Job cleanup; cleanup failure cannot replace the query error. The outer timeout still returns a failed timeout response. Job manifests use structured JSON accepted by `kubectl`, with `env` under the container; temporary manifests are removed after either apply outcome.

`test-ui` delegates to the canonical Web Admin Vitest target, with bounded workers and normal failure propagation. It does not build a bundle, install Playwright, start a daemon, scan ports or terminate existing processes. Missing npm fails rather than claiming a successful skip. [Entrypoint tests](../tests/ui_test_entrypoint_test.py) use an owned disposable listener and command doubles to verify these rules without installing packages. CI runs these contracts independently of browser E2E.

### Real Backend Suites

Image construction and acceptance remain separate operations. `E2E_IMAGE` must already exist locally; the fixture records and runs its immutable image ID. `E2E_RUSTFS_IMAGE` optionally overrides the image suite's RustFS reference (default `rustfs/rustfs:latest`); use a digest for a reproducible backend qualification. Corporate Cargo CA requirements follow the [deployment guide](./docker-local-guide-en.md#corporate-cargo-ca); do not disable TLS.

`docker` and `compose` remain explicit suites rather than part of `auto`. All Make targets now use the same dispatcher and artifact directory. `docker` defaults to Wasmi; `WASM_BACKEND=wasmedge` also requires matching Linux libraries via `E2E_WASMEDGE_LIB_DIR` or the existing Cargo build output. `E2E_DOCKER_IMAGE` chooses the runtime base (default `debian:trixie-slim`); it must match the binaries' architecture and system libraries.

`make e2e-linux` uses `E2E_BIN_DIR` when provided; otherwise it uses an already installed `cross` to build locked x86_64 GNU binaries. It no longer installs a Rust target or silently switches to musl. Unsupported hosts or missing prerequisites fail instead of reporting a skipped success.

`compose` requires Docker Compose 2.24.4+ and an existing unified `E2E_IMAGE`. It layers [compose.e2e.yaml](../deploy/docker/compose.e2e.yaml) over the existing local topology, uses a generated project name, dynamic loopback ports and project-scoped volumes, and ignores inherited development project names, URLs and master keys. It performs no build or pull. It retains the original object lifecycle checks and uses [the credential smoke helper](../scripts/compose-credentials-smoke.py) before and after SMS restart, refreshing the host port after restart. The override normalizes data paths for the unified image; it does not certify split images.

## Shared Scenario

The native and image targets share these modules under `tests/common/`:

- [project_fs_guest.rs](../tests/common/project_fs_guest.rs): the single Wasm program for seed, unclosed write and synchronized append.
- [project_fs_client.rs](../tests/common/project_fs_client.rs): bounded public RPC/HTTP calls, object registration, authoritative assignment reconciliation, reads and RustFS bucket setup.
- [project_fs_scenario.rs](../tests/common/project_fs_scenario.rs): publication assertions and post-restart verification, independent of process startup.
- [project_fs_daemon.rs](../tests/common/project_fs_daemon.rs): native child configuration, lifecycle and independent temporary directories.
- [project_fs_image.rs](../tests/common/project_fs_image.rs): SMS/two-worker/RustFS container topology and restart.
- [image_resources.rs](../tests/common/image_resources.rs): owned Docker IDs, isolated network, random loopback ports and diagnostics.

The common scenario verifies exact seed bytes, no publication without close, two appends opened on the same base before rename, exactly one winner and one `ESTALE`, stable node identity, `content_revision == 2`, and exact final bytes. After SMS is killed and restarted on the same RocksDB directory, the complete entry and bytes must match; the unclosed path and old renamed path must remain absent.

The image fixture additionally checks UID 10001, writable working directory, absence of build CA mounts/environment and graceful application exit code 0. It refreshes published ports after restart. The expected `ESTALE` comes from the service platform: native host errno for daemon tests, Linux 116 for image tests.

## Isolation And Evidence

The default suites create their own resources. The image fixture records container IDs before starting them and removes only those containers, their anonymous volumes and its own network. Normal cleanup checks command success; panic unwinding retains diagnostics and attempts cleanup without touching existing user containers or named volumes. A forced termination of the test runner cannot guarantee destructor execution.

The dispatcher prints its artifact directory and saves a log per suite. Set `E2E_ARTIFACT_DIR` to choose the directory; otherwise it creates one under the system temporary directory. Each image run adds its own subdirectory containing image identity, container logs, container states and a success result after checked cleanup. Full container environment metadata is not exported.

Each native daemon creates its own `native-<UUID>/` below that directory and writes each startup directly to a new `daemon-1.log`, `daemon-2.log`, and so on, recording the binary path and generation. Restart never overwrites earlier logs; startup failure and panic unwinding need no extra copying. Logs are outside the auto-deleted configuration/database directory and remain readable after normal shutdown or panic. Only owned children are terminated, without port or process-name scans; configuration, environment and databases are not exported.

Mounted-binary tests reuse the image resource owner, with no fixed network/container names. Compose always saves logs and state before removing only its generated project's containers, network and volumes. EXIT/INT/TERM cleanup preserves the original error; a cleanup failure after successful assertions also fails the run. Old `E2E_CLEANUP`/`KEEP_DOCKER_RESOURCES` settings no longer suppress cleanup. SIGKILL or a Docker daemon outage can still prevent cleanup. The standalone `make compose-rustfs-smoke` remains an explicit check of an already running development stack, not its lifecycle owner.

## CI

[Isolated E2E](../.github/workflows/e2e.yaml) runs on relevant pull requests, main pushes and manual dispatch. Its initial matrix is native Linux ARM64 with Wasmi. It runs fast contracts, storage and native-process acceptance, builds the actual unified `runtime` image, then executes image, mounted-binary and isolated Compose acceptance and uploads diagnostics even on failure. It does not push images, deploy services, require model API keys or modify registry credentials.

The workflow does not replace the existing core or release pipelines. Required-check/branch-protection settings are repository administration, not enabled by this file alone. Adding x86_64, WasmEdge, split images or Node/llama targets requires explicitly building and running those combinations; this job cannot certify them.

## Adding Scenarios

Keep Cargo test entry files under `tests/` and reusable helpers under `tests/common/`. Add behavior assertions to a shared scenario when both launchers must satisfy them; add launcher-specific checks only to that fixture. Use public APIs, bounded readiness checks and exact content/state assertions. Do not duplicate business state transitions in test helpers or use fixed sleeps to coordinate concurrent writes.

Tests that need external services stay ignored in the ordinary fast run but must be explicitly enabled by their suite. Avoid a single "run everything" command that silently consumes external credentials, changes an existing Compose stack or skips unmet prerequisites.

## B7 Local Acceptance

On 2027-01-02, `E2E_SUITES=storage,project-fs,image,compose E2E_IMAGE=spear-b7:20270102 bash scripts/e2e.sh` passed against a newly built Linux ARM64 runtime. Storage ran two contracts, native daemon acceptance one scenario, and image acceptance two scenarios including panic cleanup. Native and image scenarios each observed one append winner, preserved renamed node identity, and recovered after SMS restart.

Compose verified object lifecycle and encrypted credentials before/after SMS restart, then removed only its generated project resources. The image ID and cleanup evidence are recorded in the [B7 ledger](project-filesystem-acceptance-2027-01-02-en.md). This local execution is not a remote CI result or a daemon/guest coverage profile; mounted-binary Docker and WasmEdge lanes were not rerun in B7.
