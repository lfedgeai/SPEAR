# Project Filesystem Transport

[Chinese](./project-filesystem-api-zh.md) | [Design and implementation status](./project-filesystem-design-en.md)

The independent filesystem has a typed SMS RPC service, admin HTTP adapters, a Project file browser, and handle-based MCP/Wasm adapters. These endpoints do not import Objects or expose content storage keys. Legacy Object grant creation and runtime reads have been removed.

A file handle represents one successful `open`, not the file itself. HTTP, RPC, and MCP refer to it by `handle_id`; a Wasm guest uses a local `fd`. A read handle pins the opened version. A write handle stages changes and publishes them only on explicit `close`.

## Trust And Ownership

The [RPC schema](../proto/sms/project_fs.proto) defines `ProjectFileSystemService`. Each request supplies exactly one trusted principal, `project_id` for management or `task_id` for runtime, and an owner. SMS resolves a Task's Project from authoritative state. Do not expose this trusted RPC transport to untrusted callers.

HTTP inherits the existing admin server security model. Configure `SMS_WEB_ADMIN_TOKEN` and network access control in production. HTTP always derives the Project from the route and sets owner `web-admin`; JSON bodies cannot override either identity or owner. This is one trusted administrative domain, not per-user authorization. Runtime adapters must derive owners from execution context, never model or guest arguments.

Server reads and write controls require current authorization. Local buffering is not publication authorization: periodic renewal and prepare/commit revalidate policy, Task identity and write epoch. Abort and abort-owner instead match the saved principal and owner, so cleanup still works after Task deletion or revocation. Cleanup is idempotent and never publishes; it neither reveals nor affects handles belonging to another identity. A successful abort response does not undo an already committed close.

## Admin Endpoints

All paths below are relative to `/admin/api/projects/{project_id}/fs`.

| Method | Path | Input | Result |
| --- | --- | --- | --- |
| GET | `/settings` | None | Write policy and limits |
| PUT | `/settings` | JSON `{"agent_writable":true}` | Updated policy |
| GET | `/list` | Query `path`, optional `after_name`, `limit` | Entries and `next_name` |
| GET | `/entry` | Query `path` | Entry metadata |
| POST | `/entry` | JSON `{"path":"/reports"}` | Create directory |
| DELETE | `/entry` | Query `path` | Remove file or empty directory |
| POST | `/move` | JSON `{"path":"/old","destination":"/new"}` | Moved entry |
| POST | `/handles` | JSON `path`, `mode:"read"`, optional `expected_revision` | Read snapshot, entry, starting offset |
| GET | `/handles/{handle_id}/data` | Query `offset`, `length` | Raw bytes, `application/octet-stream`, `Cache-Control: no-store` |
| DELETE | `/handles/{handle_id}` | No body | Release the read snapshot |

`/handles` accepts only `read`; `/writes` accepts `create`, `replace`, and `append`. Unknown fields and modes are rejected. Entry `kind` uses the proto enum's numeric JSON representation: `1` directory, `2` file. Root has an empty node ID and path `/`. Directory pages default to 64 and allow at most 128 entries; pass `next_name` back as `after_name`.

## Direct Write Controls

The browser uses these routes relative to `/admin/api/projects/{project_id}/fs`. Spearlet uses the corresponding durable RPC controls and uploads directly from its shared local runtime.

| Method | Route | Purpose |
| --- | --- | --- |
| POST | `/writes` | Begin with canonical `write_id`, `path`, `mode`, optional `expected_content_revision` |
| GET / DELETE | `/writes/{id}` | Query the saved result / abort without publishing |
| POST | `/writes/{id}/prepare` | Freeze `size`, 32-byte numeric-array `sha256`, and `content_type`; receive a signed ticket |
| POST | `/writes/{id}/renew` | Extend the idle lease within its maximum lifetime |
| POST | `/writes/{id}/commit` | Verify the uploaded object and atomically publish; return the historical entry on retry |
| GET | `/writes/{id}/base` | Read append's pinned original bytes with `offset` and `length` (maximum 65536) |

