# Unified Metadata Storage and Bounded Cache Design

Status: approved core storage implementation and functional regression complete; load characterization remains separate. The approved scope includes everything before Moka and does not require legacy-code compatibility.
KV atomic batches, bounded pagination and backend cache parameter wiring are complete; ProjectFS content access now uses OpenDAL.
Objects now has one runtime-owned store shared by gRPC, HTTP Gateway and Web Admin; duplicate listener-side construction has been removed.
The SMS-wide database read-cache budget is now wired; see [cache allocation](sms-cache-budget-en.md).
ProjectFS query indexes, atomic publication, durability barriers after unknown outcomes, streaming GC and first-activation protection are implemented. Earlier full `make test` and isolated backend acceptance passed; see the [indexed implementation and remaining validation limits](project-filesystem-indexes-en.md).
Objects OpenDAL content, KV metadata, domain recovery and bounded lists are implemented. Full `make test` and isolated RustFS acceptance passed; see [Objects implementation](objects-storage-en.md). Controlled RocksDB native cache/RSS concurrent-load measurements passed; see [cleanup results and limits](storage-backend-cleanup-en.md).
Target entries below do not imply full implementation; see [shared content storage](content-storage-en.md) for current content-layer boundaries.

[中文版本](./metadata-storage-cache-design-zh.md)

## 1. Decision Summary

1. Consolidate Objects and ProjectFS business metadata into the same persistent KV instance injected by SMS, using separate namespaces and repositories. Do not merge domain models or content buckets.
2. Retain the KV direction without adding SQLite, Redis, or a separate metadata service. The subsequent authorized [backend cleanup](storage-backend-cleanup-en.md) removes Sled/evmap and standardizes RocksDB, without automatically migrating or deleting old data.
3. Add an explicit KV capability for atomic mixed put/delete batches with durability acknowledgement, plus bounded ordered prefix pagination. Existing loop-based batches cannot implement this protocol.
4. Replace whole-Project tree loading with node point lookups, directory-entry indexes, and directory pagination on foreground ProjectFS paths.
5. Use database page/block caching first. Application-level Moka caching is a separate, measurement-driven optimization, not a correctness or durability prerequisite.
6. Keep file content separate. Migrate content clients to OpenDAL independently, not as an inseparable part of the metadata format cutover.
7. Support only one SMS writer in the first version and retain domain coordination. Database failures must not fall back to successful in-memory writes; multiple SMS writers must not share a local database.
8. Retain only two long-term persistence responsibilities: metadata KV and file-content access. Active connections, write handles, and scheduling state are not a third database and must not be evicted as ordinary LRU entries.
9. Access paths and authorities are consolidated before removing redundant backends. RocksDB is now the persistent default; Memory remains explicit and volatile.

## 2. Current Implementation and Target

| Area | Current implementation | Target |
| --- | --- | --- |
| Objects base metadata | One authoritative KV record, updated-time and pending indexes; no sidecar fallback | Preserve versioned layouts and durable commits |
| Object consumers | Atomic relationship/task-index writes, shared lifecycle lock and recovery barrier | Keep the independent model and conservative reference protection |
| Objects instances | One runtime-created store is injected into all three transports | Retain this ownership when composing KV metadata and OpenDAL content |
| ProjectFS metadata | Atomic node/child/stats/content_ref updates, independent layout marker and empty-content activation checks; failure injection and ProjectFS-specific RocksDB abrupt-exit tests passed | Physical power-loss checks remain unverified |
| ProjectFS lookup/listing | Point lookups per path component, bounded child pages, paged startup/cold-move validation | Verify capacity bounds without removing node quotas |
| Persistent-backend memory management | RocksDB cache parameters and the shared SMS admin/event read-cache budget are wired | Controlled native cache, write-buffer and RSS measurements passed; no whole-service RSS hard limit |
| Content storage | Objects and ProjectFS share OpenDAL; AWS only provisions Objects buckets | Keep data and lifecycles separate |

Keep the current default ProjectFS limit of 4096 nodes per Project. On-demand queries do not automatically remove product quotas.

Evidence: [KV implementation](../src/storage/kv.rs), [local Objects implementation](../src/sms/blob_store.rs), [RustFS Objects implementation](../src/sms/blob_store_rustfs.rs), [consumer relationships](../src/sms/object_consumers.rs), [ProjectFS repository](../src/sms/project_fs/repository.rs), and [ProjectFS service](../src/sms/project_fs/service.rs).

## 3. Architecture and Code Boundaries

