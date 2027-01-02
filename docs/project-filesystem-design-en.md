# Project Virtual Filesystem Design

> Distributed-write update: the original SMS-buffer architecture and validation results below are historical, not current acceptance claims. Durable controls, browser direct uploads and the shared Spearlet write runtime are connected; old server byte transports and buffers are removed. See [the RocksDB redesign](project-filesystem-distributed-write-en.md) and [current controls](project-filesystem-api-en.md) for current behavior and unfinished validation.

> Current storage supports RocksDB (persistent) and Memory (volatile). References here to Sled/evmap, the old factory and legacy environment variables are historical, not executable configuration. See [backend consolidation](storage-backend-cleanup-en.md) for current commands, data protection and validation limits.

Status: runtime entry points, legacy grant retirement, and indexed metadata are implemented. Current validation covers RocksDB metadata durability, Memory visibility/abort behavior, and isolated RustFS/S3 acceptance through the production content adapter. Remaining limits are recorded in [backend validation](./project-filesystem-validation-en.md) and [indexed metadata](./project-filesystem-indexes-en.md). Current APIs are documented in [ProjectFS Transport](./project-filesystem-api-en.md). [Chinese version](./project-filesystem-design-zh.md).

The nine foundation tests and fourteen new service tests pass. SMS now owns a singleton file service, directory operations, bounded write handles, explicit close, Project deletion protection, and background reclamation. Typed RPC, admin HTTP, the Project browser, MCP, both Wasm engines, and C/Rust SDKs are connected; see the [API contract](./project-filesystem-api-en.md). Existing Objects remain unchanged. Old grant creation and read RPCs are removed; legacy list/revoke remains, and SMS blocks independent FS access until revocation. Separate live RustFS/S3 acceptance and RocksDB abrupt-exit validation now pass; they do not certify physical power-loss recovery or every S3 provider.

## 1. Agreed Direction

- Each Project has an independent virtual filesystem rooted at `/`, without the `/files` prefix.
- All current and future directly owned Tasks share it; parent, child, and sibling Projects do not inherit access. The Project hierarchy is not the file directory hierarchy.
- Separate it completely from existing Spear Objects: no Object records, Object picker dependency, or `project_file` consumers. Infrastructure may be shared, but data namespaces and lifecycles remain independent.
- Keep metadata in the existing KV, with one key per node. Do not introduce SQLite/PostgreSQL or store the entire tree in one value.
- Support browsing, upload, download, directory management, and Agent reads, creation, whole-file replacement, and append.
- Writes modify an in-memory buffer only. Its maximum size is configurable; exceeding it returns an error, without growing beyond the limit or spilling to disk.
- Upload and publish only on explicit close of a write FD. Do not add `flush` or a separate `commit` API; closing a read FD does not write.
- Abnormal termination and automatic FD cleanup do not submit unclosed writes.
- No persistent chunked files, random overwrites, or full POSIX support in the first version; do not build a general-purpose distributed filesystem.

This supersedes the earlier first-version suggestions of whole-tree KV snapshots, temporary disk staging, separate flush/commit, and persistent segmented append.

## 2. Architecture And Responsibilities

```text
Project admin UI / core MCP / Wasm hostcalls
                      |
           ProjectFileSystem service
       paths, authorization, handles, close
               /                 \
    ProjectFsRepository       Content adapter
        Existing KV           OpenDAL Local / S3
```

`ProjectFsRepository` is a directory-metadata code module, not a new database. Management and trusted Task APIs share domain logic but use different identity entry points. SMS resolves the Task's Project from authoritative task state; models and guests do not provide Project IDs or content storage keys.

The content layer uses the shared content-store abstraction and the production OpenDAL adapters for local and S3-style storage. It is unrelated to Spear Objects and handles byte storage, not directories, permissions, native append, or file-version transactions. Existing Objects backends are not refactored for this design.

The first version has one SMS writer and multiple Spearlet clients. SMS owns write handles and in-memory buffers; Spearlet reuses execution FD ownership/cancellation and forwards operations to SMS without retaining another complete file buffer.

