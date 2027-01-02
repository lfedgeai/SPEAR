# ProjectFS Distributed Write Redesign: RocksDB

Status: Durable controls, Web Admin direct uploads and the shared Spearlet runtime are wired. Legacy SMS byte-write transports and buffers are removed. Configuration/layout cleanup, responsibility layering and B7 local acceptance are complete. Sections 15-24 retain stage-specific results; final layout details follow in section 25, and current verification boundaries in section 46.

[中文](project-filesystem-distributed-write-zh.md) | [Current design](project-filesystem-design-en.md) | [Current API](project-filesystem-api-en.md)

## 1. Decisions

- **Spearlets own bounded write buffers and upload directly to shared S3/RustFS. SMS authorizes, coordinates metadata, and confirms publication.**
- **One SMS process exclusively owns RocksDB.** Keep synchronous WriteBatch; do not introduce TransactionDB, another database, distributed locks, or Raft in this phase.
- Correctness comes from every ProjectFS metadata writer using the same fine-grained coordinator, with validation and atomic publication under the same guards. In-process guards are not cross-SMS CAS.
- File content conflicts use content versions; creation conflicts use directory names; structural changes coordinate the relevant ancestry and subtree. Ordinary operations do not serialize on a Project mutex.
- No compatibility with old write RPCs, metadata layouts, or configuration. Switch clients and SMS together; do not retain dual writes, the old SMS buffer channel, or online migration.
- Use one production direct-upload protocol. Multi-host deployment requires shared object storage. LocalFS remains a storage unit-test backend, not a transparent distributed deployment fallback.

**Not promised:** multi-SMS metadata availability, automatic same-file merge, POSIX append, unlimited files, disk spill, or crash recovery of buffers not yet uploaded. When SMS is unavailable, clients cannot open new sessions or commit. An already authorized upload may finish, but this is not a successful file save.

## 2. Baseline Boundaries

| Current implementation | Change |
| --- | --- |
| [task_files.rs](../src/spearlet/task_files.rs) sends bytes to SMS on every write | The RPC client carries control operations; bytes remain on the Spearlet |
| [io.rs](../src/sms/project_fs/reads.rs) takes a Project mutex in open/read/write, sometimes across content reads | Move networking and content I/O outside metadata critical sections |
| [commit.rs](../src/sms/project_fs/reads.rs) checks the entire node revision | Content publication checks content_revision and preserves the latest name and parent |
| Generic save in [publication.rs](../src/sms/project_fs/repository/publication.rs) rewrites nodes, names, references, and counts | Build minimal operation-specific WriteBatch mutations; replacement does not change names or node counts |
| The uncertain mutex in [repository.rs](../src/sms/project_fs/repository.rs) spans batch writes | Permit healthy operations concurrently; use an exclusive barrier only for uncertain-outcome recovery |
| [handles.rs](../src/sms/project_fs/handles.rs) and [lifecycle.rs](../src/sms/project_fs/maintenance.rs) protect uploads through SMS memory handles | Persist write sessions; keep read handles on SMS; protect uploads durably for GC |
| [MCP files](../src/spearlet/mcp/builtin/files.rs) creates a client per tool call | Buffers belong to a shared Spearlet runtime, not a temporary client |
| [Task deletion](../src/sms/tasks/lifecycle/request.rs) and ProjectFS may both hold membership read guards | Membership fences Project deletion only; add Task-scoped authorization guards for deletion versus publication |

The [RocksDB implementation](../src/storage/kv/rocksdb.rs) already uses atomic batches with `WriteOptions::set_sync(true)`. This is a suitable durability foundation, but an unconditional WriteBatch does not protect read-before-write business preconditions.

## 3. Target Architecture

```text
MCP / Wasm                         Web Admin
    |                                  |
Spearlet ProjectFilesRuntime       browser upload coordinator
    | local buffer                     | File / Blob
    +------------ direct PUT ----------+------> S3 / RustFS
    |                                  |
    +------------ control API ---------+
                       |
                SMS ProjectFsService
         authorization / sessions / publication / GC
                       |
          MetadataRepository + MutationCoordinator
                       |
              shared business RocksDB
```

Reads continue through SMS range reads and pinned read handles in this phase; do not simultaneously build a distributed direct-read protocol. Append initializes from a protected base version, then extends the full logical file locally on the Spearlet.

Object-store administrative credentials stay on SMS. Spearlets and browsers receive only short-lived, object-scoped upload capabilities. Guests and models cannot choose storage keys, Task identities, or upload endpoints.

## 4. Metadata and Concurrency Semantics

Keep stable node IDs, parent IDs, and per-name indexes; do not store the entire tree or full paths. Illustrative keys:

```text
project:fs:v2:node:<project>:<node>
project:fs:v2:child:<project>:<parent>:<name>
project:fs:v2:content_ref:<project>:<content>
project:fs:v2:stats:<project>
project:fs:v2:policy:<project>
project:fs:v2:write:<project>:<write_id>
project:fs:v2:write_expiry:<expiry>:<project>:<write_id>
project:fs:v2:write_owner:<project>:<owner>:<write_id>
project:fs:v2:content_state:<project>:<content>
project:fs:v2:content_pin:<project>:<content>:<write_id>
```

Indexes and authoritative records change in the same batch. The owner index supports AbortOwner; the expiry index supports bounded cleanup without scanning all sessions. The content_pin reverse index finds upload/append protection by content without scanning all write sessions during GC; renewal/termination coordinates under the relevant Content guards. Add indexes only for these concrete queries.

| Record | Main fields and constraints |
| --- | --- |
| Node | id, parent_id, name, kind, revision; files additionally have content_revision, content_id, size, content_type |
| Policy | agent_writable, write_epoch; policy changes advance the epoch, so reauthorization cannot revive old Task sessions; administrators are not restricted by Agent read-only policy |
| WriteSession | write_id, project, trusted principal/owner, mode, target identity, base_content_revision, base content reference, write_epoch, state, deadlines, frozen size/checksum, commit result |
| ContentState | Content identity and ACTIVE/DELETING; persistent sessions express upload and append-base protection, while content_ref expresses current references |

Use write_id as the idempotent commit identity rather than introducing a second commit ID. Derive a unique content ID from that session; never reuse it across sessions. Create preallocates a new node ID and binds parent_id/name, but claims the name only at commit.

Keep revision as a node-change sequence. Increment content_revision only when publishing content. Publication reloads the current Node, modifies content fields and the node sequence, and never writes back the entire stale Node saved at open.

| Race | Outcome |
| --- | --- |
| Two Spearlets replace different files | Independent upload and publication; sharing a Project does not require mutual exclusion |
| Two replace/append operations based on one content version | Exactly one succeeds; the other gets ABORTED; no automatic merge or append replay |
| Content write versus file rename | Both may succeed in sequence; the session binds file ID, and rename does not change content_revision |
| Delete and recreate at the same path | The old session fails; it cannot adopt the new node identity |
| Create different names in one directory | Independent name checks; strict node quota still shares a short counter critical section |
| Create the same name | One claims the directory entry; others receive ALREADY_EXISTS |
| Parent moves while create is open | Follow stable parent ID; recheck current depth and path limits at commit |
| Parent is deleted/recreated while create is open | Reject the old session; do not locate a new parent by its former path |

Successful write means local byte acceptance only; explicit close uploads and publishes. Local writes may still succeed after revocation, but commit must fail. Read handles keep their opened content version; new read calls fail after file deletion, and recreating the path does not revive the handle.

## 5. Control Protocol and Direct Upload

Keep application-level open/write/close concepts, but replace the write portion of [ProjectFS RPC](../proto/sms/project_fs.proto):

| Operation | Behavior |
| --- | --- |
| BeginWrite | The client generates a unique write_id; SMS binds trusted owner, target, and base version, persists OPEN, then responds |
| PrepareUpload | After close freezes the buffer, submit length and SHA-256; persist PREPARED and content protection before issuing the ticket |
| RenewWrite | Bounded renewal with permission, epoch, and state checks; renew tickets for the same frozen content without changing its identity |
| CommitWrite | Verify upload, then reauthorize, check versions, and publish inside a short critical section |
| GetWriteStatus | Return OPEN/PREPARED/COMMITTED/terminal state; unknown or expired result history is neither proof of failure nor permission to report new success |
| AbortWrite / AbortOwner | Cancel uncommitted sessions, never undo committed results; allow original-owner cleanup after Task deletion |

BeginWrite retries for the same write_id must match the original identity and parameters. PrepareUpload retries must match size/checksum. On a lost response, query/retry the original ID rather than reopening and replaying append. CommitWrite never creates an unknown session.

```text
OPEN --PrepareUpload--> PREPARED --CommitWrite--> COMMITTED
  |                         |
  +----> ABORTED / EXPIRED <-+
                            +----> CONFLICT
```

Uploading and result-unknown are client states, not substitutes for committed. PREPARED freezes content specifications but does not prove object existence. COMMITTED stores that publication's result independently of Node.last_commit_id, so later replacement or deletion does not erase confirmation within retention.

### 5.1 Immutable Uploads

Choose a **single-object PUT with signed `If-None-Match: *`**, binding a storage-verified SHA-256, content type, and expiry. Sign Content-Length where supported. If length cannot be constrained before upload, verify it exactly with HEAD before publication and do not claim strict uncommitted-storage quotas.

- Existing objects cannot be overwritten. After a lost upload response, SMS verifies the existing object; matching content means upload completed, otherwise reject it.
- The checksum must reflect bytes validated by the storage backend. User-provided metadata and ETags are not substitutes for SHA-256.
- Metadata references only the session's predetermined content ID; CommitWrite accepts no arbitrary object key.
- OpenDAL 0.55 presigned-write options cannot accept the frozen content's SHA-256. Add a narrow [S3UploadStore](../src/storage/content/upload.rs) using the existing AWS SDK only for signing and HEAD verification; OpenDAL still handles reads/deletes. Test actual library/RustFS capabilities in P0. Reject unsupported conditional writes/checksums; never fall back to an overwritable PUT.
- Deliver upload URLs only to trusted hosts or administrator browsers. Treat them as bearer credentials, redact signatures from logs, disallow arbitrary redirects, and use deployment-configured endpoints.

Do not add multipart, deduplication, or a second production protocol using versioned buckets. Current file limits suit single PUT; design larger-file support separately when needed.

### 5.2 Publication Order