```text
HTTP / RPC / MCP / Wasm
          |
Existing Objects service / ProjectFileSystem
          |
ObjectMetadataRepository / ObjectConsumerRepository / ProjectFsRepository
          |
One Arc<dyn KvStore>: atomic updates, durable commits, bounded queries
          |
RocksDB: persistent data + managed block cache

File bytes: content adapter -> LocalFS / RustFS
            OpenDAL unifies access, preserving separate namespaces
```

- Reuse dependency injection; do not open a database per handler, Project, or repository.
- Keep the public business contract of `BlobStore`; compose a metadata repository and content adapter in its implementation. Retain/release, pinning, and classification do not belong in OpenDAL.
- Keep paths, authorization, FDs, buffers, close, and versions in `ProjectFileSystem`. Repositories handle records and indexes.
- Split oversized KV implementations under `src/storage/` according to existing module conventions. Do not create a `UnifiedMetadataManager` containing every domain's logic.
- File bytes, unclosed write buffers, and runtime sessions are not metadata-cache entries.

### 3.1 What to Consolidate and What to Retain

The target is "two persistence interfaces plus separate bounded runtime state," not another service layer orchestrating every read and write.

| Boundary | Consolidation | Responsibilities retained |
| --- | --- | --- |
| Metadata | KV is the sole business-metadata authority; remove online sidecar read/write branches | Domain repositories, indexes, validation, and authorization |
| File content | Objects / ProjectFS share a small content-adapter implementation and OpenDAL configuration builder | Separate buckets, keys, lifecycles, and necessary local durability guarantees |
| Memory | Database caching only initially; no new Moka, Redis, cache persistence, or generic cache manager | Active connections, FDs, write buffers, and necessary scheduling state, each with count/byte budgets |
| Initialization | Create/inject instances at the existing runtime composition entry point and reuse clients | Existing component responsibilities without Service -> Manager -> Engine forwarding layers |
| Backends | One verified production metadata-engine configuration per instance, not parallel authoritative paths | Existing-deployment compatibility; assess and migrate separately before removing obsolete implementations |

Keep a thin content-adapter boundary for error conversion, Range, and reliable writes. Do not expose OpenDAL `Operator` to handlers or reimplement its generic features. Remove old client code/dependencies only after every caller migrates and initialization/durability contracts are verified. Management operations such as bucket creation cannot be assumed to migrate with object CRUD.

Runtime already separates shared `metadata_kv` from `index_kv`, which contains authoritative execution indexes. "One KV" here means Objects and ProjectFS join the existing business-metadata domain, not forcibly merging those physical databases now. Both instances consume the same process memory budget and must not each receive its entire allocation. Do not claim cross-instance atomicity. Decide any index-database consolidation from write interference, retention, and recovery requirements, not solely from instance count.

Reference: [existing runtime composition](../src/sms/runtime.rs).

## 4. Data Models and Indexes

The following keys describe a logical layout; new indexes need a layout-version identifier. Preserve existing node keys and stable IDs. Indexes are rebuildable but must remain consistent during online reads and writes.

| Key / record | Value / purpose |
| --- | --- |
| `object:meta:<object_id>` | Object metadata: schema version, content location, size, type, classification, timestamps, retention ref_count, pinned, revision, and internal lifecycle state |
| `object:by_updated:<sort_time>:<object_id>` | Object ID; fixed-width sortable time encoding, with ID as a stable tie-breaker |
| Existing `object_consumer:*` | Preserve consumer identities/history; update necessary active indexes atomically with relationship records |
| `project:fs:node:<project_id>:<node_id>` | Existing Node, preserving parent/name, revision, content_key, content_revision, and last_commit_id |
| `project:fs:child:<project_id>:<parent_id>:<name>` | Node ID; supports name lookup, uniqueness checks, and name-ordered pagination |
| `project:fs:content_ref:<project_id>:<content_id>` | Currently referencing Node ID; enables GC point checks, excluding older versions held by active read FDs |
| `project:fs:stats:<project_id>` | node_count for quotas and quick empty-Project checks; update atomically with creation/deletion |
| `project:fs:layout` / `object:layout` | Independent `distributed-write-v1` / `kv-v1` markers; both require empty metadata and content on first activation |

