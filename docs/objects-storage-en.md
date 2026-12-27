# Objects Storage

[中文](objects-storage-zh.md)

## Ownership

SMS creates one `KvBlobStore`, shared by RPC, HTTP and Admin. Objects and
ProjectFS use the runtime's business KV, with separate repositories and content
namespaces. OpenDAL handles immutable bytes; KV is the only metadata authority.
LocalFS JSON sidecars and the AWS content implementation are removed. AWS SDK
remains only for RustFS bucket provisioning.

## Layout And Recovery

`object:layout=kv-v1` identifies the layout. `object:meta:<uuid>` holds a
versioned record; `object:by_updated:<20-digit-time>:<uuid>` indexes ready
objects; `object:pending:<uuid>` indexes unfinished uploads and deletions.
Records and indexes are committed in one durable atomic KV batch.

Uploads publish `uploading`, write content, then publish `ready`. Deletion
checks pin, retention and consumers, publishes `deleting`, removes content,
then removes metadata. Startup and the next upload recover pending operations.
They never infer ownership from arbitrary unreferenced content.

First activation requires empty Objects metadata and content namespaces.
Existing content, unsupported markers and incomplete indexes fail closed.
Startup validates both directions of indexes and ready content lengths.
There is no online import, sidecar fallback or automatic deletion of old data.
Deploy with a new empty namespace or separately authorize offline migration.

All lifecycle mutations use the shared consumer-domain write lock. The spawned
commit task retains its owned lock after caller cancellation. An unknown KV
commit blocks Objects and consumer reads/writes until a successful sync barrier.
This is single-SMS coordination, not a distributed transaction or CAS.
Upload retries do not provide request-level deduplication.

Task references are protected before their snapshots are published. Released
relationships still protect objects while the persisted task references them;
rollback cleanup syncs and checks snapshot absence first. Missing dependencies
retain the existing blocked-Task behavior, while uploading/deleting objects
reject new consumers. Failed task writes may retain conservative protection.

## Memory And Cost

- KV scan pages contain at most 128 entries; each metadata record is at most 8 KiB.
- Object lists default to 100 results, accept at most 1000 and keep exact totals.
- Filtering and offset still scan matching candidates; total work can be O(N).
- Sixteen concurrent content/list queries are admitted. Metadata point reads
  share the lifecycle read lock. Writes serialize across the whole Objects domain.
- Upload/full-download limits use `max_upload_bytes`. Full downloads assemble
  bounded 1 MiB ranges. Individual range reads are limited to 16 MiB.
- Consumer responses reject more than 1024 records rather than silently truncate.
  Delete checks stream pages and stop at the first protecting reference.
- Database caching uses the existing [shared budget](sms-cache-budget-en.md).
  There is no extra object cache, and these bounds are not a process RSS limit.

> Current storage supports RocksDB (persistent) and Memory (volatile). References here to Sled/evmap, the old factory and legacy environment variables are historical, not executable configuration. See [backend consolidation](storage-backend-cleanup-en.md) for current commands, data protection and validation limits.

## IDE Feature Selection

The [workspace settings](../.vscode/settings.json) enable `sms-rustfs` for
Rust Analyzer in addition to Cargo's default features. RustFS-gated code is
analyzed instead of dimmed as inactive. This does not change CLI or Docker
build flags, select a runtime backend, or execute ignored E2E tests.
If the editor does not refresh automatically, run `rust-analyzer: Restart server`
from the command palette.

## Historical Validation

Tests cover exact binary content, filters and totals, restart, pin/refcount,
pending recovery, old-content preservation, corrupt indexes, concurrent retain,
rejected/unknown commits and cancellation during publication. Capacity tests
compare fixed-size ranges against differently sized objects; they measure
returned-buffer capacity, not peak allocations or native database cache memory.

Feature-enabled library regression (`sms-rustfs,sled,rocksdb,evmap`) passed
1016 tests, with one existing ignored ProjectFS live-backend case. The separate
Objects RustFS container test ran explicitly and passed without skipping.
HTTP-boundary tests verify one-time provisioning, existing-bucket reuse and
creation permission. Final `make test` succeeded: WasmEdge 976 library tests,
Wasmi 988, both integration suites, Web Admin 235 and Console 52 passed.
External AI tests retain their existing credential gates and unrelated ignored
E2E tests remain ignored. No tests or compiler warnings were suppressed.

The formal report contains 216 distinct cases: all 186 inherited cases and
30 new/modified cases passed. Both inherited fixed issues were revalidated.
Coverage percentages were not collected. The mixed `make` evidence wrapper
rejected its missing Go-result marker despite the underlying command exiting
zero; the formal report uses separate valid Rust and frontend execution records.

The resource audit measured two of 37 candidates, excluded one non-allocating
trait declaration and left 34 unstarted when its time budget ended. The fixed
16-byte range retained capacity 16 for both 256-byte and 4096-byte objects.
This is not a completed allocation audit. Full native cache/RSS load
characterization and physical power-loss testing are not claimed.

See [metadata design](metadata-storage-cache-design-en.md) and
[content adapter](content-storage-en.md).
