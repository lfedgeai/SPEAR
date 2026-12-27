# Project Filesystem Backend Validation

[中文版本](./project-filesystem-validation-zh.md) | [Design](./project-filesystem-design-en.md) | [API](./project-filesystem-api-en.md)

## Scope

These checks exercise the real ProjectFS service and its existing storage adapters. They do not introduce a second filesystem implementation or change production behavior.

- [Persistent backend tests](../src/sms/project_fs/backend_tests.rs) cover RocksDB after a child process exits without running Rust destructors. Acknowledged file create/append, directory move/removal, and Agent write policy must survive. Unclosed create/append buffers must not publish.
- The same test module checks Memory close visibility, abort preserving the original bytes, deletion, and old-content reclamation. Memory remains volatile.
- [S3 acceptance](../src/sms/project_fs/s3_tests.rs) starts an isolated RustFS container, creates a dedicated bucket, and runs the production OpenDAL S3 adapter. It checks exact binary append, pinned old versions during GC, no upload before close, and preservation of an unrelated Objects-like namespace. The test still uses AWS SDK for bucket creation and `object_store` for the independent sentinel object; neither is the ProjectFS production content adapter.

S3 credentials are fixed test-only values passed to the child process, never written to production configuration. Container cleanup is owned by `testcontainers`; no existing container or bucket is reused.

## Reproduce

From the repository root, with Docker available:

```bash
bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --lib -- \
  project_fs_backend_ --include-ignored --nocapture
```

The S3 test is explicitly ignored in ordinary unit-test runs because it requires Docker and the `rustfs/rustfs:latest` image, matching the repository's local deployment. The command above explicitly executes it. A failed Docker startup or child process is an error, not a silent pass.

For metadata-only validation:

```bash
bash scripts/cargo.sh test --locked -p spear-next --lib -- \
  project_fs_backend_ --nocapture
```

Each persistent test launches only its own exact test function in a child process and requires exit code 73. The parent reopens the actual backend and compares complete bytes and metadata. Temporary metadata/content directories belong to the parent and are removed after verification.

> Current storage supports RocksDB (persistent) and Memory (volatile). References here to Sled/evmap, the old factory and legacy environment variables are historical, not executable configuration. See [backend consolidation](storage-backend-cleanup-en.md) for current commands, data protection and validation limits.

## Current Results

After backend consolidation, all three cases passed: RocksDB abrupt exit,
Memory close/abort visibility, and live RustFS version/namespace isolation.
The feature-enabled library run explicitly included ignored tests and passed
1,023 cases with no failures or skips. Objects RustFS lifecycle acceptance
separately passed its one case. Docker events confirmed both isolated containers
were created, started and removed by the test harness.

Automatic macOS SDK discovery and complete dual-engine `make test` also passed.
See [backend consolidation](storage-backend-cleanup-en.md) for counts and resource
measurements. Live S3 tests use Memory metadata; they do not certify combined
persistent-metadata/S3 crash recovery or physical power-loss durability.

The following section preserves pre-cleanup notes only. It is archival context,
not the current backend matrix.

## Archived Historical Notes

Earlier development phases also recorded pre-consolidation results that mentioned
Sled and evmap. Those names remain here only as migration history. They are not
part of the current ProjectFS backend or validation surface.

After the [OpenDAL content migration](content-storage-en.md) and shared Objects-instance wiring, the same existing acceptance suite was rerun with `--locked` and `--test-threads=1`. All three cases passed again, including the real RustFS child process. The test used its own container and bucket, leaving the running Compose deployment untouched.

The same command also passed all three cases after [indexed metadata and first-activation protection](project-filesystem-indexes-en.md). It exercises the current atomic indexes, streaming GC and content preflight, rather than relying on the earlier pre-index results. The temporary RustFS container was cleaned up; the existing Compose containers remained running.

During the earlier backend phase, RocksDB acceptance was attempted with `sms-rustfs,sled,rocksdb,evmap`, but `librocksdb-sys` could not compile because the local C++ toolchain could not find standard headers such as `memory` and `deque`. That ProjectFS-specific test did not execute. The unverified new case was removed; existing tests and production backend support remained unchanged. Subsequent [KV contract tests](../src/storage/kv/contract_tests.rs) successfully exercised native RocksDB atomic writes, pagination and reopen with the available SDK header path. Those results do not substitute for the missing ProjectFS-specific RocksDB crash test.

Process exit without destructors is not physical power loss: the operating system, filesystem, and storage device remain running. S3 success confirms RustFS protocol behavior in this setup, not every S3 provider or remote durability policy. The S3 test uses volatile MemoryKV metadata, so it does not certify persistent S3/metadata crash recovery.

Full chat-tool orchestration, separate SDK wrapper runtime tests, physical power-loss injection, and the open/AbortOwner arrival race are not covered by these backend tests. No coverage percentage is inferred from passing case counts.

## Historical Default Deployment Acceptance

Docker Compose and Helm now default to the same RustFS service with separate buckets: Objects uses `sms-objects`, while ProjectFS uses `sms-project-fs` with `projects/<project-id>/content/<content-id>` keys. Standalone SMS retains its local development default. See the [deployment guide](./docker-local-guide-en.md) for configuration, initialization, and migration boundaries.

- The focused Cargo run passed 31 cases covering SMS configuration, ProjectFS environment selection, and gateway memory/clone behavior. Five new configuration cases cover independent namespaces, secure defaults, explicit overrides, invalid input, and real CLI/TOML precedence. The formal unit-test report contains these five cases and two inherited gateway cases, not 31 newly added tests.
- Compose configuration validation, shell syntax checks, Helm lint, and default/development/local Helm rendering passed. Bucket initialization succeeded on first and repeated execution; selecting the same bucket for Objects and ProjectFS was rejected in both Compose initialization and Helm rendering.
- The Linux SMS image built with `wasmi,rocksdb,sms-rustfs` and was deployed successfully. Live HTTP and direct S3 checks verified no upload or publication before close, exact binary append, separate bucket contents, and isolation between two Projects.
- With RocksDB metadata and RustFS content, exact file bytes survived a normal SMS restart. Deleting the ProjectFS file left an independently created Objects object unchanged. Test fixtures were cleaned up without deleting existing data volumes, and SMS health and the HTTPS administration endpoint passed afterward.

This deployment check does not resolve the local native-toolchain failure described above or replace dedicated RocksDB backend tests. It verifies normal restart persistence, not abrupt termination or power-loss recovery. Helm was linted and rendered, not deployed to Kubernetes; the full `make test` suite was not run in this phase. Existing nonempty local content is not automatically migrated. Shared RustFS credentials provide namespace separation, not credential-level access isolation.
