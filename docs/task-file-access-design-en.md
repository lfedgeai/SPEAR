# Task File Access Design

Status: historical proposal, superseded on 2026-12-16 by [Project file access](./project-file-access-en.md). Sections 1-12 below preserve the earlier design discussion, not the implemented contract.

The implemented version uses a mutable Project file catalog shared automatically by all direct tasks, including existing tasks. There is no `Task.files` manifest, `task_file` consumer, or separate execute-grant prerequisite. Subprojects do not inherit access. Project bindings use `project_file` consumers; revocation and regrant use distinct binding identities. See the current document for API signatures, limits, verification and deployment boundaries.

## 1. Decision and Scope

Give each task an explicit, read-only file manifest selected from objects its Project permits it to read. Expose the same virtual files through core MCP and Spear Wasm hostcalls. Both entrances use one task-scoped client and the same SMS Project authorization service.

The first version supports selecting files at task creation, listing, metadata, opening, bounded reads, seeking, and closing. An empty manifest grants no file access.

Do not introduce a general VFS plugin system, per-provider adapters, task-specific ACL tables, filesystem mounts, writable storage, or a job framework. This is a task-scoped view of existing objects, not a new storage backend.

Creation-time bindings are immutable in the first version. Changing them requires creating a new task. Status/result updates must preserve them. Live editing of bindings is future work; Project grant revocation is supported independently and denies subsequent access even through an already-open FD.

## 2. Existing Architecture

| Existing component | Reuse or required change |
| --- | --- |
| [Task protocol](../proto/sms/task.proto) | Add a typed file manifest next to `executable`, not inside `config` or `metadata`. |
| [BlobStore](../src/sms/blob_store.rs) | Keep object bytes and metadata here; add bounded range reads. Today `get_blob` returns the entire object. |
| [ObjectConsumerRepository](../src/sms/object_consumers.rs) | Add `task_file`; generalize the current single desired executable consumer to a set. |
| [CoreBuiltinProvider](../src/spearlet/mcp/builtin/core.rs) | Add a files domain beside mailbox. |
| [BuiltinToolContext](../src/spearlet/mcp/builtin/provider.rs) | Use trusted runtime task identity, never a model-supplied task ID. |
| [FdTable](../src/spearlet/execution/hostcall/fd_table.rs) | Add file descriptors to the existing table and ownership cleanup. |
| [Shared host ABI](../src/spearlet/execution/runtime/wasm/shared_host_abi.rs) | Share memory validation and results across Wasmi and WasmEdge. |
| [ObjectPickerModal](../web-admin/src/features/objects/ObjectPickerModal.tsx) | Remove the hard-coded executable filter for the new file-selection mode. |

Existing object download handlers accept an object key without task-manifest checks. Existing Wasmi and WasmEdge paths also support configured WASI preopened directories. Neither mechanism is automatically restricted by this proposal; see Section 9.

## 3. Data Model and Namespace

Add a `TaskFileBinding` message with two fields:

| Field | Meaning |
| --- | --- |
| `path` | Guest-visible absolute virtual path, for example `/files/guide.txt`. |
| `object` | Existing `TaskObjectReference`, containing the exact SMS object key. |

Add `repeated TaskFileBinding files` to `Task` and `RegisterTaskRequest`, with unused field numbers. Propagate it through task registration, snapshots, API mappers, and admin detail responses. These are proposed names, not currently available API fields.

Example creation payload fragment:

```json
{
  "project_id": "00000000-0000-4000-8000-000000000010",
  "files": [
    {"path": "/files/guide.txt", "object": {"key": "00000000-0000-4000-8000-000000000001"}},
    {"path": "/files/orders.csv", "object": {"key": "00000000-0000-4000-8000-000000000002"}}
  ]
}
```

The manifest and required project_id live in the existing task snapshot repository backed by the selected metadata KV. Permissions come from Project grants; no separate task permission repository is needed. The reverse consumer index is for deletion protection and impact queries, not read authorization. Durable storage requires a durable configured backend; an in-memory metadata KV is neither durable nor shared across SMS processes.

Namespace rules:

- First version: one virtual directory `/files` and flat file aliases beneath it. No nested directories, symlinks, host paths, URLs, or globs.
- Require valid UTF-8 and canonical `/files/<name>` paths. Reject empty names, `.`/`..`, separators inside the name, backslashes, NUL/control characters, and oversized paths.
- Compare paths case-sensitively and exactly. Do not URL-decode, resolve against a host working directory, or silently normalize traversal.
- Reject duplicate paths and duplicate object bindings within one task. The same object may be shared by different tasks.
- The UI suggests a safe alias from the original name; the server validates it independently. Conflicting names require explicit renaming.
- An executable object is not automatically readable as a file. Reading it requires an explicit binding.
- Bindings have no `read_write` flag or permission enum: inclusion declares read-only usage, subject to the Project's current `read` grant.

SMS validates the creator's task-management rights, Project existence, object existence, and the Project's `read` grant for every binding. Object-backed executables require the separate `execute` grant. Knowing an object key is not authorization. Missing objects or permissions fail creation with structured validation errors.

## 4. Architecture and Request Flow

```text
Web Admin: choose objects + aliases
                   |
     Task.files + Project grants in SMS metadata KV
                   |
            TaskFileService (SMS)
     authorize task/path, list, stat, read_range
                   |
                BlobStore

core MCP FilesBuiltinDomain ----\
                                > TaskFilesClient --> TaskFileService
Wasm fs_* --> file FD state ----/
```

`TaskFileService` is a small SMS domain service, constructed by the runtime with the existing task repository, shared ProjectAccessService, and BlobStore. Transport handlers contain no separate authorization rules and never reconstruct stores from configuration.

`TaskFilesClient` is a thin Spearlet client over the shared SMS channel, injected into the core files domain and host API. It is not another policy store. An invocation-scoped handle binds trusted task/execution identity before asynchronous work starts, so instance reuse cannot change an in-flight request's identity.

Use a small internal `TaskFileService` gRPC surface:

| Operation | Inputs beyond trusted task context | Result |
| --- | --- | --- |
| `ListTaskFiles` | `after_path`, `limit` | Sorted manifest entries with virtual path, metadata, and next cursor. |
| `StatTaskFile` | `path` | File size, content type, read-only mode, and availability. |
| `ReadTaskFile` | `path`, unsigned byte `offset`, bounded `length` | Bytes, next offset, EOF, and size. |

The internal request carries a runtime-supplied task ID; that field is not authentication. Only trusted Spearlet callers may invoke it. Do not expose arbitrary-task calls to guest or model input.

For every request, SMS loads the task definition, checks that it exists and is not deleting, resolves its project_id server-side, and resolves paths only through `Task.files`. ProjectAccessService checks the current `read` grant before any object lookup. Unknown/unbound paths return the same not-found result without revealing another object's existence; a declared but revoked binding returns access denied.

List only declared bindings still authorized by the Project, never list all objects and filter afterward. Admin detail retains revoked bindings with diagnostics. If an authorized bound object has unexpectedly disappeared, list it as unavailable and fail its stat/read explicitly; never silently drop a missing object from the manifest.

No server-side open sessions or remote FD registry are needed. Open performs authorized stat; subsequent reads are stateless range requests that recheck authorization. The local FD stores only owner, path, size, cursor, cancellation, and synchronization state.

Task materialization already provides task identity. The first version does not need another permission snapshot in `ArtifactSpec`, a second manifest in instance configuration, or a permission-distribution stream. Tasks sharing one executable still have independent access.

## 5. Core MCP Contract

Keep server ID `core`; add `FilesBuiltinDomain` alongside `MailboxBuiltinDomain`.

| Tool | Arguments | Behavior |
| --- | --- | --- |
| `files.list` | Optional `after_path`, `limit` | Lists only the current task's files. |
| `files.stat` | `path` | Returns metadata without content. |
| `files.read` | `path`, optional `offset`, `length`, `encoding` | Reads a bounded byte range. |

Do not accept `task_id`, `project_id`, `object_key`, storage credentials, or download URLs in tool arguments. Reject unknown fields. Missing trusted task identity fails closed; hiding tools is only presentation, not authorization.