- Keep current ASCII node-name validation. Centralize key encoding and use a fixed encoding of the existing empty parent for root children. Do not add Unicode, links, or full POSIX support prematurely.
- Object retention ref_count and active consumer count are distinct. Deletion must check both and pinned state.
- ProjectFS content is not a Spear Object. Do not add Object consumers or share Object reference counts.
- Initially add only the Object update-time index that is actually needed. Do not prebuild every filter combination or full-text indexes.
- Filters/substring searches not covered by indexes may stream through metadata with bounded memory, but still require O(N) work. Preserve existing offset and exact total_count semantics; never report page size as the total or claim every filtered query costs O(page).
- If list latency exceeds its target, design the relevant index or external cursor contract separately. Bounded database scanning does not require an HTTP API change in this work.

## 5. Minimal KV Capabilities and Durable Commits

Add only two necessary capabilities, not a generic query language or transaction framework:

1. `scan_prefix_page(prefix, after_key, limit, direction)`: stable lexical ordering, an exclusive cursor, prefix boundaries, backend-side limits, and an indication of another page. Stop before materializing all results; loading everything and slicing is not allowed.
2. `apply_atomic(mutations)`: a bounded mixed put/delete batch, atomically visible with its durability barrier completed before success. Use native WriteBatch with synchronous WAL in RocksDB. Verify concrete APIs against the pinned versions.

Keep the existing semantics of `batch_put/batch_delete` without silently upgrading their promises. New capabilities default to an explicit unsupported error. The factory validates capabilities at startup rather than falling back to loop-based writes. Memory can simulate an atomic batch under one write lock for tests/development, but remains explicitly volatile.

An atomic batch is not CAS. Uniqueness, version checks, and read-modify-write depend on consistent domain locks within one SMS. Every entry point and maintenance task in that domain must obey them. Database durability is not a transaction across databases or object storage.

A failed database write, I/O timeout, or lost acknowledgement can have an unknown outcome. Do not blindly replay append, retain, or release. Put the metadata instance into recovery protection: pause normal metadata requests and GC, clear optional application caches, and complete a durability barrier plus authoritative rereads before resuming. If recovery cannot establish the result, remain unavailable rather than serving cached success.

## 6. On-Demand ProjectFS Operations

| Operation | Access and updates |
| --- | --- |
| `stat/open` | Walk child then node lookups from the virtual root; approximately O(depth) point reads |
| `list` | Resolve the parent, scan at most page+1 child entries, then fetch nodes for that page |
| `mkdir/create close` | Check parent/name/quota; atomically write node, child, and stats, plus content_ref for files |
| replace/append close | Keep full-version upload first; reauthorize and compare versions under the lock, then atomically switch node and content_ref |
| rename/move | Check the target name and ancestor chain; atomically remove old child, write new child, and update node without rewriting descendant paths |
| delete file/empty directory | Check at most one direct child for directory emptiness; atomically remove node, child, and content reference and update stats |

Moving a directory must also validate the resulting depth and path length of its descendants, not just the moved node. The implementation pages through Project nodes under the Project lock and validates bounded ancestor chains using the proposed replacement node. It retains one page instead of a whole tree and does not maintain a subtree-height cache. This cold operation costs O(N × depth), bounded by the configured node/depth quotas; it is not an indexed subtree-only scan. Cancellation before publication leaves metadata unchanged. A tighter per-operation time/work budget remains future work.

Preserve root behavior, empty-directory-only deletion, non-overwriting moves, version conflicts, immediate authorization checks, close retries, and no commit on abnormal exit. Migrate every hot-path `repo.load()`, including subsequent read-FD checks. Optimizing only list is insufficient.

## 7. Memory and Cache Strategy

### 7.1 First Phase: Database Cache

The database is authoritative. Hot pages/blocks remain in memory automatically; cold data is loaded on demand. Do not prewarm all records at startup. A restart requires normal database recovery, not application-cache restoration.

Wire the following budget concepts into the existing database configuration instead of adding another metadata-backend selector:

| Setting | Example starting point | Meaning |
| --- | --- | --- |
| Database read cache | 64 MiB | RocksDB block cache, actually wired to the engine |
| Database write buffers | 32 MiB | Separate RocksDB budget; explicitly document backends without equivalent controls rather than inventing a universal hard limit |
| Query page maximum | 128 entries | Matches the existing directory API maximum; separately bound the decoded size of one value |
| Concurrent cold-query maximum | 16 | Bounds temporary pages and background work; reuse execution mechanisms, not a connection pool masquerading as a cache |
| Application cache | 0 MiB | Initially disabled; enable only with evidence, for example at 16 MiB |