1. Query the session. For COMMITTED, return its stored result to the owner without uploading again or checking the current file version.
2. Outside metadata critical sections, verify existence, length, real checksum, and conditional-write capability.
3. Acquire the guards from section 6 and reload session, authorization, node/parent, content protection, and quota. Detect abort, revocation, or GC changes that happened during network I/O.
4. In one synchronous WriteBatch, update Node, necessary names/counts, content references, COMMITTED state, and result, and remove obsolete protections/indexes.
5. Return success only after synchronization is confirmed. On failure or lost response, query the same write_id. Object upload and RocksDB are not one cross-store transaction: orphan objects are allowed; publishing incomplete objects is not.

## 6. Fine-Grained Coordination

Add a ProjectFS-private MutationCoordinator with keyed guards whose lifetimes and population are bounded. Raw KV writes must not bypass it. Do not use a Project mutex or an exclusive directory-write lock for every child-file operation.

| Resource | Coordination scope |
| --- | --- |
| Project membership | Keep existing shared read guards for short metadata operations; Project deletion takes the write guard; uploads hold neither |
| Task access | The Task domain exposes task_id-scoped read leases; Deleting transitions, physical deletion, and other invalidation acquire the corresponding write guard |
| Policy(project) | Ordinary publication shares the guard; policy mutation is exclusive and durably advances epoch |
| Session(write_id) | Commit, abort, renewal, and expiry exclude each other; do not hold it across HEAD/PUT |
| Directory(node_id) | Namespace operations share ancestry guards; directory movement/deletion exclusively guards that directory |
| Name(parent_id, name) | Create/rename/delete of the same entry exclude each other; different names are independent |
| Node(node_id) | Briefly protects read-modify-write; same-file rename and content publication execute in sequence without false content conflicts |
| NodeQuota(project) | Only actual creation/deletion changes counts; replacement, append, and rename do not acquire it |
| Content(content_id) | Coordinates current references, session pins, read pins, and GC claims; never spans remote I/O |

**Target filesystem order:** membership -> Task access -> publication admission -> policy -> session -> directory IDs -> name tuples -> node IDs -> quota -> content IDs. Sort/deduplicate resources within each class; exclusive requirements dominate shared ones. Never upgrade a held read guard. Task lifecycle retains membership -> registry -> Task access; filesystem authorization reads the authoritative TaskRepository without taking registry, preventing an inverse dependency. Task modules must not depend on ProjectFS.

Path operations optimistically collect a lock set, acquire it in order, and resolve/validate again. If changed ancestry or targets require a different set, release and retry within a bound; do not append potentially out-of-order locks. Only reads under the final guards establish correctness.

### 6.1 Directory Movement and Empty Removal

- Create/remove/rename namespace operations share Directory guards on all ancestors. Different files under one parent do not exclude each other.
- Rmdir exclusively guards its target, then rechecks emptiness. Child-tree insertion cannot interleave to produce a dangling parent.
- A directory move exclusively guards the source directory, shares old/new ancestry, guards source/destination names, and rechecks cycles.
- While the source subtree is stable, traverse only that subtree in bounded pages to check new depths/path lengths. Stop scanning the entire Project; do not maintain a frequently updated subtree_height.
- Cross moves use the same global lock order and revalidation, not independent ancestry snapshots captured at open.
- Content-only commit on an already opened file does not depend on paths or acquire the whole Directory ancestry. Directory movement does not block it; stable node ID/content version are authoritative, and a returned path is not promised to stay current.

Stat/open/list also use protected resolution. Keep bounded, non-snapshot-across-pages listing: guard and recheck candidate names/nodes, and skip concurrently removed candidates when appropriate rather than reporting corruption from an unguarded mixed read. Register read pins during protected open, then release metadata locks before object I/O.

### 6.2 Necessary Coordination, Not Hidden Global Serialization

Strict max_nodes makes creation/deletion contend on a Project counter. This is an explicit quota cost; do not introduce sharded or leased quotas in this phase. Revocation, Project deletion, and failure recovery also have exclusive boundaries, but must not extend to normal uploads or replacement of unrelated files.

The existing global membership read guard does not exclude ordinary file operations, though Project-management write guards may briefly affect other projects. This is an existing lifecycle boundary, not a redesign of all Project management or a claim that every metadata operation scales horizontally.

## 7. Durability and Unknown Outcomes

Replace repo.uncertain's global healthy-write mutex with a ProjectFS publication barrier:

1. Healthy operations hold shared admission guards and proceed under resource-specific locks; synchronous WAL establishes durability of successful batches.
2. A tracked background task owns resource and admission guards through native publication. RPC cancellation cannot leave a running spawn_blocking write unprotected.
3. Unknown write errors or unexpected worker failures mark recovery-required. Subsequent access stops or waits; never release content protection based on unconfirmed metadata. Unrelated successful in-flight writes cannot clear the marker.
4. Recovery drains in-flight publication, exclusively acquires admission, performs sync, then reconciles session records. Resume only after success. Wait for recovery without domain resource locks; never upgrade a read lock.
5. Persistent failure returns UNAVAILABLE and stops GC. SMS shutdown drains commits within a bound. If draining fails, rely on RocksDB recovery/startup reconciliation rather than reporting unconfirmed success.

Resolve unknown outcomes using durable WriteSession results, not object existence or an apparently matching current version. Outside result retention, return unknown without replay. This barrier wraps ProjectFS publication only; it is not a reason to rewrite KV architecture for other domains.

## 8. GC, Authorization, and Restart

### 8.1 Reclamation Protocol

- Persist the session and ACTIVE content state before preparing an upload, protecting content from the start.
- Begin append registers its base-content pin in the same batch. Read-handle memory pins survive until in-flight reads finish.
- Under the Content guard, verify no current reference, persistent upload/append pin, or read pin, then synchronously mark DELETING. Expired sessions must first transition terminal and remove pins atomically; never ignore existing pins based only on time.
- Release guards before remote DELETE, then confirm cleanup. DELETING forbids new pins or published references; commit and GC claim use the same Content guard.
- Resume DELETING work after crashes. Metadata read or sync errors stop affected GC; missing trustworthy evidence is not permission to delete.
- Age alone never authorizes reclamation. Use bounded inventory of the dedicated prefix for unrecorded orphans, still checking authoritative protections for each candidate.

Ticket expiry does not prove an already-started PUT has ended. Late uploads after abort/expiry can never publish and are removed by subsequent inventory. Never reuse content IDs or revive terminal sessions. A successful DELETE alone does not prove an object cannot arrive later.

### 8.2 Authorization and Lifecycle

- Bind Task identity through service authentication and trusted execution context; a guest-supplied task_id is not authorization.
- Under Task access, read authoritative Task state immediately before publication and keep the guard through completion. The existing shared membership lock is not a substitute.
- Revocation exclusively guards Policy and persists epoch. This linearizes Task publication against revocation; allowing writes again does not revive old-epoch sessions. Administrators retain their separately authenticated write access regardless of Agent read-only settings.
- Project deletion, under its existing membership write guard, rejects nonempty filesystems, active readers, or active write sessions. Expire sessions through normal terminal transitions rather than silently ignoring their protection during deletion checks.
- Cleanup and historical-result lookup authenticate the saved owner. Task deletion must not force an already successful commit to be treated as failed; these operations grant no renewed file access.

### 8.3 Restart Semantics

SMS first recovers RocksDB and validates layout, nodes/indexes, and session/content protections, then starts GC. Within its deadline, a surviving original Spearlet may query and commit PREPARED sessions. SMS never automatically publishes uploaded objects. Read handles are not restored; clients reopen.

A Spearlet crash loses its local buffer. Even if upload completed, a background worker does not automatically commit it; session expiry reclaims it. Use SMS time and explicit bounds for persistent deadlines and monotonic clocks for process-local idle timers. Normal clock synchronization is required, but time never replaces state/reference validation.

## 9. Module Organization and Wiring

Extend existing directories rather than introducing another business framework. Proposed new filenames below express responsibility boundaries.

| Module | Change |
| --- | --- |
| `src/spearlet/task_files/` | Convert the existing file into facade, runtime, write_session, buffer, and upload modules; facade clones the shared runtime Arc |
| Spearlet composition root | Inject one ProjectFilesRuntime, enforce one process-wide buffer budget, and manage handles/cleanup by execution owner |
| `src/sms/project_fs/service.rs` | Orchestrate domain use cases without S3 signing internals or client buffers |
| `src/sms/project_fs/sessions.rs` | Persistent session transitions, renewal, and idempotent results |
| `src/sms/project_fs/coordination.rs` | Resource guards and lock sets, not content transfer |
| `src/sms/project_fs/repository/` | create_entry, commit_content, move_entry, remove_entry, session_transition; keep raw apply private to the domain |
| `src/sms/project_fs/publication.rs` | Synchronous publication, cancellation protection, and uncertain-outcome recovery |
| `src/sms/project_fs/content.rs` | Domain content references, upload tickets, and GC claims; reuse shared OpenDAL capabilities |
| `src/sms/task_repository/` | Expose a narrow Task access lease and fence snapshot mutations used by lifecycle, without referencing filesystem implementation |
| `proto/sms/project_fs.proto` | New write control protocol; independent read operations; remove byte Write RPC and SMS write-handle Close |
| `web-admin/src/api/project-fs-transfer.ts` | Direct upload, status lookup, cancellation, and same-ID retries; show saved only after commit |

MCP and Wasm use the same runtime write sessions, not separate full buffers. Replace MCP's per-call client construction with shared-service injection to avoid losing handles or multiplying budgets. Wasm FDs keep local handle references/cursors, not duplicate content.

Browsers use the same Begin/Prepare/Commit protocol and restricted tickets, with exact CORS origins/headers. Sign only headers browsers can actually send; verify length server-side. Remove the administrative HTTP byte-proxy write endpoint. Browser append also downloads a pinned base and counts the complete file against its limit.

Update SDK expected_revision to explicit expected_content_revision semantics, without an implicit compatibility alias. Normal execution completion, traps, and automatic FD cleanup release local resources and best-effort AbortOwner; never invoke publication-bearing close.

## 10. Configuration and Operations