Read results contain `path`, `offset`, `bytes_read`, `next_offset`, `eof`, `encoding`, and `content`. `encoding` is `utf8` or `base64`; offsets always count bytes, including for base64 results. Default to UTF-8; invalid UTF-8 or a split code point returns an explicit encoding error with a base64 retry hint. Never perform lossy decoding or claim to extract text from PDF/audio.

Apply an effective response budget before serialization, including JSON escaping, base64 expansion, and envelope overhead. Return a smaller complete page/chunk when possible, or an explicit budget error. Do not pass a file result through arbitrary string truncation that would corrupt its JSON; the existing cchat output truncation needs a structured, bounded-result integration for this domain.

File contents are untrusted tool data, not instructions. Reading through MCP may send those contents to the configured model provider; the task creation UI must state this clearly.

## 6. Wasm Hostcall Contract

Expose the following imports under the existing `spear` module. Names below define the intended API, not a claim of libc or WASI compatibility.

| Hostcall | Semantics |
| --- | --- |
| `fs_list` | Paginated listing of `/files`, returning bounded JSON metadata. |
| `fs_stat` | Path metadata using the same domain service as MCP. |
| `fs_open` | Open a path with read-only flags; return a Spear FD. |
| `fs_read` | Read bytes and advance that FD's cursor by bytes successfully delivered. |
| `fs_pread` | Read at an explicit offset without changing the cursor. |
| `fs_seek` | Set the cursor using `SET`, `CUR`, or `END`; return the new 64-bit offset via an output pointer. |
| `fs_close` | Close a file FD and cancel pending work through existing cleanup. |

ABI conventions: paths are pointer/length UTF-8; file offsets are 64-bit; buffers are pointer/capacity pairs. `fs_open` returns a nonnegative FD or negative errno. Reads return a byte count, zero for EOF/zero-length reads, or negative errno. List/stat use the existing output-length-pointer convention and `ENOSPC` with required size. Seek returns status plus output offset.

These are POSIX-like operations, not actual host FDs. Spear FDs cannot be passed to WASI/libc `read` or `close`. Provide Rust `File`/`Read`/`Seek` wrappers and explicit C SDK calls; do not imply that ordinary `fopen` works without a future WASI bridge.

Required behavior:

- Add `FdKind::File` and a small file state in a dedicated module, not file I/O logic inside `FdTable`.
- Reuse the existing FD table, but enforce instance/execution ownership and register every file FD with `HostExecutionScope`.
- Completion, failure, cancellation, and instance destruction close file FDs. A later invocation cannot reuse an earlier FD.
- Reject write/create/truncate/append flags with `EROFS`; reject unknown flags with `EINVAL`.
- Invalid or wrong-kind descriptors return `EBADF`. Validate file kind before close; never close a chat FD accidentally.
- Serialize cursor-changing operations per FD without holding the global table lock across I/O. Failed reads and guest-memory copy failures leave the cursor unchanged.
- Check pointer ranges and arithmetic before allocation or I/O; revalidate before copying. Negative offsets, overflow, and negative seek results fail. Seeking beyond EOF is allowed; reading there returns zero.
- Reads may be short; callers loop. Each request is cancellable and has a deadline. No detached file workers or new Tokio runtime.
- First version is blocking from the guest's perspective, with asynchronous host I/O. No nonblocking/epoll contract yet: explicitly reject unsupported flags and file epoll registration rather than advertising false readiness.
- Route semantics through shared host ABI helpers and mark all new imports `BothRequired` for Wasmi/WasmEdge.

Use stable Spear errno mapping for not-found, permission, bad descriptor, read-only, invalid argument, buffer bounds, timeout, cancellation, quota, and storage failure. MCP maps the same domain errors to structured tool errors rather than treating failures as empty files.

## 7. Storage and Resource Bounds

Extend `BlobStore` with `read_blob_range(key, offset, length)`. Implement bounded seek/read for local storage and an actual range request for RustFS/S3. Do not implement it as `get_blob` followed by slicing; a small read must not allocate an entire large object.

Current upload implementations assign new UUID keys. Make content immutability for a key an explicit service contract: replacement creates a new object. Metadata changes must not replace content, and neither guest nor file APIs may overwrite keys. External bucket mutation is outside this guarantee; version pinning is needed if mutable objects are introduced later.

