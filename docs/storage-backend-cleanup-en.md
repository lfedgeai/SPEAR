# Storage Backend Consolidation

Final scoped allocation check (verbatim; pending items are not validated):

```json
{"allocation_check": {"items": 21, "measured": 2, "excluded": [{"id": "allocation-437", "reason": "BASE and target production parser are identical; the added hunk is cfg(test) assertions only. No production capacity or allocation source changes at this position.", "source": "src/sms/config.rs:parse_object_storage_backend", "status": "not_applicable"}], "pending": 18}}
```

## Supported Backends

Production metadata uses RocksDB. Memory remains an explicit volatile backend
for tests and ephemeral services; it is not a persistent cache. Sled and evmap
implementations, dependencies and feature flags are removed. OpenDAL still owns
Objects and ProjectFS content, not their metadata.

`create_kv_store_from_config` is the configured entry point. The concrete factory
validates supported backends and parameters without a global replaceable factory
or legacy `KV_STORE_*` / `SPEAR_KV_*` environment path. Services retain their own
configuration loading and accept injected `Arc<dyn KvStore>`.

The [KV contract](../src/storage/kv.rs) is separate from
[configuration](../src/storage/kv/config.rs),
[factory](../src/storage/kv/factory.rs),
[Memory](../src/storage/kv/memory.rs),
[RocksDB](../src/storage/kv/rocksdb.rs), paging, atomic validation and serialization.
Domain repositories remain independent and share the runtime's authority.

## Configuration

Cargo defaults and both Makefile engine builds include `rocksdb`. SMS defaults,
TOML examples and Helm use RocksDB. `--no-default-features --features wasmi`
can still build a Memory-only binary; explicitly configure Memory in that case.
An unavailable backend fails, never silently falls back to Memory.

The unused `pool_size` / `--db-pool-size` / `SMS_DB_POOL_SIZE` settings and ignored
`compression_enabled` option are removed. Database TOML and KV parameters reject
unknown options. RocksDB retains its library-default compression.

SMS divides `database.max_cache_size_mb` (default 64 MiB) between admin and event
databases. Each RocksDB separately allows two 16 MiB write buffers. Read cache,
memtables, compaction, requests and OS memory are different budgets. A cache limit
is not a process RSS limit. No Moka cache is introduced.

## Existing Data

This is not a data-format migration. Keep old Sled directories and content intact.
RocksDB opens a new empty path or an existing RocksDB directory with `CURRENT`;
it refuses unknown non-empty directories, and RocksDB validates its manifest.
It never deletes or converts old files automatically.

The runtime initializes admin before its default `events_kv` subdirectory,
preserving the existing event path. A same-format RocksDB restart retains data.
Both configurations are validated before either database is opened.
Switching from Sled requires an explicit migration plan; merely changing
`db_type` does not migrate metadata. Do not point existing Objects/ProjectFS
content at empty metadata and expect automatic adoption.

## Build And Verification

Use `make build`, `make test`, or `bash scripts/cargo.sh <cargo arguments>`.
The duplicate factory examples are replaced by [kv-config](../examples/kv-config.rs).
Run it with `bash scripts/cargo.sh run --example kv-config`; the existing
[operation examples](../examples/kv-examples.rs) now demonstrate RocksDB persistence.
Both examples use temporary persistent storage, never user database paths.
On macOS the wrapper discovers the active SDK through `xcrun`, checks the C++
standard library header and preserves caller flags. It does not install tools
or change shell profiles. Xcode Command Line Tools, libclang and the project's
normal native dependencies are prerequisites. Other platforms pass through.

Persistent reopen and abrupt-process-exit tests run on RocksDB; volatile atomic
visibility and bounded-page tests run on Memory. Abrupt exit bypasses destructors,
but is not a physical power-loss test. Allocation capacity, Rust allocation bytes,
native cache usage and RSS measurements must be reported separately.
Backend-specific test helpers and imports are compiled only when RocksDB or
RustFS tests need them, keeping Memory-only builds free of unused-helper warnings.

AWS SDK remains for explicit RustFS bucket provisioning and the narrow
[immutable upload adapter](../src/storage/content/upload.rs), gated by
`sms-rustfs`. The adapter signs conditional PUT requests and checks verified
SHA-256 through HEAD; it does not replace OpenDAL reads/deletes or own metadata.
See the [distributed-write proposal](project-filesystem-distributed-write-en.md).
`object_store` remains a dev dependency for independent S3 acceptance tests.

## Resource Measurement

The isolated RocksDB test writes 8,192 / 65,536 records of 1 KiB (8 / 64 MiB
logical values), flushes SST files, then runs 16 concurrent point/page readers.
With a 1 MiB block cache, the successful feature-enabled library run measured:

| Measurement | 8 MiB dataset | 64 MiB dataset |
| --- | ---: | ---: |
| Block cache capacity (bytes) | 1,048,576 | 1,048,576 |
| Block cache usage (bytes) | 1,036,838 | 1,046,545 |
| Largest sampled memtables (bytes) | 9,439,232 | 33,319,904 |
| RSS before workload (bytes) | 18,841,600 | 18,857,984 |
| RSS after workload (bytes) | 57,556,992 | 88,473,600 |
| Peak process RSS (bytes) | 57,573,376 | 88,489,984 |

These are process-isolated controlled measurements, not whole-SMS steady-state
limits. Values are compressible; logical size is not physical SST size. RSS
includes native allocations and runtime memory, while Rust allocation tests count
only the measured caller thread, excluding harness/background-thread noise.
The tests assert native cache capacity/usage, two-write-buffer bounds, exact data,
bounded pages and sub-dataset-growth RSS. Neither these checks nor process-exit
recovery certify physical power-loss durability or an exhaustive allocation audit.

## Acceptance Status

- Feature-enabled library regression with `--include-ignored`: 1,023 passed, none
  failed or ignored, including live ProjectFS RustFS acceptance. KV integration
  suites passed 15 cases, and Objects RustFS lifecycle acceptance passed one case.
  Docker events confirmed both isolated RustFS containers actually started and
  were removed afterward; no production container or bucket was reused.
- Inherited Admin/Console cases: 123 passed. This is the selected historical
  regression set, not the complete frontend suite.
- Configuration parsing with 32/64 MiB cache budgets allocated 3,745 Rust bytes
  in each isolated run. Both inputs follow the same TOML numeric-parser branch;
  cache capacity is not eagerly allocated during configuration parsing.
- Shell syntax, Helm lint/rendering and Docker Compose configuration validation passed.
- Complete `make test` passed: WasmEdge 1,001 library tests, Wasmi 1,013 library
  tests, all enabled integration tests, Admin 235 tests and Console 52 tests.
  Live service tests retain their existing opt-in requirements; this command
  alone does not certify external providers.
- Benchmark/example compilation and both `kv-config` and `kv-examples` runs passed.
  Memory-only KV and ProjectFS tests passed all 23 cases without compiler warnings.
  The only change after complete `make test` was feature-gating a test helper;
  both Memory-only and feature-enabled backend suites passed again afterward.
  An earlier full build was interrupted by an external `cargo clean` deleting
  incremental compilation files; the successful full rerun is the acceptance result.
- The scoped allocation audit has 21 candidates: two measured, one excluded as
  test-only, and 18 not started. The resource tests above are not an exhaustive audit.

See [Objects storage](objects-storage-en.md),
[ProjectFS indexes](project-filesystem-indexes-en.md) and
[SMS cache budget](sms-cache-budget-en.md).