| Scope | Suggested defaults and constraints |
| --- | --- |
| Complete file buffer | 16 MiB; append includes original bytes; oversized write fails atomically |
| Total buffer per Spearlet | 128 MiB reserved atomically by one runtime; not a cluster budget or exact RSS |
| Active handles per Spearlet | 256, separate from SMS active-session and retained-result limits |
| SMS session quotas | Explicit global and per-owner limits; reserve terminal-record capacity at begin, count retained records separately, and reject within bounds rather than evicting unexpired idempotency results |
| Session idle / maximum lifetime | Suggested 300 / 3600 seconds; renewed by host, never held indefinitely |
| Upload ticket lifetime / client upload timeout | Suggested 120 / 120 seconds; ticket expiry cannot exceed session deadline |
| Result retention | Suggested 3600 seconds; return an explicit deadline and document unknown outcomes afterward |
| Metadata limits | Keep 4096 nodes, depth 16, 4096 path bytes, and existing name rules |
| Object storage | Dedicated bucket/prefix, conditional PUT and verified checksum, endpoint reachable from SMS and Spearlets/browsers |

Do not add silent disk spill or full metadata caches on every node. Measure unknown outcomes, version conflicts, quota rejections, lock waits, upload time, commit time, GC backlog, and expirations separately. Do not use write_id or other high-cardinality identities as metric labels.

Back up and restore RocksDB and object prefixes coherently. Never enable destructive GC on a newer object prefix immediately after restoring old metadata. Reconcile first; use reclamation delay covering the backup window or matching object versions/backups. Single-SMS recovery is an operational procedure, not automatic high availability.

## 11. Implementation Phases

| Phase | Deliverable | Exit condition |
| --- | --- | --- |
| P0: storage capability and contract | Freeze semantics/errors; verify real RustFS conditional upload/checksum/CORS; define new layout | Overwrite is rejected and lost upload responses can be reconciled; stop direct-upload rollout if capability is missing |
| P1: metadata coordination | Domain-specific publication, lock ordering, Task access lease, parallel healthy admission | Independent files publish independently; one winner per base version; directory races and recovery-barrier tests pass |
| P2: sessions and GC | Protocol, durable results, epoch, expiry/owner indexes, GC claims, restart recovery | Abort/commit/GC/revocation interleavings cannot mispublish or misdelete; results remain queryable after SMS restart |
| P3: local Spearlet writing | Runtime injection, budgets, freezing, direct upload, renewal, shared MCP/Wasm sessions | Two real Spearlets upload directly; SMS receives no written file bytes; execution cleanup never commits |
| P4: switch every entry point | Admin direct upload, SDK parameters, deployment/configuration, remove old write RPCs | UI/MCP/both Wasm engines/SDKs implement one contract without legacy write fallback |
| P5: validation and release | Failure injection, load/recovery evidence, final bilingual API/operations documentation | All required cases below have evidence; agree on downtime switch and old-data preservation |

Dependencies: P0 -> P1 -> P2 -> P3 -> P4 -> P5. Add tests and bilingual comments alongside each code phase, not at the end. Intermediate phases may be tested on a development branch, but incomplete protocols are not production features. Update existing tests to the new contract while preserving their validation goals; never advance by disabling tests or weakening assertions.

## 12. Acceptance Matrix

| Category | Required scenarios |
| --- | --- |
| Parallelism | Pause A's upload while B closes another file in the same Project; pause A's metadata publication while B independently enters and finishes publication |
| Conflicts | One winner for same-version replace/append; no duplicate append; one winner for same-name create |
| Identity | Rename does not conflict with content; delete/recreate rejects old writes; create behavior after parent movement/deletion |
| Directories | Rmdir/create, cross moves, inserting descendants during subtree movement, depth/path limits, distinct names in one directory, no deadlocks |
| Upload | Wrong checksum/size, overwrite PUT, expired URL, lost response, cross-owner requests, arbitrary keys, endpoint/CORS |
| Authorization | Reauthorization does not revive revoked sessions; Task Deleting versus commit; Project deletion versus begin |
| Resources | Per-file/total limits, concurrent reservation, append base, zero-copy freeze, MCP session sharing across calls, no duplicate Wasm FD buffer |
| Idempotency | Reject changed Begin/Prepare parameters; lost commit response; history survives later overwrite/delete; no replay after result expiry |
| GC | In-flight upload protection, pinned old reads, abort/expiry/late PUT, GC claim versus commit, DELETING restart, cleanup stops on metadata errors |
| Durability | Real RocksDB process exit without destructors, lost KV ACK, failed sync, cancellation while native I/O retains guards, SMS restart restoring results |
| Integration | Two independent Spearlet processes, real RustFS, browser upload, MCP, Wasmi/WasmEdge, C/Rust SDKs, abort-only execution teardown |

Use barriers/notifications for deterministic interleavings, not sleep-based guesses. Memory fakes validate rules, real RocksDB validates durability, and real RustFS validates storage behavior; none replaces another. Measure throughput, p95 commit, lock waits, and memory for independent-file and same-file workloads without promising QPS in advance.

Section 12 is the complete acceptance target, not a claim that every case has run. Implementation notes separately record progress and the actual verification scope.

## 13. Non-Compatible Cutover

1. Stop old write entry points, drain or explicitly abort old handles, and back up shared RocksDB plus the old ProjectFS object prefix.
2. Initialize a new ProjectFS layout marker and dedicated new object prefix. Never automatically clear shared RocksDB or change other domains such as Tasks/Objects.
3. Upgrade SMS, Spearlets, administrator UI, and SDKs together. Reject old configuration/protocol explicitly without implicit downgrade.
4. If old data must survive, perform a separate validated offline export/import, not runtime compatibility. Even unwanted old data requires explicit administrator approval before cleanup.
5. Roll back using matching binaries and backups; old binaries must not open the new layout. Rolling back code does not automatically convert newly written data.

## 14. Pre-Implementation Boundaries

RocksDB is selected. Shared RustFS/S3, strict node quota, and complete-file buffer limits are the defaults of this proposal, not already deployed configuration changes.

The technical prerequisite that must be demonstrated in the actual environment is joint support for conditional PUT, verified checksums, and CORS across storage, signer, and browser. Direct reads, large-file chunks, sharded quotas, and multiple SMS instances need separate designs only when justified; do not prebuild another framework for them.

## 15. P0 Implementation Notes

- Added [S3UploadStore and ticket types](../src/storage/content/upload.rs), reusing the existing AWS SDK behind sms-rustfs without new dependencies or lockfile changes.
- Tickets bind Project/content UUIDs, `If-None-Match: *`, SHA-256, type, and a 1-120 second lifetime. Browsers do not set Content-Length; HEAD verifies frozen length exactly. Debug omits bearer URLs.
- [Unit tests](../src/storage/content/upload_tests.rs) cover input limits, the actual SDK signer, length/type/checksum mismatch, missing checksums, and metadata capacity independent of declared file size.
- [Live RustFS acceptance](../tests/project_fs_upload_integration.rs) uses an isolated container and test bucket, not production credentials. It checks duplicate PUT 412, wrong-checksum 400, one winner for concurrent creation, exact binary content, HEAD reconciliation, and CORS preflight.
- The tested image was rustfs/rustfs:latest with local fingerprint `sha256:76e467ade73b068c8ff814d870c37e6e4d704c95f9b40e7edca4d0ef06d458c1`. Repeat capability checks for different deployment images. HTTP preflight is not the final administrator UI browser acceptance.
- Six unit tests and one real-storage integration test passed; whole-repository coverage was not measured. This is P0 storage-capability evidence, not distributed-filesystem release certification.

Reproduce with:

```bash
bash scripts/cargo.sh test --locked --features sms-rustfs --lib storage::content::upload:: -- --nocapture
bash scripts/cargo.sh test --locked --features sms-rustfs --test project_fs_upload_integration -- --include-ignored --nocapture
```

Runtime entry points do not yet use the adapter. RocksDB layout, existing RPCs, and old data have not changed. Persistent sessions, fine-grained publication, and GC protection must land before issuing tickets.

## 16. P1 Publication Foundations

- [PublicationBarrier](../src/sms/project_fs/repository/barrier.rs) replaces the global uncertain mutex for healthy reads/writes. Healthy calls share admission; Unknown or an unconfirmed attempt requires recovery, which drains admission before exclusive sync.
- An unrelated successful writer confirms only its own attempt and never clears global uncertainty. Failed synchronization keeps access blocked. Existing background publication still owns membership/Project guards, so RPC cancellation cannot release them early.
- [Minimal metadata batches](../src/sms/project_fs/repository/publication.rs): only creation updates node counts; replacement writes Node and changed content references; rename writes Node and changed name indexes.
- [New deterministic tests](../src/sms/project_fs/repository/tests/publication_tests.rs) cover cross-Project overlap, draining recovery, success not masking another failure, definite rejection without poisoning admission, unconfirmed-attempt recovery, and exact replacement/rename batches.
- All 62 ProjectFS regression tests passed, including five new cases and existing cancellation, GC, RocksDB reopen/process-exit, and live RustFS cases. Existing tests were neither disabled nor weakened.

Reproduce with:

```bash
bash scripts/cargo.sh test --locked --features sms-rustfs --lib sms::project_fs:: -- --include-ignored --nocapture
```

At this stage only publication foundations were complete; the original mutex and generic save still remained. Section 19 records their subsequent replacement. These results alone did not mean multi-Spearlet distributed writing was deployed.

## 17. Content Identity Implementation

- Write handles now retain `base_content_revision`, independently of node revision. Close reloads the stable file ID and compares only its content version, preserving the latest name and parent.
- File rename and ancestor moves do not conflict with replace/append. Competing writes against the same content version still produce exactly one winner; the loser returns `ABORTED`, including on retry.
- Delete/recreate does not rebind an old writer. Lost-ACK retry after a rename recognizes the original commit without replaying append.
- [Content identity tests](../src/sms/project_fs/content_version_tests.rs), the updated [snapshot/deletion test](../src/sms/project_fs/service_tests.rs), and [lost-ACK tests](../src/sms/project_fs/durability_tests.rs) preserve existing isolation goals.
- Validation: 67 ProjectFS tests, six upload unit tests, and one live RustFS upload test passed. No whole-repository coverage percentage was measured.

The current Open RPC still exposes `expected_revision` as a node revision precondition at open time. This batch changes the handle's publication baseline, not that public parameter. P4 will replace it with explicit `expected_content_revision` together with the new protocol. SMS still holds buffers; section 19 records the later locking replacement.

## 18. Task Access Lease Implementation