Session states are numeric: 1 OPEN, 2 PREPARED, 3 COMMITTED, 4 CONFLICT, 5 ABORTED, 6 EXPIRED. Begin returns the project ID and lease deadlines. Prepare is uncached and issues a conditional PUT valid for at most 120 seconds. The 8 KiB control-body limit is independent of file size. These controls require `sms-rustfs` and an S3 backend; Local mode does not silently relay bytes.

Freeze the complete file locally, calculate SHA-256, prepare, PUT directly, then commit. Append includes the original pinned base, never a fresh path lookup. PUT failures, lost responses and conditional conflicts must be resolved by verified commit/status, not by opening another append. Unknown commit outcomes retain the original ID and frozen data. Cancellation aborts that ID; terminal sessions cannot be revived. A committed snapshot remains available through result retention even after later replacement/deletion.

An admitted base read protects its original content until that IO completes or is cancelled, even if Abort/Expiry removes the session pins meanwhile. Later base reads are rejected after the terminal transition. Active base reads are bounded by `max_handles`; this protection does not authorize a commit and holds no domain lock across storage IO.

## Runtime Transfer

1. Open with an explicit mode. Reads use SMS read handles and optional expected node revision. Writes begin a durable session with optional expected content revision.
2. Transfer chunks of at most 65,536 bytes into the shared Spearlet buffer. Writes use the returned sequential offset; identical-byte retries at the original offset are safe. Append starts at the original file size, which counts against the buffer limit. No write bytes pass through SMS.
3. Explicitly close to upload and publish. Before close, the old file remains visible or a newly created path remains absent. Publication compares the opened `content_revision`, not node revision: rename/move may succeed without invalidating the writer; another content publication conflicts. Delete/recreate never rebinds the handle.
4. On a lost close response, retry the same handle's close within result retention. Do not reopen and replay append. Ordinary RPCs use a 10-second deadline; HTTP commit uses configured upload timeout plus 10 seconds. A timeout is an unknown outcome, not proof of failure or cancellation.
5. On deliberate cancellation, abort. Read handles should also close or abort to release the pinned version. Abandoned handles expire without committing.

The settings response supplies the file buffer limit, transfer limit, and close upload timeout. Spearlet also bounds individual files to 16 MiB and all local write buffers to 128 MiB with 256 admitted handles. Frozen HTTP body clones retain their byte reservations until released. SMS Open is read-only and CloseRead only releases a snapshot. Write and publishing Close RPCs, HTTP PUT-to-handle and HTTP close routes, and SMS write buffers have been removed.

Each execution may admit at most 32 local writes, additionally subject to the global handle limit. One absolute deadline, 3600 seconds from admission, covers settings, Begin, every append base read and renewal; renewal cannot extend it. The existing 10-second RPC deadlines and any shorter host deadline still apply. Timeout/cancellation drops the pending open. A known session receives best-effort AbortWrite while cleanup retains its admission permits; an unknown Begin outcome expires remotely. Neither cleanup nor local maintenance publishes content.

The runtime retains at most 4096 owner records, keyed by SMS endpoint, Task and execution. Existing identities remain available at capacity; a new identity is rejected with ResourceExhausted instead of evicting a live cancellation fence. External references prevent reclamation. Otherwise unused records with no cancellation or Project history are immediately reclaimable; cancelled records or records with Project history remain until 3600 seconds after the most recent lookup, successful Begin or owner cleanup attempt. Failed Project cleanup identities survive client reconstruction for explicit retry, while successful cleanup removes those Project identities but retains cancellation for the retention window. There is no automatic retry queue or permanent cross-process owner revocation: after process exit or unreferenced-record expiry, trusted execution scheduling must not reuse an ended execution. Remote terminal sessions still cannot revive.

