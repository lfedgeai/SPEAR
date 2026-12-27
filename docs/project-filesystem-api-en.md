# Project Filesystem Transport

[Chinese](./project-filesystem-api-zh.md) | [Design and implementation status](./project-filesystem-design-en.md)

The independent filesystem has a typed SMS RPC service, admin HTTP adapters, a Project file browser, and handle-based MCP/Wasm adapters. These endpoints do not import Objects or expose content storage keys. Legacy Object grant creation and runtime reads have been removed.

A file handle represents one successful `open`, not the file itself. HTTP, RPC, and MCP refer to it by `handle_id`; a Wasm guest uses a local `fd`. A read handle pins the opened version. A write handle stages changes and publishes them only on explicit `close`.

## Trust And Ownership

The [RPC schema](../proto/sms/project_fs.proto) defines `ProjectFileSystemService`. Each request supplies exactly one trusted principal, `project_id` for management or `task_id` for runtime, and an owner. SMS resolves a Task's Project from authoritative state. Do not expose this trusted RPC transport to untrusted callers.

HTTP inherits the existing admin server security model. Configure `SMS_WEB_ADMIN_TOKEN` and network access control in production. HTTP always derives the Project from the route and sets owner `web-admin`; JSON bodies cannot override either identity or owner. This is one trusted administrative domain, not per-user authorization. Runtime adapters must derive owners from execution context, never model or guest arguments.

Read/write/close require current authorization. Abort and abort-owner instead match the saved handle principal and owner, so cleanup still works after Task deletion or revocation. Cleanup is idempotent and never publishes; it neither reveals nor affects handles belonging to another identity. A successful abort response does not undo an already committed close.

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
| POST | `/handles` | JSON `path`, `mode`, optional `expected_revision` | Handle, entry, starting offset |
| GET | `/handles/{handle_id}/data` | Query `offset`, `length` | Raw bytes, `application/octet-stream`, `Cache-Control: no-store` |
| PUT | `/handles/{handle_id}/data` | Query `offset`, raw byte body | `next_offset` |
| POST | `/handles/{handle_id}/close` | No body | Final entry metadata |
| DELETE | `/handles/{handle_id}` | No body | Abort without publishing |

Modes are `read`, `create`, `replace`, and `append`. Unknown fields and modes are rejected. Entry `kind` uses the proto enum's numeric JSON representation: `1` directory, `2` file. Root has an empty node ID and path `/`. Directory pages default to 64 and allow at most 128 entries; pass `next_name` back as `after_name`.

## Transfer Workflow

1. Open a handle with an explicit mode. For replace/append, an optional expected node revision detects stale selections.
2. Transfer chunks of at most 65,536 bytes. Writes use the returned sequential offset; identical-byte retries at the original offset are safe. Append starts at the original file size, which counts against the buffer limit.
3. Explicitly close to upload and publish. Before close, the old file remains visible or a newly created path remains absent.
4. On a lost close response, retry the same handle's close within result retention. Do not reopen and replay append. Ordinary RPCs use a 10-second deadline; HTTP close uses configured upload timeout plus 10 seconds. A timeout is an unknown outcome, not proof of failure or cancellation.
5. On deliberate cancellation, abort. Read handles should also close or abort to release the pinned version. Abandoned handles expire without committing.

The settings response supplies the file buffer limit, transfer limit, and close upload timeout. HTTP rejects transfer bodies larger than 65,536 bytes with 413 before passing them to RPC. This is a transfer protocol, not a second multipart upload buffer.

## Project Browser

The Project page checks old Object grants first. A failed check blocks the browser; nonempty grants show a revoke-only panel. SMS enforces the same migration guard for management and Task identities: all ordinary FS operations fail with `FailedPrecondition` (HTTP 409) until grants are revoked. Abort remains available for saved handle owners. Revoking never copies or deletes Objects.

Only `ListProjectFiles` and `RemoveProjectFile` remain for legacy administration, with HTTP GET `/admin/api/projects/{project_id}/files` and DELETE `/admin/api/projects/{project_id}/files/{binding_id}`. POST now returns 405. `AddProjectFile`, `ListTaskFiles`, `StatTaskFile`, and `ReadTaskFile` have been removed from the RPC schema, not aliased to ProjectFS. Revoke records are synced before releasing `project_file` deletion protection; retries and startup reconciliation repair interrupted cleanup. Task executable consumers remain protected. Objects must be uploaded explicitly through the new FS API if their content is needed there.

The browser provides root `/`, breadcrumbs, paginated directory listing, new folders, upload, binary download, replace, append, move/rename, delete confirmation, and Agent write-policy settings. Names are validated without silently renaming local files. Replace/append and download send the selected node revision. Directory removal is not recursive.