Suggested initial server-enforced limits, to validate during implementation:

| Limit | Starting value |
| --- | --- |
| Files per task | 128 |
| Virtual path length | 256 UTF-8 bytes |
| Entries per list page | 64 |
| Open file FDs per execution | 32 |
| Bytes per host/internal read | 256 KiB |
| Default MCP read | 8 KiB, further constrained by tool output budget |
| Per-request deadline | 10 seconds, capped by remaining execution deadline |

Bound concurrent in-flight reads as well as individual chunks; enforce quotas before allocating buffers. Store settings with existing SMS/Spearlet configuration and apply the lower effective limit, not guest-provided overrides.

Initially proxy bytes through SMS. This adds a network hop and makes SMS part of the read data path, but centralizes enforcement and avoids credentials, cache eviction, and signed-URL lifetimes. Do not predownload every selected file. Add caching or direct storage reads only after measurements justify them.

## 8. Consumers, Deletion, and Readiness

Add `ObjectConsumerKind::TaskFile`, represented as `task_file`, alongside `task_executable`. For each unique `(task_id, object_key)` file binding, maintain one consumer record. An object used both as executable and file has two distinct kinds.

Generalize `desired_task_consumer` into a desired set. Diff records by `(object_key, kind, consumer_id)`, preserve creation timestamps for unchanged relationships, release removed relationships, and keep reconciliation idempotent.

Consumer records do not grant read permission. Conversely, a local open/close does not add/remove a task consumer or change BlobStore `ref_count`: a task depends on its declared files even when idle.

Project object grants maintain separate `project_object` consumers as specified by the Project proposal. Revoking a grant releases that project reference when no operations remain, but never releases task consumers automatically.

Creation must not become schedulable until its manifest and consumer set are durably established. Deleting tasks reject new file operations; an already admitted bounded read may finish, and previously returned bytes cannot be revoked. Release consumers only at finalized task deletion, not at the first cancel event.

Include selected files in dependency validation. A missing required file blocks readiness with the existing artifact-missing classification; storage unavailability is distinguished from absence. Unknown or unavailable validation must not report ready.

Important existing limitation: the current consumer check and blob deletion are separate operations, and the generic KV batch interface does not promise transactions. Merely adding `task_file` does not solve registration/deletion races or partial writes.

For an initial single-writer SMS deployment, introduce one runtime-shared object lifecycle coordination boundary covering reference validation/creation and all object deletion paths, including retention cleanup. A coarse lock is sufficient initially; no distributed lock framework is required. Reconcile task-derived consumer records before enabling deletion after restart, and fail closed if reconciliation/storage reads fail. This must also cover existing executable references, not a parallel file-only policy.

Multiple independent SMS writers require storage-level conditional/transactional coordination before claiming the same guarantee. A process-local lock or shared repository handle alone is insufficient. Do not silently advertise multi-writer safety.

## 9. Authorization and Deployment Boundary

This design enforces the allowlist at both supported access entrances, but it is not by itself a complete sandbox.

- Bind caller identity in trusted runtime code; guest input, environment variables, and model arguments cannot choose the task.
- The new SMS RPC must be reachable only by trusted infrastructure, with authenticated transport when that boundary is not already enforced. A caller-supplied task ID is not proof of authority.
- Raw object list/download APIs must remain privileged infrastructure/admin surfaces. Prevent guests and guest-controlled outbound requests from reaching them or supply separate authenticated, task-authorized access. Do not leave an unprotected raw-key fallback.
- Current raw downloads are also used for executable fetching; preserve that infrastructure workflow under the trusted boundary, not by exposing broad credentials to guest code.
- WASI preopens, native process filesystems, external MCP servers, and network tools are separate grants. Do not mount the object directory/bucket credentials into guest-visible locations. The allowlist cannot restrict a separately authorized external filesystem MCP server.
- At creation, warn that selected content becomes available to task code and, through core MCP, its model provider. This is not a secret-isolation facility.

For controlled trusted deployments, network isolation can establish the infrastructure boundary. For untrusted workloads or exposed endpoints, authenticated service access and egress isolation are release prerequisites, not optional future polish. Verify them end to end.