SMS retains `max_write_buffer_bytes` as the per-upload size limit; it must be nonzero and fit within `isize::MAX`. The obsolete SMS `max_total_buffer_bytes` setting is rejected. Aggregate byte admission belongs exclusively to the shared Spearlet runtime. The metadata layout is `distributed-write-v1`; legacy layouts fail closed without modifying stored data.

## Project Browser

The Project page checks old Object grants first. A failed check blocks the browser; nonempty grants show a revoke-only panel. SMS enforces the same migration guard for management and Task identities: all ordinary FS operations fail with `FailedPrecondition` (HTTP 409) until grants are revoked. Abort remains available for saved handle owners. Revoking never copies or deletes Objects.

Only `ListProjectFiles` and `RemoveProjectFile` remain for legacy administration, with HTTP GET `/admin/api/projects/{project_id}/files` and DELETE `/admin/api/projects/{project_id}/files/{binding_id}`. POST now returns 405. `AddProjectFile`, `ListTaskFiles`, `StatTaskFile`, and `ReadTaskFile` have been removed from the RPC schema, not aliased to ProjectFS. Revoke records are synced before releasing `project_file` deletion protection; retries and startup reconciliation repair interrupted cleanup. Task executable consumers remain protected. Objects must be uploaded explicitly through the new FS API if their content is needed there.

The browser provides root `/`, breadcrumbs, paginated directory listing, new folders, upload, binary download, replace, append, move/rename, delete confirmation, and Agent write-policy settings. Names are validated without silently renaming local files. Replace/append send the selected content revision; download sends the node revision. Directory removal is not recursive.

Uploads use the direct-write controls above, check the complete buffer limit including append's base, and send one frozen Blob to the signed object URL. Admin credentials and cookies are omitted; redirects are rejected. Only verified commit confirms saving. An unconfirmed save retains the write ID, Blob and frozen specification and blocks further mutations until **Retry save** succeeds or **Cancel write** is confirmed. Retry first queries status and never rebuilds/reappends the base. A failed cancellation preserves the same pending write for cleanup retry. Cancelling cannot undo publication; inspect the refreshed entry before another append.

Cancellation and Project/page changes abort unfinished transfers, never auto-commit them. Each retry has a new caller-owned cancellation signal, registered with the same unmount cleanup as an initial upload. Cancellation is rechecked after status and prepare responses, and after PUT, before initiating the next stage. Control requests already sent may finish remotely; leaving during commit cannot undo publication and loses the local retry control, so wait for confirmation when possible. Cleanup failure falls back to session expiry. Reader handles are released after downloads, including failure. Upload hashing and downloads assemble complete bytes locally; browser memory scales with actual file size. Deployment needs secure-context WebCrypto, browser reachability of the signed endpoint and CORS permitting PUT and signed headers.

Agent write policy controls MCP and Wasm write handles. English and Chinese browser guidance distinguishes verified browser commit from MCP/Wasm explicit close, displays the durable write ID, and does not promise rollback on cancellation. Deleting an otherwise empty Project also removes its filesystem write-policy key.

## Runtime APIs

MCP requires trusted Task and execution IDs. It exposes `files.list`, `stat`, `mkdir`, `move`, `remove`, `open`, `read`, `write`, `close`, and `abort`. All arguments reject unknown fields; models cannot choose a Project, Task, owner, or content key.