Uploads use sequential chunks of at most 64 KiB and check the complete write-buffer limit, including the append base. Only successful close confirms saving. An unconfirmed close retains the same handle and blocks further mutations until **Retry close** succeeds or **Release handle** is chosen. Releasing cannot undo a published close; inspect the refreshed entry before another append.

Cancellation and Project/page changes abort unfinished transfers, never auto-close them. Cleanup failure falls back to SMS handle expiry. Leaving during close cannot undo publication and loses the local retry control, so wait for confirmation when possible. Reader handles are released after downloads, including failure. Downloads fetch pinned ranges but assemble the complete file into a browser Blob; browser memory usage scales with file size.

Agent write policy controls MCP and Wasm write handles. The browser states their shared filesystem and explicit-close behavior. Deleting an otherwise empty Project also removes its filesystem write-policy key.

## Runtime APIs

MCP requires trusted Task and execution IDs. It exposes `files.list`, `stat`, `mkdir`, `move`, `remove`, `open`, `read`, `write`, `close`, and `abort`. All arguments reject unknown fields; models cannot choose a Project, Task, owner, or content key.

- `list`: required `path`, optional `after_name` and `limit` (default 64, maximum 64).
- `stat`, `mkdir`, `remove`: `path`; `move`: `path` and `destination`.
- `open`: `path`, `mode` (`read/create/replace/append`), optional `expected_revision`; returns `handle_id`, pinned entry, starting offset, and close timeout.
- `read`: `handle_id`, optional `offset` (default 0) and `length` (default 4096, maximum 8192). Returns `encoding`, `content`, `bytes_read`, and `next_offset`. Use the entry size returned by open to detect EOF.
- `write`: `handle_id`, sequential `offset`, `encoding` (`utf8/base64`), and `content`, at most 8192 decoded bytes. It only buffers; identical-byte retries at the same offset do not duplicate data.
- `close`: `handle_id`; the only publishing operation. An RPC failure returns `status: close_unconfirmed` with the original handle ID. Retry that handle, never reopen/replay append. Settings lookup failure happens before close is sent.
- `abort`: `handle_id`; release without saving. JSON arguments are capped at 65536 bytes, including escaping.

Wasm imports are shared by Wasmi and WasmEdge. `fs_list(path_ptr, path_len, after_ptr, after_len, limit, out_ptr, out_len_ptr)` now requires an explicit directory. `fs_open(path_ptr, path_len, mode)` uses **0 read, 1 create, 2 replace, 3 append**, not POSIX bit flags. Paths allow at most 4096 bytes; transfer calls allow at most 65536 bytes.

`fs_read`, `fs_pread`, `fs_seek`, and `fs_stat` retain their argument shapes. Seek is read-only and uses the pinned file size; pread never changes the cursor. New imports are `fs_write(fd, ptr, length)`, `fs_abort(fd)`, `fs_mkdir(ptr, len)`, `fs_remove(ptr, len)`, and `fs_move(ptr, len, destination_ptr, destination_len)`. Directory mutations return 0 or negative errno. Failed guest copies and rejected writes do not advance the cursor. A failed `fs_close(fd)` retains that FD for retry but blocks further writes. No random write or flush is provided.

Runtime scope shutdown cancels and drains local work, then awaits AbortOwner for at most two seconds using the saved Task/execution identity, including after Task deletion. Normal return and trap never publish unclosed writes. Synchronous Drop only signals local cancellation; network failures, process loss, or an open whose response was lost can require SMS expiry to release the remote handle. Abort cannot undo an already published close.

The [C header](../sdk/c/include/spear.h) and [Rust sys imports](../sdk/rust/crates/spear-wasm-sys/src/lib.rs) match this ABI. The wasm32-only [Rust fs module](../sdk/rust/crates/spear-wasm/src/fs.rs) provides non-cloneable `File` ownership, bounded read/write, explicit close retry, and abort-only Drop. List/stat use caller-owned output buffers and report required length on ENOSPC. This does not mount ProjectFS into WASI or `std::fs`.

## Errors

RPC error codes and messages are preserved in HTTP JSON `{"error":...,"message":...}`. Invalid arguments map to 400, absent entries/handles to 404, authorization denial to 403, state/revision conflicts to 409, aggregate quota exhaustion to 422, unavailable storage to 503, and deadline expiry to 504. Filesystem preconditions such as `EFBIG`, `EROFS`, and `ENOTEMPTY` use 409 with the exact symbolic message. Axum parsing/body-limit failures use framework responses.

The transport does not add `flush`, `commit`, random writes, permission inheritance, or automatic close on request failure.