## 10. UI and Module Boundaries

Require a selected Project before task creation, then add an optional **Accessible Files** section separate from **Executable Object**. List only Project-readable objects for files and Project-executable objects for executable selection. Allow repeated selection/removal, show the virtual path, original name, size, and read-only label. Empty selection means no access. Selection does not copy object bytes.

Make picker purpose explicit (`task_executable` versus `task_file`); file mode must not apply executable compatibility filters. Keep the reusable picker focused on object selection; keep aliases and validation in a dedicated `TaskFilesField` component.

Task detail shows the manifest with object links. Object `Used By` shows `task_file` consumers and blocks deletion even with no running executions.

Suggested module layout, creating subfiles only when size warrants it:

| Location | Responsibility |
| --- | --- |
| `proto/sms/task.proto`, proposed `task_file.proto` | Typed bindings and three internal read operations. |
| `src/sms/task_files/` | Validation, authorization, and read service using existing repositories. |
| `src/sms/object_consumers.rs` | Task executable/file relationship set maintenance. |
| `src/spearlet/task_files.rs` | Shared SMS client and trusted scoped access handle. |
| `src/spearlet/mcp/builtin/files.rs` | MCP schemas, encoding, bounded output, and error adaptation. |
| `src/spearlet/execution/host_api/fs.rs`, `hostcall/file.rs` | Hostcalls and per-file FD state. |
| Existing Wasm shared ABI and backend bindings | Memory ABI, registration, and engine parity only. |
| Existing C/Rust SDK and task UI modules | User-facing wrappers and selection UX. |

Do not put file I/O into AiEngine, build a second FD table, duplicate authorization between adapters, or store per-task permissions in a shared executable artifact.

## 11. Delivery and Verification

All implementation phases below are pending. This document does not mark any runtime behavior as implemented.

Project P1 foundation is implemented; P2 object authorization is still required before this work. The phases below implement its P3 and must reuse ProjectAccessService. Acceptance additionally covers cross-project denial, read/execute separation, revoked open FDs, and grant additions not widening existing task manifests.

| Phase | Deliverable | Required evidence |
| --- | --- | --- |
| A | Manifest/API/UI, task-file consumers, validation and lifecycle coordination | Round-trip tests; empty default; duplicate/invalid paths; creation rollback/restart; concurrent reference creation versus deletion; idle task deletion blocking. |
| B | SMS read service, true BlobStore ranges, shared scoped client | Cross-task isolation; unbound key/path probes; deleting/missing tasks; local/RustFS ranges; EOF and offsets beyond 4 GiB; bounded allocation; timeout/cancel; unavailable storage. |
| C | Core MCP list/stat/read | No task-ID injection; same authorization as hostcalls; byte offsets; Unicode/base64; complete JSON within budget; empty/missing files; untrusted-content presentation. |
| D | Shared hostcalls, Wasmi/WasmEdge, C/Rust SDK | FD ownership, wrong kinds, close/cancel races, sequential/pread/seek behavior, pointer faults without cursor changes, quotas, engine import and behavior parity. |
| E | End-to-end deployment acceptance | Create task with A/B; both entrances see identical paths/bytes; C remains inaccessible; task deletion revokes later reads; consumer release enables object deletion; raw APIs/WASI/network cannot bypass the deployment boundary. |

Phases C and D depend on the same Phase B service. Phase E, including authorization and concurrent deletion checks, is required before describing the feature as a secure allowlist. Documentation-only review does not replace running these tests.

Deferred: live manifest editing, nested directories, writes, mmap, file locking, full WASI/libc compatibility, async file readiness, shared caches, per-user object ACL redesign, and multi-writer transactional storage.

## 12. Related Documents

- [Chinese version](./task-file-access-design-zh.md)
- [Object safe deletion](./object-safe-deletion-design-en.md)
- [Object admin API](./object-storage-admin-api-en.md)
- [Core MCP mailbox design](./core-mcp-mailbox-design-en.md)
- [FD/epoll subsystem](./api/spear-hostcall/fd-epoll-subsystem-en.md)
- [Wasm dual-engine runtime](./wasm-dual-engine-runtime-design-en.md)