- [TaskAccess](../src/sms/task_repository/access.rs) provides shared access and exclusive snapshot mutation per Task ID. Different Tasks remain independent. Guards and waiters retain the keyed lock; unused entries are reclaimed on release without replacing a live lock.
- [TaskRepository](../src/sms/task_repository.rs) acquires exclusive access for snapshot updates and both deletion paths. Background workers retain the lease through KV IO, and durable deletion retains it through sync even when the caller is cancelled.
- ProjectFS acquires shared access before Task authorization, retaining it through reads or metadata publication. Publication transfers the lease to the existing background batch together with membership and Project guards. Content upload runs before acquiring the lease.
- Lock order is membership, Task access, filesystem guards, authorization, then publication. Task lifecycle retains its existing registry serialization; the new fence is per Task, not a global registry read lock.
- [Lease tests](../src/sms/task_repository/access_tests.rs) verify shared readers, same-Task exclusion, independent Task progress, cancelled waiters, entry reclamation, and snapshot mutation/deletion blocking. [Publication tests](../src/sms/project_fs/repository/tests/publication_tests.rs) cover cancelled close retaining its lease until commit, deletion-first rejecting publication, and mkdir/move/remove fencing Task deletion.
- Validation: 70 ProjectFS tests, seven TaskRepository tests, 44 Task lifecycle/registration/query tests, six upload unit tests, and one live RustFS upload test passed (128 total). No tests were disabled; no whole-repository coverage measurement is claimed.

At this stage domain-specific publication and fine-grained guards were next; section 19 records their implementation. Persistent sessions, policy epochs, GC states, and Spearlet runtime wiring still remain.

## 19. P1 Domain Coordination

- The then-named MutationCoordinator (now [DomainLocks](../src/sms/project_fs/domain_locks.rs)) replaces the original Project mutex with keyed Policy, Directory, Name, NodeQuota, Node, and Content resources. Ordinary operations share policy/ancestor guards; only create/delete contend on the strict node counter. Keyed entries reclaim themselves after holders and waiters leave, including cancelled partial acquisition.
- [Path coordination](../src/sms/project_fs/coordination.rs) discovers resource sets optimistically, acquires them in one total order, then re-resolves under those guards. Changed sets are released and retried up to eight times, returning `ABORTED` under sustained churn. Speculative lookup failures are confirmed under guards. No lock upgrade occurs.
- Content replacement and file rename take the same node guard but independent files in one directory can publish concurrently. Directory move/delete excludes its own subtree; destination ancestors are shared. Move validation traverses only the frozen subtree in bounded pages, not unrelated Project nodes.
- `create_node`, `replace_content`, `move_node`, and `remove` replace generic save. Replacement publishes only the Node and old/new content indexes; moving publishes only Node and name indexes. Background batches retain membership, Task, and all domain guards after request cancellation.
- Directory listing briefly freezes the listed directory subtree while fetching one bounded page. Listing `/` therefore briefly fences the whole tree; ordinary child writes do not take an exclusive parent-directory guard.
- GC excludes publication and reader admission by content ID, instead of locking the Project during deletion. This is still the legacy in-memory-handle GC protocol, not durable `ACTIVE/DELETING` state. Legacy read/append network I/O can still hold the relevant node/content guards; removing that boundary belongs to persistent pins and the runtime switch.
- Validation: 80 ProjectFS cases passed, including ten new coordinator/concurrency cases, plus three inherited Task-lease cases, six upload unit cases, and one live RustFS upload case (90 total). The first run caught create-depth error precedence, which was restored without weakening the original assertion; a new test also needed both queued futures to be driven concurrently. Guard-vector capacity was four for three requested resources with 16 and 128 unrelated held locks.

At the end of P1, SMS buffers, old write RPCs, and `indexed-v1` remained. Section 20 records the subsequent P2 foundation; production upload tickets remain disabled.

## 20. P2 Session And GC Foundations

- [Internal controls](../src/sms/project_fs/writes/mod.rs) implement begin, prepare, renew, status and abort with trusted owner matching. `OPEN/PREPARED/ABORTED/EXPIRED` records survive restart. Begin retries bind the original path/mode/precondition and stable node; Prepare retries cannot change size, SHA-256 or content type. These controls are not exposed by RPC/HTTP yet.
- [Session publication](../src/sms/project_fs/repository/sessions.rs) atomically updates the record, active-owner index, expiry index and upload/append pins. Begin pins its predetermined content ID; append also pins the opened content. Prepare stores only the frozen specification, not file bytes or credentials, and does not publish a Node.
- Policy changes atomically persist `write_epoch` with the existing writable flag. Task renew/prepare reject an old epoch after revoke/regrant; administrators remain independent of Agent read-only policy. Original-owner status/abort remains available after Task deletion.
- `WriteQuota` serializes only bounded session admission/forget, and `Session(write_id)` serializes that session's transitions. Ordinary prepare/renew/abort share Policy and do not hold the quota guard. Existing directory/name/node/content coordination remains unchanged.
- [Maintenance](../src/sms/project_fs/writes/maintenance.rs) processes at most 128 expiry candidates per sweep. Active expiry atomically marks `EXPIRED` and removes pins; later sweeps forget retained terminal records. Owner cleanup uses bounded active-index pages. Project deletion rejects active durable sessions.
- [GC claims](../src/sms/project_fs/repository/protections.rs) check current references, durable pins and existing memory handles under the Content guard, then persist `DELETING` before releasing guards for remote DELETE. New pins and publication reject `DELETING`; inventory retries deletion after restart or late PUT. Tombstones remain durable and IDs are not reused. Tombstone compaction is not implemented.
- [Startup validation](../src/sms/project_fs/repository/session_validation.rs) checks authoritative records and both directions of indexes, including ACTIVE pin targets and DELETING exclusion. Missing or inconsistent evidence fails closed; unknown KV acknowledgement still requires the existing sync barrier.
- Defaults: `max_write_sessions=256` retained-plus-active records per Project, `write_session_idle_secs=300`, `write_session_max_secs=3600`. Terminal retention currently uses existing `result_retention_secs=300`. Retained records reserve capacity and are never evicted early. Begin counts bounded metadata pages under its admission guard; it does not reserve names or file buffers.

At this stage, commit/results and transport cutover were still pending. Section 21 records the subsequent commit implementation. The development `indexed-v1` namespace gains session/epoch/protection keys; no migration, data deletion or compatibility protocol is introduced.

[Tests](../src/sms/project_fs/repository/tests/session_tests.rs) cover immutable prepare, identity retries after rename, revocation, owner cleanup after Task removal, append/upload GC pins, late PUT, expiry/retention, quota reservation, rejected/cancelled/unknown publication, corrupt indexes and real RocksDB reopen without automatic publication. Docker-backed RustFS revalidation is blocked in this run because the Docker daemon socket is unavailable; earlier-stage RustFS results are not claimed for this version.

## 21. Atomic Commit And Historical Results

- [CommitWrite](../src/sms/project_fs/writes/commit.rs) verifies HEAD without membership, Task or domain guards. It then reacquires the complete publication resource set, reloads the session and checks authorization, epoch, deadline, stable node identity and base content revision.
- Node/name/count/reference changes, `COMMITTED` result snapshot, retention deadline and pin/index removal share one synchronous WriteBatch. Existing namespace publication reuses the same mutation builders; there is no second metadata authority.
- The saved Node and path describe that publication, independent of later replacement, rename or deletion. A retry returns this historical result without HEAD or current-file checks. Same-base losers and invalidated create targets become durable `CONFLICT`, release pins and never revive.
- [Upload wiring](../src/sms/project_fs/upload_backend.rs) builds the SDK signer from the configured ProjectFS S3 namespace and credential provider. Prepare persists frozen metadata and protection before signing a conditional PUT, for at most 120 seconds and never beyond the session lease. Local storage or builds without `sms-rustfs` fail closed instead of relaying bytes.
- [Tests](../src/sms/project_fs/repository/tests/session_commit_tests.rs) use real HTTP SDK HEAD requests, actual atomic storage and deterministic synchronization. They cover history after deletion, competing append after rename, deleted parents/recreated files, abort/revoke during HEAD, rejected/lost-ACK/cancelled batches, mismatched objects and RocksDB reopen.

At this stage the new RPCs and Spearlet/browser cutover were pending. Section 22 records the subsequent control and browser work.

## 22. Public Controls And Browser Direct Uploads

- [Trusted RPC controls](../src/sms/project_fs/rpc_writes.rs) expose BeginWrite, PrepareUpload, RenewWrite, CommitWrite, GetWriteStatus, AbortWrite, AbortWriteOwner and ReadWriteBase. Saved Task/owner identity remains required for status/cleanup after Task deletion; project IDs alone never authorize access.
- [HTTP controls](../src/sms/web_admin/project_fs_writes.rs) accept only bounded metadata under `/fs/writes`. JSON rejects unknown fields, SHA-256 must contain exactly 32 bytes, and Prepare responses use `Cache-Control: no-store`. Public Begin fails closed without an S3 signer.
- [Browser transfers](../web-admin/src/api/project-fs-transfer.ts) freeze one bounded Blob, hash its exact bytes with WebCrypto and PUT directly to the signed URL without admin credentials, cookies or redirects. Append reads the session's original content in bounded ranges, not the current path. Cancelling/expiring that session may interrupt a base read; it cannot select a newer version.
- Unknown upload/commit outcomes retain the same write ID, Blob and frozen specification. Retrying first checks status; a committed historical result avoids another PUT. Otherwise it prepares the identical specification and retries a conditional PUT, then relies on Commit HEAD verification. Terminal conflicts are never replayed as a new append.
- [Control tests](../src/sms/project_fs/repository/tests/control_tests.rs) cover capability validation, identity isolation, deleted-Task cleanup, original append content after move/replace/GC, uncached tickets and the real HTTP-to-gRPC path. [Transfer tests](../web-admin/src/api/project-fs-transfer.test.ts) and [component tests](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx) preserve binary, cancellation and retry coverage. FileReader buffer length follows actual Blob bytes independently of the configured maximum.

Spearlet was not switched in this package; section 23 records that subsequent work. Final non-compatible removal, owner admission, tombstone cleanup and final metadata layout remain pending. Browser deployment requires secure-context WebCrypto, a browser-reachable signed endpoint and object-store CORS for PUT and the signed headers. These adapter tests do not replace live RustFS upload validation.

## 23. Spearlet Local Write Runtime