## 3. Namespace And Directory Behavior

```text
/
|-- docs/
|   `-- intro.md
`-- notes.txt
```

Recommended contract:

- Paths are absolute and case-sensitive. The root is an implicit directory that cannot be deleted or moved.
- `list("/")` returns direct children of the root; `list("/docs")` returns direct children of that directory, without recursion. Pagination cursors are separate from directory paths; pages are not a snapshot across concurrent changes.
- `stat` identifies files and directories. Reading/opening a directory returns `EISDIR`; listing a file returns `ENOTDIR`.
- Directories accept one trailing `/`; a trailing slash on a file produces a directory-type error. Reject `.`, `..`, repeated separators, and NUL. Do not URL-decode paths or concatenate them into host paths.
- Initially retain names of 1-128 ASCII letters, digits, dots, underscores, and hyphens, excluding the names `.` and `..`; bound directory depth and total path length.
- Files and directories share a sibling-name namespace. Moves must not overwrite an existing target, cross Projects, or create cycles.
- Only empty directories can be deleted; no implicit recursive deletion. Moves and renames update the target node, not all descendants.

This namespace is not an operating-system mount. Ordinary `std::fs`, libc, WASI, and shell file operations do not automatically use it.

## 4. Metadata And Content Layout

Proposed KV key:

```text
project:fs:node:<project_id>:<node_id>
```

Internal nodes use serde JSON with `schema_version`; transport messages are independent of the KV format. Field responsibilities follow (the Rust identity field is `id`, and timestamp fields end in `_at_ms`):

| Field | Meaning |
| --- | --- |
| `schema_version` | Persistent record format version |
| `node_id` | Stable node identity, never reused after deletion |
| `parent_id` | Parent directory ID; empty means a child of the virtual root |
| `name` | Single name, not a stored full path |
| `kind` | directory / file; enforce field constraints in implementation |
| `revision` | Node mutation version for concurrency checks |
| `content_revision` | Content version; absent for directories |
| `content_key`, `size`, `content_type` | File-only fields; content references are not Spear Objects |
| `created_at`, `updated_at` | Creation and modification timestamps |
| `last_commit_id` | Identity of the latest successful content submission, assisting duplicate-close detection |

The [indexed metadata implementation](project-filesystem-indexes-en.md) replaces the original in-memory tree reconstruction with node point lookups and persistent `(parent_id, name)` indexes. Counts and current content references are indexed too, and published atomically with the authoritative node. Startup validates duplicate names, orphan parents, cycles, depth and index consistency in bounded pages; corrupt data must not become an empty directory or grant access.

Content uses an independent directory or bucket/prefix, for example `project-fs/<project_id>/content/<content_id>`. Each publication uses a new content key rather than overwriting the current version. User paths are unrelated to storage keys.