The read-cache budget is implemented as `database.max_cache_size_mb`, default 64 MiB shared across admin/event databases; see [allocation rules and limitations](sms-cache-budget-en.md). Objects now has fixed 128-entry pages, 8 KiB records and 16 concurrent content/list queries; these are not new TOML fields. Other entries remain benchmarking starting points, not performance promises. Avoid two settings controlling one budget. Invalid/unsupported settings must not be silently ignored.

Account for read cache, memtables/write buffers, indexes/filters, background compaction, query pages, serialization, application cache, ProjectFS write buffers, other runtime state, and OS page cache. A 64 MiB cache does not imply 64 MiB RSS. Leave headroom and size budgets using container limits, backpressure, and measurements.

### 7.2 Second Phase: Optional Application Cache

Add Moka only if deserialization/repeated path resolution remains a meaningful CPU cost after database-cache hits:

- Cache immutable individual Nodes, Object records, and child lookups, using `Arc` to avoid copying large values. Initially do not cache directory pages, complete paths, authorization results, or entire trees.
- Set one total byte budget or explicitly summed sub-budgets. Weigh keys, strings, collections, and object overhead. Both estimated weight and Moka eviction are approximate, not a strict process-memory guarantee.
- Start empty and evict by capacity. Do not cache errors or authorization denials; omit negative caching initially. TTL/TTI reclaim entries but do not provide consistency.
- Use the same domain coordination for cache reads, miss loading/filling, and writes. A writer completes invalidation of all affected cache keys under the lock before attempting the database batch, and does not proactively cache its result. Readers cannot read or fill stale data between invalidation and commit.
- If invalidation is cancelled, the database write has not started. Once a native database write starts, its execution task owns the lock until outcome handling finishes, even if the client cancels. Unknown outcomes enter recovery protection.
- ProjectFS uses existing per-Project coordination; Objects reuses and completes existing lifecycle locking. Cover every retain/release, pin, consumer update, and delete entry point, not just HTTP DELETE.
- Coalesce concurrent misses through this coordination or the cache library's per-key initialization. Do not introduce another unbounded singleflight/lock map. Retain safe lock-record cleanup.

Mutation decisions involving permissions, pinning, references, and version conflicts read authoritative database state, not expirable cache entries. Multi-SMS invalidation and distributed write coordination are outside the first version.

### 7.3 Memory Boundaries for Overall SMS Scalability

Bounding metadata caching does not bound all SMS memory. Further work must distinguish durable data, rebuildable read models, and active state that cannot be arbitrarily discarded:

| Current path | Verified behavior | Target and constraints |
| --- | --- | --- |
| TaskRegistry | Loads all task snapshots at startup and retains a Task HashMap and endpoint index | Later load static details from KV on demand, retaining necessary active routing state; misses must fall back correctly, not make tasks "disappear" through a direct LRU substitution |
| Event replay | `scan_prefix` loads the whole stream before sorting and truncating to limit | Read bounded pages from after_seq using sortable sequence indexes; verify/migrate old key encoding instead of assuming lexical and numeric order match |
| Projects / artifacts / Task lists | Some scan paths return complete Vec results | Replace with bounded scans individually; APIs without pagination need separately designed compatible paging/streaming responses, not paged queries accumulated into an all-data response |
| ProjectFS buffers / FDs | Already has per-file/global buffer and handle limits | Preserve quotas; database caching must not duplicate accounting or remove existing protection |
| Session / Trigger read models | Already have per-task and global count limits | Preserve retention policies and check individual record sizes; count limits are not byte limits |
| Gateway output | Uses unbounded channels on some paths | Later bound frame size, per-client queued bytes, and total connections; define slow-client backpressure/disconnection without silently dropping reliable protocol frames |

This is a follow-up checklist for overall SMS scalability. Approval of metadata design does not authorize simultaneous protocol or scheduling changes.

Use the following approximate planning model:

```text
Memory demand =
  cache/write-buffer/index overhead across all database instances
  + optional application cache
  + decoding/query temporaries for bounded concurrent requests
  + active connections and queues
  + active FDs / write buffers / scheduling state
  + maintenance and runtime headroom
```

Query temporaries are bounded by concurrency times page size times maximum record size. Queues need both count and byte limits. Controlled application memory should not grow linearly with historical record count, but database indexes, maintenance, and OS memory still require measurement; constant RSS is not promised. When the active working set exceeds one instance's budget, use admission limits, queuing, or explicit rejection rather than evicting active write handles.