- [ProjectFilesRuntime](../src/spearlet/task_files/runtime.rs) is injected through RuntimeConfig. FunctionService creates one shared instance for its runtime implementations; short-lived MCP clients and Wasm descriptors refer to the same registry instead of owning duplicate file buffers.
- [Buffers](../src/spearlet/task_files/buffer.rs) grow with actual bytes, enforcing a shared 128 MiB budget, 256 admitted writes and a per-file limit equal to the smaller of the SMS limit and 16 MiB. Exact offset/byte retries are idempotent. `Bytes::from_owner` keeps the reservation alive through the last detached HTTP body clone.
- [Write control](../src/spearlet/task_files/write.rs) begins a durable session, reads append's original base in bounded ranges, and freezes before the first close network call. Close queries status, prepares the same SHA-256 specification, PUTs directly without redirects, and commits through SMS HEAD validation. Unknown outcomes keep the same ID and frozen bytes.
- Execution cancellation fences pending opens before registry cleanup. Known opening sessions receive best-effort abort while retaining admission; unknown Begin outcomes expire remotely. Within the caller's deadline, cleanup attempts every known Project and read-handle owner even after an earlier RPC failure, retaining failed Project cleanup identities for retry. Cancellation cannot undo a commit that already published.
- Registry locks never span network I/O. Per-write close locks prevent duplicate local uploads, without serializing independent files or Projects. Lazy admission/access expiry releases local idle entries after 300 seconds; it is not a background remote-abort service.
- MCP accepts `expected_revision` only for reads and `expected_content_revision` only for writes. There is no compatibility alias. Local write calls no longer send file bytes to SMS; renewals are metadata-only.

Validation: 117 local library cases passed with `sms-rustfs`; the MCP validation case also passed with default features, explicitly rejecting direct writes without the upload backend. Default-feature builds passed. The [buffer tests](../src/spearlet/task_files/buffer_tests.rs), [registry tests](../src/spearlet/task_files/tests.rs), and [runtime integration tests](../src/sms/project_fs/runtime_tests.rs) exercise local resource ownership and real RPC/direct HTTP transfer. No whole-repository coverage was measured. Eleven unchanged inherited frontend cases were not rerun in this package. The controlled object server checks bytes/checksums and conditional creation but does not validate S3 signatures or replace live RustFS acceptance, which remains blocked by unavailable Docker.

At the end of this stage, legacy server Write, write-mode Open/Close, HTTP byte proxy and SMS buffers still awaited removal; section 24 records that cleanup. Explicit per-owner admission, periodic local cleanup, final layout and tombstone compaction are not implemented. Losing the Spearlet process loses uncommitted local bytes; durable sessions expire without automatic publication.

## 24. Legacy Write Transport Removal

- SMS retains Open/Read/CloseRead/Abort only for read snapshots. Publishing uses durable CommitWrite; there is no Write RPC, writable Open, publishing Close, HTTP handle PUT/close, or SMS Buffer/Budget.
- MCP/Wasm keep local write/close APIs, backed solely by the shared Spearlet runtime and direct uploads. Local acknowledgements no longer depend on a removed protobuf byte-write response.
- HTTP tests use the public durable controls and real HTTP PUT, preserving binary downloads, pinned readers, size limits, retry and identity isolation. Removed routes are explicitly rejected.
- Cancellation tests prepare/upload before pausing the actual CommitWrite batch. Test execution owners survive short-lived clients, and graceful transport shutdown precedes same-process RocksDB reopening.
- Begin validates create-path depth before parent resolution. Retried commits retain their historical path/version; epoch revocation remains permanent across regrant.

The controlled object fixture is not live RustFS acceptance. At this stage final layout, Project metadata cleanup, owner admission, local periodic expiry and tombstone compaction remained separate unfinished work. Section 25 records the configuration/layout cleanup; no data migration or deletion is performed.

## 25. Final Configuration And Layout

- The authoritative marker is `distributed-write-v1`. `indexed-v1` and other unsupported layouts are rejected before interpretation or GC; old metadata and content remain untouched. Empty-namespace activation and restart consistency checks are unchanged.
- SMS no longer accepts `max_total_buffer_bytes`. `max_write_buffer_bytes` remains a nonzero per-upload size limit bounded by `isize::MAX`; aggregate memory admission belongs to Spearlet.
- The unused `replace_content` publication wrapper is removed. Durable CommitWrite still uses `replace_mutations`, with the session outcome, indexes and pins published in the same atomic batch.
- The unused legacy `Operation::Commit` discovery branch is removed; durable publication discovers resources through `Operation::Publish`.
- Activation tests cover exact marker persistence and rejection without mutation. Configuration tests cover zero, overflow, maximum representable size and rejection of the removed setting.

Verification is recorded from current executions, not inherited pass counts. Project metadata retention/cleanup, explicit per-owner admission, periodic local expiry and tombstone compaction remain outside these completed configuration changes.

Current cleanup validation: 121 selected library tests and one live RustFS upload integration test passed with `sms-rustfs`, with no failures or ignored tests. The isolated RustFS tests cover conditional creation, checksum rejection, lost-response retry, CORS, version snapshots and namespace-safe GC. Eleven selected default-feature tests passed separately; neither run is whole-repository verification. The allocation checklist has one measured item, five definition-based exclusions and one pending session-validator item; it is not claimed complete.

## 26. Local And Project Lifetimes

- The shared runtime admits at most 32 local writes per execution owner, additionally bounded by the runtime's global handle limit. Pending opens, live write objects and best-effort abort cleanup retain both permits. A detached `Bytes` clone independently retains memory budget, not handle permits.
- A single weakly owned maintenance task starts with the first trusted client. It sweeps every 30 seconds, cancelling entries after 300 idle seconds or 3600 seconds from admission, even when accesses continue. Access and registration enforce the same limits. Dropping the runtime cancels its worker; no background task retains the runtime or publishes content.
- Local expiry releases registry/buffer ownership, but detached byte bodies retain their memory reservation until their final clone drops. Remote sessions expire under SMS's existing lease rules; local sweeping does not launch unbounded abort RPCs.
- Project deletion transfers its checked membership write guard into the atomic storage task. Record, legacy grants, writable flag and write epoch are removed in one synchronous batch. Cancelling the caller does not release membership while native storage still runs.
- Terminal sessions and content states are not bulk-deleted with the Project. Historical outcomes retain their deadlines; expiry removes them later, and GC can still reclaim uploads that arrive after Project deletion.

Current lifecycle verification: 141 related library tests and one isolated live RustFS integration test passed with `sms-rustfs`; 20 selected default-feature tests and 19 frontend transfer/component tests passed with complete configuration snapshots. The four allocation checklist entries were excluded after checking their definitions; none remains pending in this batch. These counts do not imply whole-repository coverage or complete acceptance.

At this stage, tombstone compaction, independent full-I/O append read pins, and a two-process Spearlet concurrency/cancellation/restart acceptance remained unimplemented or unverified. Section 27 adds the read protection.

## 27. In-Flight Append Read Protection

- `ReadWriteBase` acquires the existing membership, Task and session/content guards, then reloads and validates owner, authorization, write epoch, state and deadline. It registers a [bounded read pin](../src/sms/project_fs/read_pins.rs) before releasing those guards.
- The IO future retains the pin through the complete original-content read. Abort or expiry may remove persistent session pins without waiting for the remote read; GC sees the independent read pin and cannot claim that content. New reads after the terminal transition are rejected. A completed in-flight read does not authorize publication.
- The registry holds weak references, grows only with actual active reads and caps them at `max_handles`. Completing or cancelling a read releases protection immediately; the registry cannot retain a read, buffer or SMS instance. No metadata layout change or per-read durable write is required because process exit also ends these reads.
- [Tests](../src/sms/project_fs/read_pin_tests.rs) pause the actual storage future and check abort, expiry, cancelled future release, exact binary contents, unchanged replacement, admission reuse, identity isolation and capacity independent of configured limits.

Validation: all four new tests passed, followed by 145 related library tests, one live RustFS integration test and 19 frontend cases. Frontend TypeScript and changed-file ESLint checks passed. The read registry capacity was 4 for one active read with limits 4 and 4096; this is a measured resource check, not a whole-repository coverage percentage.

Tombstone compaction and multi-process Spearlet acceptance remain separate work. Tombstones cannot simply be removed after DELETE: late PUTs and permanent content-ID non-reuse still require fencing.

## 28. Cross-Process File Runtime Acceptance

- [Acceptance](../src/sms/project_fs/process_tests.rs) launches separate OS processes, each constructing the production `TaskFilesClient` and `ProjectFilesRuntime`. They share one SMS gRPC authority backed by a real temporary RocksDB directory and upload directly to an isolated RustFS container.
- A test-only TCP channel sequences operations; it does not implement writes, upload, conflict resolution or publication. Both append sessions pin revision 1 before rename and concurrent close. Exactly one must commit revision 2 with the original node ID and renamed path; the other must persist `CONFLICT`.
- With one process's 16-byte buffer and four-handle limits exhausted, the second process still publishes an independent file. Owner cancellation must abort unpublished sessions without changing committed content.
- Abrupt process exit bypasses runtime destructors. A replacement process with the same trusted identity cannot close the lost local handle; it can publish a fresh file. The abandoned session stays unpublished until SMS expiry.
- After all clients and the gRPC listener exit, the test reopens RocksDB and checks exact binary content, both concurrent terminal states, cancellation and expiry without auto-publication.

Validation: the isolated process test passed, then 146 related library tests and one live RustFS upload integration test passed with `sms-rustfs`; 19 frontend tests passed separately. The initial test-only cancellation reply encoded JSON null ambiguously; using an explicit boolean fixed the harness without changing production behavior or weakening assertions. No whole-repository coverage was measured.

This validates production file runtimes across process boundaries, not packaged Spearlet daemon deployment or OS power-loss recovery. At this stage, pending-open end-to-end absolute timeout, weak owner-registry cleanup retry lifetime and tombstone compaction remained follow-up work. Section 29 completes the local lifetime changes without modifying dependencies, lockfiles, user data or metadata layout.

## 29. Pending Opens And Retained Owners