Coordinate mutations by file identity, sibling name, shared ancestors, quota and content identity; independent files within one Project can publish concurrently. Upload holds no metadata guards. Creating, renaming, moving a node, or deleting an empty directory changes one node key and its corresponding indexes in one batch, without rewriting descendants. Project deletion retains existing membership coordination and must also reject a nonempty filesystem or active write handles, preventing close from resurrecting a deleted Project. See [coordination implementation](./project-filesystem-distributed-write-en.md#19-p1-domain-coordination).

The [KvStore](../src/storage/kv.rs) now provides a bounded mixed `apply_atomic` batch, not generic CAS or cross-store transactions. Its older default `batch_put` still writes entries individually and is not used for filesystem publication. Sled confirms the native batch with a flush; RocksDB uses synchronous WAL; memory/evmap remain explicitly volatile. Unknown acknowledgements require a successful `sync` barrier before subsequent metadata access, and GC also confirms prior writes. Owned membership/Task/domain guards survive request cancellation until native publication finishes. In-process locks do not support multiple SMS writers.

## 5. Write Handles, Buffers, And Append

The following describes the still-active byte-write API. Internal durable sessions,
policy epochs, upload/append pins and GC claims now exist, but distributed commit and
transport wiring remain pending. Project deletion also rejects active durable sessions.
See [P2 foundations](project-filesystem-distributed-write-en.md#20-p2-session-and-gc-foundations).

Distinguish write modes explicitly rather than claiming equivalence to all POSIX flags:

| Mode | Open behavior |
| --- | --- |
| Create | Target must not exist; start with an empty buffer and recheck name conflicts at close |
| Whole-file replacement | Target must be an existing file; start empty and keep the old content visible until submission |
| Append | Target must be an existing file; load all content from one definite version into the initial buffer and append writes at its end |

A write handle retains its trusted owner, Project/node identity or create target, base version, handle ID, close operation ID, buffer, and state. Create targets use a stable parent directory ID. Recheck deleted parents/files and changed permissions at publication. Initial writes are sequential, without random overwrites; read FDs retain seek/pread.

`max_write_buffer_bytes` limits the complete logical file in one handle, not one write call. Append includes existing content; reject append-open when the original file already exceeds the limit. Reads are not constrained by this write-buffer limit.

If a write would exceed the limit, reject the entire call: no partial write, length change, or cursor advance. Wasm returns `EFBIG`; MCP reports an explicit size-limit error. Use checked arithmetic and quota checks before allocation/copy; concurrent growth must reserve quota atomically. Do not preallocate the maximum capacity for every FD.

Also limit active write handles and aggregate buffer usage. This quota is not an exact process-RSS limit: serialization and upload libraries may allocate additional memory. Avoid unnecessary full-buffer copies and measure actual resource usage.

Append in this version uploads the entire resulting file on close, without native storage append. It suits bounded notes, configuration, and Agent artifacts, not frequent appends to large files. Close-time submission batches writes within a handle but does not eliminate whole-file rewrite cost.

## 6. Close Is The Submission Boundary

```text
OPEN --write--> OPEN --explicit close--> CLOSING --> CLOSED
  |                                       |
  `--cancel/expiry--> ABORTED               `--> failed or outcome unknown
```

Closing a write FD:

1. Serialize operations on the handle, freeze the buffer, and prevent concurrent writes or duplicate independent submissions.
2. Precheck identity, permissions, and version; upload content to a key dedicated to this operation.
3. Acquire membership, per-Task access (for Task callers), and ordered domain guards; revalidate their discovered resource set, Project, parent/file identity, write permission, name, and base content version.
4. Atomically save the file node's content reference, size, versions, close operation ID, and changed indexes. This batch switches visibility; retain Task access through publication.
5. Release buffer and FD after success; handle failure or unknown outcomes as below.

Other handles see old content before close; newly created files are invisible. Closing a read FD only releases resources. Even when close uses multipart upload, it produces one content object, not a persistent chunk manifest.

### Failure, Retry, And Cancellation

- When two writers modify the same base `content_revision`, only one can publish; the other receives a conflict. Do not merge automatically or replay append against the latest version.
- Rename and ancestor movement do not change the content baseline. Close uses the stable file ID and preserves the latest name/parent; deletion followed by recreation never rebinds an old writer. See [distributed-write implementation progress](project-filesystem-distributed-write-en.md).
- A definite upload failure does not publish; a definite conflict preserves the current file. A KV error does not necessarily prove that the write did not happen: distinguish definite failures from unknown outcomes.
- Network timeout does not mean submission failure. Retry with the same handle, close operation ID, and original version, without appending content again.
- Report duplicate success only with matching submission evidence; `last_commit_id` is not an unlimited history. If later changes have replaced the record, or the node has been deleted, do not guess success or replay automatically.
- While SMS remains alive, allow result lookup/retry for the same handle and configure retention. Restart does not recover unclosed memory buffers; published records allow limited result reconciliation.
- Cancellation before upload discards the buffer. During upload, prevent metadata publication that has not occurred and reclaim unreferenced content. Cancellation cannot undo an already published success.
- Abnormal execution termination and automatic FD cleanup cancel unsubmitted handles; they must not invoke close with submission side effects. Use owner checks, cancellation notifications, and handle expiry for disconnected clients.
- Configure upload/result-confirmation timeouts separately from existing short read timeouts. Serialize and test the ordering of cancellation and final publication.

After LocalFS upload, synchronize the content file and its parent directory chain before publishing and synchronizing KV; S3 uses the backend upload acknowledgement. Success guarantees still depend on the device/backend, and memory KV is not durable. These are internal barriers, not a public `flush` API.

## 7. Reads, Permissions, And Reclamation

Recommended read FDs bind file ID and the content version observed at open; range reads do not cache entire files. Rename/move does not invalidate the FD; deletion denies subsequent access, and recreating the path does not revive old FDs. Fix the content version while open to prevent mixed-version reads, but recheck Task, node, and current permissions before access.

The service implements Project Agent read-only/read-write modes, defaulting to read-only. Admin operations retain administrator authentication; Task identity does not replace service authentication. Recheck writes and final close; revoking write access cancels existing Agent writers, which remain cancelled after re-enabling access.

Failed uploads, replaced content, and deleted content require reclamation. Remove metadata references before deleting bytes; protect current node references, active read versions, uploads in progress, and submissions with unknown outcomes. Do not delete based solely on object age or reuse Objects consumers for protection.

After restart, reconcile against persistent nodes as the current-content authority. Stop affected cleanup on corrupt or unreadable metadata instead of treating it as unreferenced content. Cleanup is retryable and may conservatively retain extra bytes, but must not delete valid content.

## 8. Admin UI, MCP, And Wasm

| Entry point | Planned work |
| --- | --- |
| Project page | File list, breadcrumbs, pagination, upload, download, mkdir, rename, move, delete files/empty directories |
| core MCP | list, stat, ranged reads, create/whole-file replacement, append, directory management |
| Wasm | Directory parameter for fs_list, file/directory types for fs_stat, write/directory operations, submission on fs_close for write FDs |
| SDK | Update C/Rust low-level signatures, modes, error codes, and close-result handling guidance |

HTTP uploads, MCP writes, and Wasm share limits and submission rules; do not add another upload path bypassing the buffer limit. Downloads and reads use bounded streaming or ranges.

One MCP write/append tool call may encapsulate open, bounded transfer, and close, but reports success only after final submission. Make text/binary encoding explicit and never silently truncate JSON. Paginate large reads instead of placing unlimited file content in model context.

Wasmi and WasmEdge share the ABI. Reuse FD ownership, guest-memory checks, and cancellation. Failed writes do not partially consume data; failed guest copies do not advance read cursors. Local Spearlet FDs and SMS handles are necessary boundary adapters, not a reason to add duplicate scheduling frameworks.

UI exposes size/type, loading/error/empty states, upload and submission progress, conflicts, limit errors, and delete confirmation. Do not display a saved state after upload but before close is confirmed. No online editor or bulk directory upload in the first version.

## 9. Configuration And Unconfirmed Defaults

The following is an implemented SMS configuration example:

```toml
[project_fs]
# Per-write-handle file buffer limit / 每个写句柄的文件 buffer 上限
max_write_buffer_bytes = 16777216

[project_fs.storage]
backend = "s3"
bucket = "sms-project-fs"
prefix = "projects"
region = "us-east-1"
endpoint = "http://rustfs:9000"
allow_http = true
```

Docker Compose and Helm now default to a shared RustFS service with separate `sms-objects` and `sms-project-fs` buckets. Provisioning runs before SMS; credentials come from the AWS environment provider, not metadata. Bare SMS retains its local development default unless explicitly configured. See the [deployment guide](./docker-local-guide-en.md#sms-storage-and-permissions) for environment settings, explicit local storage, and migration precautions. Selecting a new backend does not migrate existing content.

The service enforces defaults of 16 MiB per handle, 128 MiB aggregate buffer, 256 handles (including retained results), 4096 nodes, 16 directory levels, 300-second idle expiry, 120-second upload timeout, and 300-second result retention. Individual reads/writes are limited to 64 KiB; directory pages default to 64 entries, maximum 128. Maintenance runs every `min(handle_idle_secs, 30)` seconds and releases idle locks/quotas; in-flight storage operations retain their handles until they finish. Further integration must verify:

1. Aggregate buffer quota, write-handle count, and whether fairness needs Project-level limits.
2. Node count, name/path length, directory depth, and per-RPC/page limits.
3. Read/write handle idle expiry, close timeout, close-result retention, and cleanup interval.
4. Independent content directory/bucket/prefix, compatible `object_store` version, and backend configuration.
5. The recommended read-only Agent default and explicit retirement steps for old configuration.

Validate configuration at startup. Lowering live quotas must not silently truncate existing buffers; restart-applied configuration is recommended initially.

## 10. Transition From Current Behavior

The retired [read-only implementation](./project-file-access-en.md) used `/files/<name>`, Object references, and `project_file` consumers. Runtime access now uses independent ProjectFS without implicit `/files` aliases or two parallel filesystems.

Old Object content is not copied, deleted, or translated on reads. Nonempty old bindings block ordinary FS operations at SMS authorization and instruct administrators to revoke first. Abort remains available for saved handle owners.

Revocation persists and syncs the updated bindings before releasing consumers. Retry/startup reconciliation repairs interrupted cleanup and preserves Task executable and other Object consumers. Only legacy list/revoke management remains; POST grants and all legacy runtime RPCs are removed. Empty Project deletion also removes its write-policy key.

## 11. Implementation Stages And Acceptance

Check off fully accepted stages only. Core services, per-node KV, directories, handles, typed RPC, admin HTTP, runtime adapters, and legacy retirement are implemented. Backend-specific acceptance remains incomplete.

Core tests: [handles and resources](../src/sms/project_fs/handle_tests.rs), [directories and permissions](../src/sms/project_fs/service_tests.rs), and [failure and persistence](../src/sms/project_fs/durability_tests.rs). They cover atomic write rejection, actual buffer capacity with 16/1024 limits, zero-copy freezing, same-version writer conflicts, pinned readers, revocation/expiry, upload retry, lost KV acknowledgement, and Sled reopening. Three additional [backend acceptance cases](./project-filesystem-validation-en.md) pass for live RustFS/S3, Sled process exit without destructors, and evmap visibility. RocksDB execution is blocked by missing C++ standard headers; physical power-loss injection and full chat-tool orchestration remain pending.

Eight additional [RPC tests](../src/sms/project_fs/rpc_tests.rs) and [HTTP tests](../src/sms/project_fs/http_tests.rs) pass. They exercise missing/forged identities, mode validation, owner isolation, cleanup after deleting/deleted Tasks, directory pagination, binary read/write, create/append/replace, close retry, pinned reads, and exact/over-limit transfers. HTTP tests use the real admin router, a loopback gRPC server, and isolated LocalFS.

The runtime stage adds five [MCP/host tests](../src/sms/project_fs/runtime_tests.rs) and two [real-engine write tests](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs), and updates the three original read regressions without dropping their identity, byte, cursor, or revocation checks. Both real engines pass return/trap abort-only cleanup, directory mutations, binary writes, append, and failed guest memory access. Host tests cover pinned reads, whole-call size rejection, failed-close retry without replay, owner isolation, and cleanup after Task deletion. Rust SDK compiles for the repository's `wasm32-wasip1` target; the existing WASI C compiler accepts the updated header. SDK wrapper execution is not separately measured.

Shutdown performs bounded best-effort AbortOwner after draining local work. A process loss, unavailable SMS, or lost open response can defer remote release to expiry; this is not a claim of crash-time synchronous cleanup. Generic FD cleanup does not publish.

Retirement regressions cover old gRPC paths returning `Unimplemented`, HTTP grant creation returning 405, direct RPC/HTTP migration guards, cleanup during migration, sync failure during revocation, and deletion of filesystem settings. Original Project sharing, range/EOF/binary, consumer repair, and deletion/pagination tests now use the independent FS or seeded legacy records. Explicit revocation preserves exact Object bytes and task-executable consumers; it does not import `/files` aliases. This stage's published report has 102 passing unique cases, including 15 new or updated cases.

The browser stage adds eight [transfer tests](../web-admin/src/api/project-fs-transfer.test.ts) and seven [UI tests](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx). They cover exact binary chunks, append limits/revisions, same-handle close retry, cancellation during open, read-handle cleanup, pagination/navigation, confirmed directory mutations, Agent policy failure, legacy revocation, and invalid paths. Tests execute real components and transfer logic with mocked network boundaries, not live Agent integration. Browser downloads assemble a complete Blob after bounded range requests; they do not guarantee constant memory.

An isolated SMS with memory metadata and LocalFS also passed browser Project/directory creation, binary upload, and download with exact bytes `[0,255,13,10,65]`. Dark mode at a 939-pixel viewport had no horizontal overflow or alert. Screenshot capture was unavailable, so this is not screenshot-based visual or full responsive acceptance. TypeScript, scoped ESLint, and the production admin build passed.

The transport-stage report records 75 passing cases, including 8 new cases and inherited regressions; no coverage percentage was measured. A separate `cargo check --tests --features sms-rustfs,sled` is blocked by the pre-existing immutable `configs` list in [KV integration tests](../tests/kv_storage_integration_tests.rs#L26), which is mutated under the Sled feature. The targeted Sled-enabled filesystem tests pass; this is not a claim that all repository test targets compile with Sled.

- [x] F1: Define protocol, node types, error contracts, and configuration; implement KV repository, directory indexes, path resolution, and per-Project coordination.
- [x] F2: Implement independent LocalFS/S3 content storage, file reads, directory operations, and Project deletion restrictions.
- [ ] F3: Implement bounded buffers, create/replace/append, close publication, version conflicts, duplicate close, cancellation, and content reclamation.
- [x] F4: Connect admin HTTP and file-browser UI; remove the Object picker dependency.
- [x] F5: Connect MCP, shared Wasmi/WasmEdge hostcalls, automatic FD cleanup, and C/Rust SDKs.
- [ ] F6: Complete old-binding retirement, bilingual usage documentation, actual verification, and reporting; update implementation status only after acceptance.

Add tests with each stage rather than waiting for all integration work. Acceptance priorities:

| Category | Required checks |
| --- | --- |
| Directories | Root/empty directories, pagination, duplicate names, move cycles, depth, invalid paths, rename without child rewrites, reopening persistent KV |
| Isolation | Cross-Project denial, no child inheritance, Task deletion, read-only mode, forged read/write handle identity |
| Buffers | Exact limit, one byte over, cumulative overflow, append counting original content, unchanged state on whole-call failure, concurrent aggregate quota and allocation measurements |
| Publication | Invisible before close, complete visibility after success, fixed read versions, same-version races, upload failures, KV errors and unknown outcomes |
| Lifecycle | Lost close response, duplicate close without duplicate append, cancel/publication races, execution cleanup, SMS restart, orphan and old-version reclamation |
| Entry points | HTTP upload/download, MCP text/binary, both real Wasm engines, SDK compilation, admin themes and interactions |

Validate LocalFS, in-memory fakes, and a real S3-compatible service separately. Fake success does not certify backend atomicity or durability. Preserve existing test intent instead of weakening assertions to pass.

## 12. Explicit Non-Goals

- SQLite/PostgreSQL, a new general KV framework, cross-process transactions, or multiple SMS writers.
- Object Groups, cross-Project content sharing, automatic deduplication, or implicit Object import.
- Persistent chunk manifests, compaction, high-throughput concurrent logs, random overwrite, unlimited write buffers, or disk spill.
- `flush`, a separate `commit`, automatic submission on abnormal termination, or crash recovery of unclosed buffers.
- POSIX `O_APPEND` equivalence, file locks, links, FUSE mounts, automatic WASI/libc compatibility, or complete tenant sandboxing.
