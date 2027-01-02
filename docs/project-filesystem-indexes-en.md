# Indexed ProjectFS Metadata

[中文](project-filesystem-indexes-zh.md)

## Layout

ProjectFS uses the existing shared business KV, not a separate database or an
application metadata cache. `project:fs:layout = distributed-write-v1` activates its namespace.
Nodes, directory entries, node counts and current content references are published
in one bounded atomic batch. Settings use the same publication mechanism.

- `project:fs:node:<project>:<id>`: authoritative JSON node, maximum 8 KiB.
- `project:fs:child:<project>:<parent>:<name>`: node ID, ordered by validated name.
- `project:fs:stats:<project>`: JSON node count; absent for an empty project.
- `project:fs:content_ref:<project>:<content>`: current node ID.

The old `indexed-v1` marker is rejected without modifying metadata or content.
There is no automatic migration or compatibility branch.
The default 4096-node quota remains. No old node, setting or index namespace is
automatically adopted. Without a marker, both the ProjectFS metadata namespace and
content namespace must be empty before initialization. Content preflight uses the
lazy lister and rejects at the first non-directory entry without writing the marker
or deleting files. An activated layout can reopen with existing content, including
unreferenced versions for normal GC. Unknown layouts and inconsistent indexes reject service startup,
so maintenance cannot start on partially initialized data. Other repositories and
Objects content are not modified. Existing deployments need an explicitly
authorized offline migration or a fresh namespace; this change supplies neither an
online compatibility branch nor a data-erasure operation.

## Queries And Memory

Path resolution reads one directory index and one node per component. File reads
check the current node by ID while retaining the handle's original content version.
Directory listing reads at most `limit + 1` children; the existing default 64 and
maximum 128 entries and exclusive name cursor remain unchanged.
Domain coordination now discovers and revalidates the path before its final lookup;
these remain point reads, independent of unrelated Project nodes.

Startup validates the namespace in 128-entry pages, checking both index directions,
ancestry, counts and content references. Directory moves validate only their guarded
subtree using bounded child pages. This cold operation is O(subtree nodes × depth),
not a constant-time operation. It does not rewrite descendant nodes.

GC streams OpenDAL entries without collecting all project IDs, content keys or live
nodes. For each candidate it takes membership and a content-ID guard and checks
the content-reference index, durable session pins and bounded active handles.
It persists `DELETING` before releasing guards for remote DELETE; late uploads are
reclaimed by later inventory, and claimed IDs cannot accept new pins/publication.
Session expiry removes pins only through an atomic terminal transition.
Write buffers live only in Spearlet, not SMS, and are not evicted as cache entries. See the
[P2 foundation](project-filesystem-distributed-write-en.md#20-p2-session-and-gc-foundations)
for session indexes, restart validation, quotas and remaining protocol work.

## Publication And Recovery

Only one SMS writer is supported. The domain locks cover validation and publication;
owned guards move into a task that finishes the native atomic operation even when
the awaiting request is cancelled. This is not a cross-store transaction or CAS.
The Project mutex has been replaced by per-resource guards and operation-specific
batches; see [P1 coordination](project-filesystem-distributed-write-en.md#19-p1-domain-coordination).

An unknown acknowledgement requires a successful KV durability barrier before later
metadata access or publication. Failure keeps the repository unavailable and stops
GC. CommitWrite returns its saved historical session result on retry, so it does not append twice. Content is
uploaded before metadata publication; unsuccessful uploads are never published.
Unreferenced content can be reclaimed after metadata is confirmed.

RocksDB uses atomic WriteBatch with synchronous WAL. Memory publishes batches under one lock but remains volatile. Sled/evmap are removed.

> Current storage supports RocksDB (persistent) and Memory (volatile). References here to Sled/evmap, the old factory and legacy environment variables are historical, not executable configuration. See [backend consolidation](storage-backend-cleanup-en.md) for current commands, data protection and validation limits.

## Historical Validation Notes

The focused Rust suite passed 93 tests. The formal functional report contains 184
distinct inherited/current cases, with 22 added or modified this round, all passing.
Tests preserve path/type/cycle/depth, binary append, restart, authorization, handle
and GC contracts, and add cancellation-safe publication, cancelled-close retry,
legacy-layout refusal, atomic rejection and reverse-index corruption checks.
An additional startup-safety regression then exposed activation with empty metadata
but existing content. The initial run had 62 passes and one failure; after adding
content preflight, all 63 selected Rust tests passed. Its formal functional report
contains 186 distinct passing cases, including two new activation tests. This
follow-up does not supersede the larger affected-suite count above.
Isolated live-backend acceptance for the corrected startup version also preserved
pre-consolidation notes that mentioned Sled and evmap. Those names are historical
only and do not describe the current backend set.
The temporary container and bucket were isolated from the existing deployment.
Full `make test` completed with exit code 0: WasmEdge passed 965 library tests,
Wasmi passed 977, both engines completed their integration suites, Web Admin passed
235 tests and Console passed 52. No compiler warning/error diagnostics appeared.
Existing externally gated AI tests reported missing configuration/credentials, and
the ordinary testcontainers E2E remained ignored; these are not live-service
acceptance results. No tests were disabled for this change. The pre-correction full
test run was deliberately stopped during compilation and is not a passing run.

For a four-entry directory page, datasets of 16/512 nodes both returned capacity 8;
listing read five nodes and stat read one, with no whole-metadata scans. Memory KV
range capacity stayed at 4 for datasets of 64/4096. These measure returned capacity,
not temporary peak allocation.

Earlier allocation notes referenced a separate Sled startup measurement. That
measurement is retained only as migration history and does not describe the
current RocksDB + Memory backend surface.

The final allocation audit has 13 candidates: two measured, one scalar-only
non-applicable item and ten pending when the recorded budget ended. Functional
report publication does not certify that audit as complete. ProjectFS's untracked
source is not fully represented by the tool's automatic candidate list.

See the [repository](../src/sms/project_fs/repository.rs),
[layout validator](../src/sms/project_fs/repository/layout.rs),
[publication](../src/sms/project_fs/repository/publication.rs) and
[overall migration design](metadata-storage-cache-design-en.md).

## Current Ownership And Verification

The preceding measurements remain migration history. B5-B7 do not change the RocksDB key schema or introduce another metadata authority. Repository queries, namespace mutations, sessions and protections share [publication](../src/sms/project_fs/repository/publication.rs) and its recovery barrier; native KV access is confined there. Atomic WriteBatch is not compare-and-swap: domain guards and guarded rereads still establish publication preconditions.

[Architecture checks](../tests/common/project_fs_layers.rs) enforce this ownership. The current [B7 ledger](project-filesystem-acceptance-2027-01-02-en.md) records full regression, real restart acceptance and measured coverage separately; those results neither erase the historical allocation audit above nor certify tombstone compaction, which remains unimplemented.