- [Opening](../src/spearlet/task_files/write.rs) acquires admission before settings and uses one deadline at admission plus 3600 seconds for the complete pending open: settings, Begin, all append ranges and renewal. Renewal never resets this deadline. Existing per-RPC 10-second and shorter host deadlines remain effective.
- Cancellation takes priority over the deadline. Dropping a pending open drops its local buffer; a known session receives best-effort AbortWrite while cleanup still holds both admission permits. An unknown Begin outcome falls back to SMS expiry. Neither this cleanup nor periodic maintenance automatically publishes content.
- The [owner registry](../src/spearlet/task_files/runtime.rs) strongly retains at most 4096 endpoint/Task/execution identities, independently of write-handle capacity. It grows with actual identities, never preallocates to the limit, and rejects new identities at capacity without evicting retained fences. Existing identities can still be found for retry.
- External owner references always prevent reclamation. With no external references, an unused record without cancellation or Project history is immediately reclaimable. Cancelled records and records with Project history are retained until 3600 seconds after their most recent lookup, successful Begin or owner cleanup attempt, not for an additional hour after the last client drops.
- Failed Project cleanup identities survive short-lived clients and can be explicitly retried. Successful Project cleanup removes those identities; the cancellation token remains retained. A failed write cleanup still attempts read-owner cleanup within the caller's deadline. This is bounded local retention, not an automatic retry service or permanent cross-process execution fencing; trusted scheduling must not reuse ended executions after process exit or retention expiry.
- Five [owner tests](../src/spearlet/task_files/owner_tests.rs) cover capacity, identity isolation, short-client survival, expiry, live references and unused-record reclamation. Four [real-RPC lifecycle tests](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) cover blocked settings, blocked append reads, cancellation/reconstruction, failed cleanup retry and independent successful read cleanup. They assert resource release, durable abort and unchanged exact binary content.

Validation: 155 related Rust library tests and one isolated live RustFS upload integration test passed with `sms-rustfs`; 14 local runtime tests passed with default features, and 19 frontend transfer/component tests passed. Two legacy fixtures initially reused a cancelled execution; they now explicitly assert cancellation and use a distinct execution for their independent follow-up scenarios, preserving quota, retention and no-publication checks. The owner registry capacity stayed 3 for one actual identity at handle limits 4 and 4096; owner collection capacity stayed 4 for one matching write with one and eight total writes. The three current allocation items have two measurements and one definition-based exclusion, with none pending.

At this stage, tombstone compaction, packaged Spearlet daemon acceptance, browser terminology, allocation-61, whole-repository tests and coverage remained outstanding. Section 30 completes browser terminology and retry lifetime cleanup.

## 30. Browser Write Sessions And Retry Cancellation

- The [transfer adapter](../web-admin/src/api/project-fs-transfer.ts) now exposes `PendingWriteError.writeId`, not a publishing-close handle. Retry preserves the same durable ID, frozen Blob and specification, queries status first, and uses a fresh caller-owned AbortSignal without rereading or rehashing append content.
- The [browser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) registers retries with its existing unmount cancellation path. The adapter rechecks cancellation after status, prepare and PUT before starting another stage. Already-sent control requests may complete remotely; abort is idempotent and never reverses committed content.
- English and Chinese controls now say **Retry save / Cancel write**, display the write ID, and distinguish browser verified commit from MCP/Wasm explicit close. Unconfirmed errors are localized. Failed explicit cancellation keeps the same pending write and blocks independent mutations until cleanup or save is confirmed.
- Seven added cases cover cancellation during status/prepare/PUT, retry unmount, failed cancellation retry, and exact English/Chinese guidance. Existing frozen-object identity, single hash/read, exact binary bytes and committed-status retry assertions remain enabled.

Validation: 26 frontend cases passed, along with TypeScript and changed-file ESLint checks. The inherited 155 Rust library cases and one live isolated RustFS integration case passed again. Scoped Vitest V8 statement coverage is 91.20% for transfer, 74.34% for the browser and 85.71% for the dialog (80.93% combined across only these three files). This is not whole-repository coverage. Initial fixture failures came from clicking before settings loaded and pausing cleanup DELETE along with status GET; correcting fixture sequencing preserved the original assertions.

The five allocation checks have one measured pair and four definition-based exclusions, none pending. A four-byte Blob produces four FileReader bytes at limits 4 and 4096. The new controller/options wrapper has fixed structure and shares frozen bytes; localization adds no file-size-based capacity formula.

Still outstanding: tombstone compaction, packaged Spearlet daemon acceptance, allocation-61, whole-repository tests and coverage. No dependencies, lockfiles, user data or metadata layout were changed.

## 31. Real Daemon Acceptance

- The [daemon acceptance test](../tests/project_fs_daemon_integration.rs) starts the actual Cargo-built `sms` and two `spearlet` binaries, with isolated configuration, HOME, logs and RocksDB. Only SMS receives credentials for an isolated Docker RustFS bucket; Spearlets upload Project bytes through signed URLs.
- Wasm guests are uploaded through the public SMS object catalog and registered through TaskService. Two spread replicas and the public assignment reconciliation RPC establish runnable instances before InvocationService is called. No private execution manager or alternative Project write path is used.
- Both guests open append against the same original content before creating readiness markers. The test then renames the file and releases both guests. Exactly one close must succeed and the other must return `ESTALE`; the result files, exact binary content, stable node ID and content revision 2 are checked.
- Returning with an unclosed write descriptor must not publish `/never`. Killing only the test SMS child and restarting it on the same RocksDB directory must preserve the committed entry and bytes without publishing the abandoned write. Finally, each daemon must exit successfully on SIGTERM.
- The test is opt-in because it requires Docker. Run `bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --test project_fs_daemon_integration -- --include-ignored --nocapture`.

Validation: the daemon acceptance passed, as did the inherited 155 Rust library tests, one live RustFS upload integration and 26 frontend cases. Fixture corrections supplied complete storage configuration, assigned replicas before Invoke, used supported object references and respected the stat byte-count ABI; production behavior and assertions were not weakened. The four scoped allocation entries have two measured pairs and two definition-based exclusions, with none pending. No coverage was measured in this batch.

This covers local native debug binaries and the real daemon assembly, not Linux release container images or OS power-loss recovery. Tombstone compaction, historical allocation-61, whole-repository tests and coverage remain separate work.

## 32. Startup Allocation And Permanent Fences

- Three [repository regressions](../src/sms/project_fs/repository/tests/layout_tests.rs) exercise the existing startup, session maintenance and GC paths without adding a production write path or changing the metadata layout.
- With the same seven metadata records, including a prepared upload, increasing `max_write_buffer_bytes` from 16 to 4096 leaves measured startup allocations unchanged at 42,124 bytes. Input preparation, warmup and logging are outside the measured call. This records current-thread Rust allocations, not peak RSS or native RocksDB allocations; it closes the historical allocation-61 measurement gap without rewriting old reports.
- Startup validates more than one page of tombstones with requests bounded at 128 entries and no whole-prefix scan. An invalid key after the full pages still produces `DataLoss`; both successful and rejected validation preserve the complete metadata snapshot.
- After abort, content deletion and session-result expiry, reopening real RocksDB returns `NotFound` for the forgotten session but still rejects its old ID with `AlreadyExists`. Two repeated late uploads are reclaimed without publishing the path or removing its `DELETING` fence. A fresh ID can still begin at that path.

All three new tests passed. The scoped allocation checklist has one measured pair and no pending item. A logical tombstone is a permanent exact ID fence, not an expired session result: retention expiry and successful remote DELETE do not authorize its removal. This batch does not implement tombstone compression; RocksDB physical compaction is a separate storage operation and cannot replace the fence.

## 33. Upload Error Boundary

Package-wide validation exposed a direct `tonic::Status` dependency in shared upload storage, rejected by the existing [architecture boundary test](../tests/architecture_boundaries.rs). [Storage](../src/storage/content/upload.rs) now returns a transport-independent `UploadError`; the [SMS adapter](../src/sms/project_fs/upload_backend.rs) alone maps it to RPC status.

Invalid input, size limits, backend unavailability, missing objects, absent verified checksums and metadata mismatches retain their previous public status codes and complete messages. [Mapping tests](../src/sms/project_fs/uploads_tests.rs) assert all six categories, including signing and verification failures. Storage and live RustFS tests now assert typed storage errors; the architecture test is unchanged. No dependency or lockfile change is needed.

## 34. Closeout Verification Scope

The frontend transfer and browser suites passed all 26 cases. Current Vitest V8 statement coverage covers exactly these four files, not the whole frontend or repository:

| Source | Statements |
| --- | --- |
| `project-fs-transfer.ts` | 91.20% |
| `project-fs.ts` | 95.65% |
| `ProjectFsBrowser.tsx` | 74.34% |
| `ProjectFsDialog.tsx` | 85.71% |
| Combined | 82.14% (230/280) |

Combined line coverage is 88.42%, branch coverage 83.17% and function coverage 77.92%. No coverage threshold has been introduced or inferred. Live AI tests that return early unless explicitly enabled do not constitute remote-provider acceptance.

On native macOS, `bash scripts/cargo.sh test --locked -p spear-next --features sms-rustfs --lib --bins --tests --no-fail-fast -- --nocapture --test-threads=4` completed successfully: 52 Cargo test targets, 1,375 passed, zero failed and six existing ignored cases. The library contributed 1,216 passed and two ignored. Counts exclude nested child-test summaries to avoid duplication. This validates the current package with default features plus `sms-rustfs`, not every workspace package, backend, platform or release image.

A separate explicit `--include-ignored` run passed 159 related library cases, the unchanged architecture guard, the live immutable RustFS upload test and the real SMS/two-Spearlet daemon test, with none ignored. It includes both opt-in ProjectFS library tests for S3 isolation and cross-process writes. Native daemon acceptance does not substitute for the Linux-binary/WasmEdge prerequisites of the separate container-connectivity test.

The independent RustFS BlobStore lifecycle test also passed when explicitly enabled, covering round-trip bytes, reference retention, pinning and deletion in an isolated bucket. Thus five of the six cases ignored by the package-wide command were subsequently exercised; only the Linux container-connectivity test remains unverified here.

`cargo-llvm-cov 0.8.5` ran the same 159 selected library cases successfully with default features plus `sms-rustfs`. Selected production-file line coverage is shown below; this is not whole-repository coverage or coverage from the daemon integration binary.

| Source | Covered Lines | Line Coverage |
| --- | --- | --- |
| `sms/project_fs/repository/layout.rs` | 83/85 | 97.65% |
| `sms/project_fs/repository/sessions.rs` | 205/213 | 96.24% |
| `sms/project_fs/sessions.rs` | 207/223 | 92.83% |
| `sms/project_fs/session_commit.rs` | 113/121 | 93.39% |
| `sms/project_fs/uploads.rs` | 109/115 | 94.78% |
| `storage/content/upload.rs` | 134/135 | 99.26% |
| `spearlet/task_files/runtime.rs` | 190/193 | 98.45% |
| `spearlet/task_files/write.rs` | 192/213 | 90.14% |