- `list`: required `path`, optional `after_name` and `limit` (default 64, maximum 64).
- `stat`, `mkdir`, `remove`: `path`; `move`: `path` and `destination`.
- `open`: `path`, `mode` (`read/create/replace/append`), optional `expected_revision` for reads or `expected_content_revision` for writes; the wrong version field is rejected, not aliased. Returns `handle_id`, pinned entry, starting offset, and close timeout.
- `read`: `handle_id`, optional `offset` (default 0) and `length` (default 4096, maximum 8192). Returns `encoding`, `content`, `bytes_read`, and `next_offset`. Use the entry size returned by open to detect EOF.
- `write`: `handle_id`, sequential `offset`, `encoding` (`utf8/base64`), and `content`, at most 8192 decoded bytes. It only buffers; identical-byte retries at the same offset do not duplicate data.
- `close`: `handle_id`; the only publishing operation. An RPC failure returns `status: close_unconfirmed` with the original handle ID. Retry that handle, never reopen/replay append. Settings lookup failure happens before close is sent.
- `abort`: `handle_id`; release without saving. JSON arguments are capped at 65536 bytes, including escaping.

Wasm imports are shared by Wasmi and WasmEdge. `fs_list(path_ptr, path_len, after_ptr, after_len, limit, out_ptr, out_len_ptr)` now requires an explicit directory. `fs_open(path_ptr, path_len, mode)` uses **0 read, 1 create, 2 replace, 3 append**, not POSIX bit flags. Paths allow at most 4096 bytes; transfer calls allow at most 65536 bytes.

Writes require SMS with `sms-rustfs` and an S3/RustFS backend. The default `wasmi,rocksdb` lane has no fallback byte-write path: Begin returns FailedPrecondition and the current host ABI maps it to `-EIO`, not `-ENOSYS`. Reads and metadata operations remain available subject to authorization. The [Wasm contracts](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs) exercise return/trap cleanup in both lanes and require a completion marker before the deliberate trap.

`fs_read`, `fs_pread`, `fs_seek`, and `fs_stat` retain their argument shapes. Seek is read-only and uses the pinned file size; pread never changes the cursor. New imports are `fs_write(fd, ptr, length)`, `fs_abort(fd)`, `fs_mkdir(ptr, len)`, `fs_remove(ptr, len)`, and `fs_move(ptr, len, destination_ptr, destination_len)`. Directory mutations return 0 or negative errno. Failed guest copies and rejected writes do not advance the cursor. A failed `fs_close(fd)` retains that FD for retry but blocks further writes. No random write or flush is provided.

Runtime scope shutdown cancels and drains local work, then awaits AbortOwner for at most two seconds using the saved Task/execution identity, including after Task deletion. Normal return and trap never publish unclosed writes. Synchronous Drop only signals local cancellation; network failures, process loss, or an open whose response was lost can require SMS expiry to release the remote handle. Abort cannot undo an already published close.

The [C header](../sdk/c/include/spear.h) and [Rust sys imports](../sdk/rust/crates/spear-wasm-sys/src/lib.rs) match this ABI. The wasm32-only [Rust fs module](../sdk/rust/crates/spear-wasm/src/fs.rs) provides non-cloneable `File` ownership, bounded read/write, explicit close retry, and abort-only Drop. List/stat use caller-owned output buffers and report required length on ENOSPC. This does not mount ProjectFS into WASI or `std::fs`.

## Errors

RPC error codes and messages are preserved in HTTP JSON `{"error":...,"message":...}`. Invalid arguments map to 400, absent entries/handles to 404, authorization denial to 403, state/revision conflicts to 409, upload-size or aggregate quota exhaustion to 422, unavailable storage to 503, and deadline expiry to 504. Prepare rejects an oversized file with `File exceeds upload limit` and leaves the session OPEN. Filesystem preconditions such as `EFBIG`, `EROFS`, and `ENOTEMPTY` use 409 with the exact symbolic message. Axum parsing/body-limit failures use framework responses.

The durable protocol adds explicit CommitWrite but no `flush`, random writes, permission inheritance, or automatic commit on request failure. There is no legacy byte-write RPC/HTTP compatibility path. Begin validates create-path depth before resolving its parent; revoke/regrant rejects an old Task write epoch with PermissionDenied. Missing uploaded content returns NotFound from Commit HEAD verification and remains retryable with the same frozen session.