Scale in three steps: more history uses disk indexes and bounded queries; more concurrency uses backpressure, budgets, and instance capacity; multiple SMS writers require shared transactional storage or explicit partition ownership. OpenDAL and repository abstractions do not turn local KV into a distributed database. The third step requires revisiting conditional updates and coordination semantics.

References: [TaskRegistry](../src/sms/tasks/registry.rs), [task snapshots](../src/sms/task_repository.rs), [event retirement](event-transport-retirement-en.md), [ProjectFS handle budgets](../src/sms/project_fs/handles.rs), [Session/Trigger limits](../src/sms/session_trigger_store.rs), and [Gateway output](../src/sms/gateway.rs).

## 8. Content and Metadata Commit Boundaries

### 8.1 Objects

Add an internal `uploading -> ready -> deleting` lifecycle to Object records, not a new user-facing feature. It handles the lack of atomic commits across the database and content storage.

1. Persist uploading before transfer, with a stable ID, target content key, and necessary metadata. Ordinary lists and new references must not expose/accept it.
2. Write and confirm durable content, then atomically publish ready and the update-time index. Return success only after ready is durably committed.
3. Under lifecycle coordination, deletion checks ready, pinned, retention, and active consumers; durably mark deleting, delete content, then remove metadata/indexes. Deleting accepts no new consumers, retain, or pin.
4. Interrupted uploads/deletions retain recoverable state; background deletion is idempotent. Never delete an active upload based only on age/timeout. Check current operation ownership; after restart, reconcile durable records with actual content.
5. A successful upload followed by failed metadata publication is not user-visible success. Recovery follows authoritative state, not an old sidecar suggesting ready. Public retries do not automatically deduplicate creation; preserve the existing API contract.
6. ref_count describes retention and consumers describe business dependencies. Shared lifecycle coordination rejects references to uploading/deleting objects. Missing dependencies retain the existing blocked-Task contract and are not treated as ready. New references persist before task snapshots. Released records still protect objects referenced by their snapshots; rollback cleanup first syncs and checks that the snapshot is absent. Failures/cancellation can over-protect. This is not a cross-module transaction.

### 8.2 ProjectFS

Keep existing handles, upload-before-publication, and last_commit_id; do not add another upload state machine. Switch node and current content_ref atomically. HandleRegistry still protects active read versions, in-flight uploads, and uncertain commits. Missing content_ref alone does not authorize deleting old content.

Maintenance pages through content, checks current content_ref per batch, and verifies active-handle protection under the same Project coordination before deletion. Upload-protection registration, final publication, and GC ordering must cover upload/collection races. Stop cleanup on unreadable KV, unknown state, or incomplete indexes. Do not collect all content keys or live references in an unbounded Vec/HashSet.

Online paths maintain invariants through atomic indexes. Startup and integrity checks validate pages and bounded ancestor chains; corruption makes the affected Project/instance unavailable and disables GC. A scan may visit all data, but must not hold it all simultaneously. Do not serve an unvalidated new layout.

## 9. Layout Activation and Data Protection

The approved implementation does not retain legacy-code compatibility. Do not add online dual writes, sidecar fallback, lazy imports, or a mandatory legacy importer.

1. Initialize the versioned metadata layout only for a verified empty domain namespace. Unrelated repositories in the shared KV must remain untouched.
2. When legacy nodes/sidecars, unknown layout versions, or incomplete indexes are detected, refuse the affected domain's startup and disable its GC. Report the condition clearly; never interpret unreadable metadata as unpinned or unreferenced.
3. Validate a supported layout using bounded pages, node/index consistency checks and ancestor chains before serving it. Persist the activation marker only after successful initialization. An interrupted initialization must not expose partial indexes.
4. Existing KV data, content objects and buckets must not be cleared, overwritten, or silently adopted. Use a new empty namespace for a fresh deployment. Reusing existing data requires a separately authorized offline migration and validation procedure; implementing that tool is outside this delivery.
5. Before a deployment switch, stop the old writer, drain/cancel handles and uploads, pause GC, and retain matching metadata/content backups. Mixed old/new binaries are unsupported.
6. After activation, KV is the only metadata authority. New uploads create no sidecars. Restarting an old binary after new-format writes is not rollback; restoring a matched snapshot requires explicit operational approval and acknowledgement of any lost writes.

Keep HTTP/RPC/MCP/Wasm behavior and domain isolation. Content client replacement alone must preserve existing bucket/key meanings; it does not authorize a destructive reset. Both ProjectFS and Objects require empty metadata and content namespaces before first activation, followed by paged layout/index validation. Old sidecars are not imported automatically.