The initial coverage build was stopped before the error-boundary correction; only the completed corrected-source run supplies these measurements. Logical tombstone compression, Linux release-image acceptance and other feature/platform matrices remain outside the completed work. Dependencies, lockfiles and user data are unchanged.

## 35. Unified Image Configuration

The [unified image](../deploy/docker/spear/Dockerfile) previously relied on Cargo defaults for WasmEdge and disabled RocksDB/S3 features for Wasmi. Both selections now explicitly use `--no-default-features` with the requested backend and `rocksdb,sms-rustfs`, matching SMS's durable metadata and direct-upload requirements. Its non-root runtime now has writable data/model/log directories and `/var/lib/spear` as its working directory; no existing volumes are moved or removed.

Three [build contract regressions](../tests/docker_image_contracts.rs) passed. They execute the actual Dockerfile shell branches for both valid backends and invalid input, checking complete argument/error output. Docker BuildKit's `--check` also completed with no warnings. This batch changes deployment configuration only, not the write protocol, content identity or tombstone retention.

The first Linux ARM64 Wasmi build successfully compiled Web Admin and Web Console, then stopped while fetching `aead 0.5.2` from crates.io: TLS validation reported `unable to get local issuer certificate`. That attempt produced no runtime image and used no TLS bypass or alternate dependency source. Subsequent progress is recorded below. The [deployment guide](./docker-local-guide-en.md#unified-image-storage) documents the corrected image contract and persistent-volume location.

## 36. Trusted Build Certificates

The download failure was traced to an enterprise gateway certificate chain: the host trusted its root CA, while the Rust builder did not. Exporting the already trusted public root from the host trust store and verifying it restored a successful TLS-verified request from the unchanged builder image to the original crates.io URL.

The unified Dockerfile now accepts an optional `cargo_ca` BuildKit secret. It combines that CA with the normal image trust bundle inside a tmpfs mount and sets `CARGO_HTTP_CAINFO` only during Cargo compilation. The CA is not committed, stored in a layer or installed into the runtime. Without the secret, normal trust behavior is unchanged. No dependency source, dependency version or lockfile was changed; verification is never disabled.

Cargo concurrency defaults to two jobs for memory-constrained local builders and remains configurable through `CARGO_BUILD_JOBS`. The three existing build contract tests passed again, and BuildKit validation completed without warnings. The [secure-build instructions](./docker-local-guide-en.md#corporate-cargo-ca) describe the secret's scope and limitations.

The trusted Linux ARM64 Wasmi `runtime` build completed successfully and produced the local image `spear-projectfs:closeout-20261231` (`sha256:aa0dd22ed68382b67b34e9cb900d7592b88ec1896a0b90819c144979e5e5e996`). Its runtime identity is `10001:10001` and its working directory is `/var/lib/spear`.

## 37. Linux Runtime Acceptance

The built image ran one SMS and two Spearlet containers with an isolated RustFS bucket and network. The [existing Wasm guests](../tests/common/project_fs_guest.rs) were reused unchanged, registered through the public object/task APIs, and invoked through each worker's public HTTP API after both assigned replicas became ready.

- Seed bytes `00 ff 0d 0a` were preserved exactly; returning without closing `/never` did not publish it.
- Two concurrent appends opened the same base before `/shared` was renamed to `/renamed`. Close results were `[-116, 0]`: one Linux `ESTALE`, one success. The observed final bytes were `00 ff 0d 0a 42`; the stable node ID survived the rename and `content_revision` was exactly 2.
- After SIGKILL and restart of the same SMS container, both the complete entry and file bytes were unchanged, and `/never` remained absent.
- All three application containers ran as UID 10001 with a writable `/var/lib/spear`. No build CA mount or `CARGO_HTTP_CAINFO` setting remained in the runtime. Graceful stops exited with code 0.

The first acceptance attempt used stale host addresses after Docker reassigned dynamic ports on restart. The fixture was corrected to query the new mappings; service code, data assertions and timeouts were unchanged. The corrected run passed. Only this run's containers/network were removed; no existing user containers or volumes were touched.

This closes the observed TLS build blocker and Linux ARM64/Wasmi runtime acceptance gap. Linux x86_64, WasmEdge and the Node/llama image variants were not exercised here. Permanent tombstone semantics remain unchanged; logical tombstone compression is not implemented.

## 38. Repeatable E2E Organization

The temporary image acceptance is now represented by a repository [Rust test target](../tests/project_fs_image_e2e.rs), sharing the [public clients](../tests/common/project_fs_client.rs), [Wasm guest](../tests/common/project_fs_guest.rs) and [business scenario](../tests/common/project_fs_scenario.rs) with the native daemon test. Only launch, restart and cleanup differ. No second implementation of write behavior or production API was added.

[The E2E guide](./e2e-testing-en.md) defines storage, native-process and release-image suites and explicit legacy deployment suites. `make e2e` defaults to isolated storage and native-process validation; `make e2e-image E2E_IMAGE=...` validates a local Linux runtime image. Dispatcher regressions check feature selection, invalid inputs, Docker availability and error propagation through log capture.

The [CI workflow](../.github/workflows/e2e.yaml) builds the Wasmi ARM64 runtime and runs these suites without pushing or deploying it. Image failures retain per-container diagnostics and unwind cleanup; normal cleanup checks owned resource deletion. Adding the workflow does not configure branch protection or prove that a remote CI run has already succeeded.

## 39. Legacy E2E Isolation

Mounted-binary connectivity now shares the image resource owner, with unique networks, random ports, read-only binary mounts and bounded structured health/registration assertions. Missing Linux binaries or Docker is a failure, not a silent skip. The wrapper no longer removes fixed-name containers or networks.

Compose acceptance layers a test-only override over the existing topology, runs a prebuilt unified image under a generated project, and preserves object lifecycle and credential restart/delete checks. Cleanup records diagnostics, handles EXIT/INT/TERM and removes only that project's resources; cleanup errors cannot turn a successful test green. The developer Compose configuration and user data are unchanged. Both entrances use the common dispatcher and are explicitly included in the ARM64/Wasmi CI job.

Local mounted ARM64 binaries and isolated Compose acceptance passed. Script contracts cover foreign inherited project settings, refreshed restart ports, partial startup failure, termination, cleanup failure and primary-error preservation. Other architectures/backends and remote CI execution remain outside this local verification.

## 40. Single-Handle Abort Retry

Single-handle cancellation now separates local I/O shutdown from confirmed remote cleanup. The [runtime](../src/spearlet/task_files/runtime.rs) stops writes/closes and releases its buffer ownership immediately, but retains the existing trusted Write entry when AbortWrite fails or its future is dropped. Local `Aborted` does not assert durable SMS `ABORTED`.

The [client](../src/spearlet/task_files.rs) removes the entry only after AbortWrite confirms a terminal outcome; failure remains an error. A reconstructed client with the same endpoint, Task and execution retries that same write control, not read Abort. Owner cleanup can take over using the existing Project identities. Committed files are never undone.

Retained entries hold the existing global/per-owner permits and obey 300-second idle and 3600-second absolute limits. Sweeping does not immediately discard an entry merely because its cancellation token is set. Detached byte clones retain their independent memory reservation until released. These are bounded, process-local retry identities, not durable retry delivery or automatic background RPCs; after local expiry/process exit, remote leases and owner cleanup remain responsible for unfinished sessions.

Verification: 24 scoped runtime/RPC tests plus the unchanged depth and architecture regressions passed. [Lifecycle tests](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) cover rejected cancellation, dropped futures, reconstructed clients and owner takeover of a prepared append. [Maintenance tests](../src/spearlet/task_files/maintenance_tests.rs) cover I/O fencing, identity checks, sweeps, permit bounds and detached bytes. The original failing regression is preserved in the test evidence. Coverage, live RustFS and the full feature matrix were not rerun for this fix.

## 41. Missing Browser Write Sessions

The [transfer coordinator](../web-admin/src/api/project-fs-transfer.ts) preserves the control API error as the pending write's `cause`. An HTTP 404 indicates that the session is unavailable, not that publication succeeded, failed or was rolled back. Authentication, authorization, network and other server failures do not enable missing-session dismissal.

The [browser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) retains the same pending write after Status or Abort reports 404 and shows equivalent English/Chinese unknown-result guidance. Only the explicit acknowledgement button clears the local pending reference and retry closure, refreshes the directory and re-enables browsing. It sends no Begin, PUT, Commit or Abort request, does not replay append and does not undo published content. The unknown-result warning remains after acknowledgement; inspect the current file before another upload or append. Refreshing metadata alone cannot establish an old write's outcome.

Same-ID retry and cancellation remain available before acknowledgement. If the session becomes queryable again, a committed historical result resolves the pending write without uploading again. Unmount still cancels unfinished work, but does not cancel a write already dismissed locally.

Verification: 37 tests across the real transfer adapter and rendered browser passed, including missing Status/Abort, explicit acknowledgement, directory refresh, unchanged append call counts, permission/server-error distinctions, restored queryability and bilingual messages. The 26 scoped Rust regressions were rerun and passed in this batch. Frontend typechecking, changed-file lint and whitespace checks passed. No new coverage measurement, live RustFS acceptance or full feature-matrix run is claimed.

## 42. Lock Planning And Guard Layers

[LockPlanner](../src/sms/project_fs/lock_plan.rs) depends only on the shared repository and `max_depth`, discovering complete resource sets from metadata. It permits metadata IO but performs no authorization, upload, mutation or lock acquisition, and never holds the entire `ProjectFileSystem`. [coordination](../src/sms/project_fs/coordination.rs) retains the short facade entrypoint for speculative discovery, ordered acquisition, guarded rediscovery and whole-set release/retry, still limited to eight attempts.

[DomainLocks](../src/sms/project_fs/domain_locks.rs) handles only total-order acquisition, RAII release and keyed-entry reclamation, replacing the old `MutationCoordinator` name. There is no compatibility alias, second lock registry or Project-wide mutex. `Session` and `MaintainSession` explicitly distinguish WriteQuota intent without changing resource sets.

[PublicationGuards](../src/sms/project_fs/repository.rs) has named `_membership`, `_domains` and `_task_access` fields; underscores indicate ownership without reads. Field order preserves the tuple's destruction order. The existing publication worker receives the whole value without early destructuring. Membership, domain locks and the Task lease remain held until native publication finishes even when the request is cancelled.

[Namespace planning tests](../src/sms/project_fs/lock_plan_tests.rs) and [session planning tests](../src/sms/project_fs/lock_plan_session_tests.rs) assert exact resources and modes, including partial failure sets, append's two-content protection, same-ID retry, moved parents, maintenance quota and terminal sessions. [Publication tests](../src/sms/project_fs/repository/tests/publication_tests.rs) strengthen cancellation retention for all three guards; [architecture checks](../tests/architecture_boundaries.rs) prevent planner-to-facade and lock-to-repository dependencies. See the [B3 implementation record](project-filesystem-refactor-plan-en.md#b3-extract-planning-and-make-guard-ownership-explicit) for results and unverified scope.

## 43. Pure WriteSession State Rules

[WriteSession](../src/sms/project_fs/write_session.rs) exposes `prepare`, `renew` and `abort` with explicit time, epoch and required limits, returning a new session without reading the clock, accessing repositories or mutating the original. Prepare preserves validation order: liveness/epoch, upload specification, append total length, frozen equality, then deadline calculation. Renew uses `max(previous deadline, min(now + idle, max deadline))`, never shortening a lease, exceeding its absolute deadline or reviving an expired session. Deadline overflow still fails before clamping to max.

Abort requires neither a live lease nor the current epoch. Active sessions become ABORTED with a result-retention deadline; every terminal state remains intact, including COMMITTED's historical node/path. Retries do not refresh retention. [change_write](../src/sms/project_fs/writes/mod.rs) retains membership/Task/domain guards, loading and owner checks, Prepare/Renew authorization and epoch reads, atomic save and guard transfer. Terminal Abort returns directly without another write. The original owner can still query Status or Abort after Task deletion.

[types.rs](../src/sms/project_fs/types.rs) groups `FsAccessContext`, `FileInfo` and `DirectoryPage`, removing model/read-handle dependencies on facade-owned data types. Fields, serde attributes, response JSON and durable formats are unchanged, with no old-path re-export. Begin target resolution, Commit HEAD/revalidation and GC claims remain IO use cases. This batch preserves existing `tonic::Status` errors rather than expanding into a repository-wide error migration.

[Pure rule tests](../src/sms/project_fs/write_session_tests.rs) cover all six states, frozen specifications, deadlines and unchanged inputs on failure. [Format tests](../src/sms/project_fs/write_session_format_tests.rs) verify complete JSON, escaping and rejection of unknown fields. [Repository boundary tests](../src/sms/project_fs/repository/tests/session_transitions.rs) verify authorization precedence, complete session/pin preservation after rejected publication and idempotent cleanup after Task deletion. [Architecture checks](../tests/architecture_boundaries.rs) prohibit direct facade, repository, clock and IO dependencies from pure rules. See the [B4 implementation record](project-filesystem-refactor-plan-en.md#b4-extract-state-rules-and-preserve-io-ordering) for results.

## 44. Use-Case Ownership And Read Lifetimes

B5 groups existing use cases without introducing forwarding services or a second execution path:

| Module | Responsibility |
| --- | --- |
| [service.rs](../src/sms/project_fs/service.rs) | Shared dependency assembly, trusted identity, authorization and settings |
| [reads.rs](../src/sms/project_fs/reads.rs) | Open/read, owner-scoped abort, idempotent close and handle expiry |
| [directories.rs](../src/sms/project_fs/directories.rs) | Stat/list and namespace mutations |
| [writes/mod.rs](../src/sms/project_fs/writes/mod.rs) | Begin, Prepare/Renew/Abort orchestration, Status and append-base reads |
| [writes/commit.rs](../src/sms/project_fs/writes/commit.rs) | Unlocked HEAD, guarded revalidation and atomic publication |
| [writes/uploads.rs](../src/sms/project_fs/writes/uploads.rs) | Persist Prepare before signing a bounded ticket; verify uploaded objects |
| [writes/maintenance.rs](../src/sms/project_fs/writes/maintenance.rs) | Session expiry, retained-result cleanup and owner cleanup |
| [upload_backend.rs](../src/sms/project_fs/upload_backend.rs) | Configure the existing S3UploadStore and map upload errors; no facade dependency |
| [maintenance.rs](../src/sms/project_fs/maintenance.rs) | Recovery/expiry, guarded protection and DELETING claims, then unlocked remote DELETE |
| [types.rs](../src/sms/project_fs/types.rs) | Identity and return records, including OpenFile, plus node-to-FileInfo conversion |

Three read lifetimes remain distinct. The opened snapshot fixes node identity, content and FileInfo; rename does not rewrite that snapshot. An active handle protects its original content from GC, but reads still check current node existence and Task access. Closing releases that protection immediately and retains only the original result for retry. Repeated close does not extend retention, republish metadata or reauthorize the deleted Task; it still checks owner and expiry. A retained result is not permission to read again. Expiry uses try_lock and does not block an in-flight read holding its state.

The repository remains one ProjectFsRepository with one KV and one shared recovery barrier. [queries.rs](../src/sms/project_fs/repository/queries.rs) and [paths.rs](../src/sms/project_fs/repository/paths.rs) read through admitted value/page operations. [mutations.rs](../src/sms/project_fs/repository/mutations.rs), [sessions.rs](../src/sms/project_fs/repository/sessions.rs) and [protections.rs](../src/sms/project_fs/repository/protections.rs) build domain batches. [publication.rs](../src/sms/project_fs/repository/publication.rs) alone accesses native KV for sync, reads and detached atomic publication. Queries cannot bypass uncertain-outcome recovery; node/index/reference/session/pin changes retain their cross-record batch boundary and transferred guards.

Five [lifecycle regressions](../src/sms/project_fs/repository/tests/read_lifecycle.rs) cover moved snapshots, deleted nodes and Tasks, paused-read expiry, protection release and uncertain-publication recovery. Two [architecture checks](../tests/common/project_fs_layers.rs) constrain method ownership and native KV access. Existing append pins, conflicts, historical COMMITTED results, quotas, late PUT and guard-retention tests remain enabled.

Earlier sections and coverage tables describe their original execution dates and physical paths. Their links now lead to current modules; historical percentages are not measurements of this layout. B5 does not implement tombstone compaction, change retention/quota/schema, or unify read handles with durable write sessions.

## 45. Spearlet Ownership And Browser Transfer Lifetimes

B6 names the [runtime](../src/spearlet/task_files/runtime.rs) types ExecutionFileOwner, WriteAdmission, LocalWriteSession and LocalWriteState. These are local resource types, not filesystem permission owners or the SMS durable WriteState; no compatibility aliases remain.

| Resource | Ownership And Release |
| --- | --- |
| ExecutionFileOwner | Shared by short-lived clients for one endpoint/Task/execution. Its cancellation fence and pending Project cleanup identities survive client recreation within the existing retention window. |
| WriteAdmission | Both owner and global permits follow opening, the local session and asynchronous OpenCleanup. Defaults remain 32 per owner and 256 globally, bounded by configured runtime capacity. |
| LocalWriteSession | Registry and in-flight operations share the same Arc; removal stops local IO but does not release permits while another session reference lives. COMMITTED continues to occupy admission until removal/expiry and final reference release. |
| Buffer / Frozen bytes | Actual-byte reservation moves into Bytes on freeze. Registry removal and COMMITTED state do not release budget while an HTTP body clone still owns bytes; the final bytes owner releases it. No second full-size copy is introduced. |
| OpenCleanup | Still lives in write.rs and owns known-handle best-effort AbortWrite plus admission until cleanup finishes. Unknown Begin outcomes expire remotely. |
| Append assembly | [load_append_base](../src/spearlet/task_files/append.rs) validates size/chunk, reads the original pinned ranges and renews the remote lease. It remains inside the caller's fixed opening deadline, which renewal cannot extend. |

[useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts) owns the AbortController, pending same-ID retry closure, disposal and late-response isolation. Its phases are idle/transferring/committing/resolving; progress is a byte count and notices are structured values, without translation or query dependencies. Synchronous admission prevents two operations before React rerenders. Changing project or unmounting cancels the old lifetime; a late pending result is cleaned up under its original Project/write ID without updating the new lifetime.

[ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) keeps directory queries, metadata mutations, dialogs, translation and download URL ownership. A mounted retry exposes Cancel transfer from the transferring phase even before the first PUT progress callback; the button disappears once publication is being confirmed. Abort failure retains pending identity. Only acknowledged missing-session dismissal drops local tracking without another remote operation.

The hook calls the existing [API coordinator](../web-admin/src/api/project-fs-transfer.ts), never implementing Begin/PUT/Commit again. Retry retains the same frozen Blob, specification and write ID, with a new caller signal. Signed PUT still uses the ticket URL directly, omits administrator credentials and rejects redirects; cancellation cannot roll back published content.

[Local lifetime tests](../src/spearlet/task_files/tests.rs) distinguish committed admission from final-byte reservation and validate empty append inputs without allocation/RPC. [Hook tests](../web-admin/src/features/projects/useProjectFsTransfer.test.ts) cover numeric phases, synchronous duplicate calls, mounted retry cancellation, disposal, project changes, late downloads and missing-session dismissal. [Rendered browser tests](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx) retain the real coordinator and test retry cancellation in both languages. Existing 32-owner/global admission, pending-open deadline, owner cleanup and byte-budget regressions stay enabled.

## 46. B7 Verification Boundaries

The [B7 ledger](project-filesystem-acceptance-2027-01-02-en.md) separates default capability rejection, direct-upload success, full package regression, native SDK, frontend V8 and isolated native/image/Compose acceptance. Both Wasm feature lanes preserve return/trap cleanup tests; unavailable uploads map through the existing ABI to EIO without restoring a second write path.

The [coverage entrypoint](../scripts/coverage.sh) pins cargo-llvm-cov 0.8.5. Each sequential lane clears workspace instrumentation and profiles while retaining dependency caches and prior reports, then collects once. Feature selection belongs to collection; report-only calls read the same artifacts and export JSON, LCOV and HTML. Earlier mixed-profile and profile-only exports are not independent baselines because old binary maps can contaminate denominators. Test-only paths are excluded at export, not execution. ProjectFS-filtered coverage is not whole-repository coverage, regions are not branches, and harness results do not certify daemon or guest source coverage.

The current-source Linux ARM64 runtime passed same-base append conflict, stable identity after rename and SMS restart recovery. Compose independently passed object lifecycle and encrypted credential recovery, then cleaned up its owned resources. Active coverage CI and percentage gates remain undeployed; WasmEdge and guest/daemon instrumentation are explicitly unmeasured.