## 10. Implementation Order and Scope

| Phase | Deliverable | Completion condition |
| --- | --- | --- |
| M1: KV foundation | Atomic mixed batches, durable commits, bounded scans, backend cache settings/capability checks | Contract tests for Memory/RocksDB; explicit rejection of unsupported backends |
| M2: ProjectFS | Persistent directory indexes, on-demand reads, atomic mutations, bounded startup checks and GC | Remove whole-tree loading from every hot path while preserving authorization/version/FD semantics |
| M3: Objects | Metadata repository, list index, upload/delete recovery, consistent lifecycle coordination | Sidecars leave authoritative paths without weakening pin/ref_count/consumer safety |
| M4: Layout delivery | Empty-namespace initialization, validation, activation, legacy-layout rejection, runtime metrics | Incomplete/unsupported layouts cannot serve traffic or run GC; existing data remains untouched |
| M5: Measured optimization | Decide from benchmarks whether Moka is needed | Implement only with measured benefit and cache-race/capacity acceptance |
| Independent: OpenDAL | Replace content clients while retaining bucket/key, Range, and durability semantics | Separate acceptance/release without changing the metadata protocol |
| Follow-up: SMS memory governance | On-demand Tasks, event/list pagination, output-queue backpressure | Preserve domain API/routing semantics and show that growing history does not require full residency |

M1-M3 may be developed incrementally, but production paths depending on the new layout must wait for M4. Cache configuration alone does not complete metadata unification.

Prioritize one content adapter, one business-metadata authority, on-demand queries, and a total memory budget. Optional Moka, an all-SMS redesign and legacy import tooling are not prerequisites. Remove replaced drivers instead of leaving sidecars/in-memory mirrors as competing authorities.

Non-goals: replacing all SMS data models, a generic ORM/query framework, a separate cache server, distributed caching, multiple SMS writers, automatic KV engine migration, content deduplication, unlimited file counts, or changes to the close/append ABI.

## 11. Acceptance and Observability

- Atomicity: inject failures during node/child/stats/content_ref changes; reopening exposes a complete old or new state. A failed durability barrier or unknown outcome is not treated as rollback.
- Durability: recover every acknowledged commit after killing the process, without recovering unclosed buffers. Distinguish process-exit tests from actual power-loss guarantees.
- Queries: at fixed depth, stat reads must not grow linearly with Project node count. List reads one index page plus its nodes without full deserialization. Test large directories, cursor boundaries, duplicate names, and reverse ordering.
- Mutations: preserve same-name races, directory-cycle prevention, descendant depth/path limits after moves, same-version closes, cancellation/commit races, old FDs after deletion, Project deletion, and authorization revocation.
- Object safety: lost upload acknowledgements, deleting races with new consumers/pin/retain, repeated cleanup, reference protection, and fail-closed handling of corrupt KV metadata.
- Cache: racing fills/writes, failed writes, cancellation, disabled caching, capacity eviction, cold restarts, and avoiding large-object copies. Eviction never loses durable data.
- Memory: load datasets much larger than the cache. Test configuration may increase node quotas without changing production defaults. Measure steady/peak concurrent RSS, temporary pages, active buffers, database cache/write buffers, and estimated application-cache weight separately.
- Layout: reject legacy LocalFS/RustFS metadata without mutation; test missing fields/content, interrupted initialization, refusal to start before activation, bounded validation, and explicit rollback boundaries.
- Metrics: database read/commit latency, actual page/block-cache hits, scanned rows, atomic-batch errors/unknown outcomes, recovery-protection state, GC backlog, and layout validation state. If Moka is enabled, add hits/misses/evictions/estimated weight. Avoid unbounded Object/Project ID label cardinality.

Acceptance reports distinguish in-memory fakes, real RocksDB, LocalFS, and real RustFS. Mark unexecuted backends as unverified. Keep existing tests enabled; replace assumptions about whole-tree loading with assertions for the same invariants, not removed validation.

## 12. Related Designs

- [Current ProjectFS design](./project-filesystem-design-en.md)
- [ProjectFS transport contract](./project-filesystem-api-en.md)
- [Object safe deletion](./object-safe-deletion-design-en.md)
- [KV abstraction](./kv-abstraction-en.md)
- [RocksDB support](./rocksdb-support-en.md)

Update these documents as each implementation package lands. Record implementation and acceptance separately; functional success does not establish native cache/RSS or power-loss guarantees.
