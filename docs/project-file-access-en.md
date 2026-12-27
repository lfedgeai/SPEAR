# Project File Access

Status: **retired historical contract**. The sections below describe the former implementation, not available runtime APIs. [Chinese version](./project-file-access-zh.md).

Use the implemented independent filesystem rooted at `/`, with writes, append, and explicit-close publication: [current API](./project-filesystem-api-en.md) and [design](./project-filesystem-design-en.md). Only legacy list/revoke administration remains. Nonempty grants block new FS access until explicitly revoked; Objects and unrelated consumers are preserved. No old path alias or automatic content migration exists.

## Contract

Configure **Projects > File access > Add file**, select an uploaded Object, and assign `/files/<name>`. All current and future tasks directly owned by that Project can immediately list and read it. Tasks do not select files again. Parent, child and sibling projects do not inherit access.

Bindings are `{binding_id, path, object_key}` in `project:files:{project_id}`, encoded as `ProjectFiles` in the existing metadata KV. Empty catalogs grant no reads. Persistence follows the configured KV backend; `memory` is not durable. Files remain immutable Objects, without copying bytes per Project. Only `user_uploaded` Objects are accepted: execution artifacts are excluded because archive retention owns their cleanup.

Names are case-sensitive, flat ASCII: 1-128 letters, digits, dots, underscores or hyphens; `.` and `..` are rejected. No traversal, nested directories, URL decoding, host paths, globs or symlinks. A Project has at most 128 bindings. The same Object may have multiple aliases; a duplicate path with the same Object is idempotent, while a different Object conflicts. Replacement requires explicit revoke then grant.

## Management API

These routes retain the existing trusted admin authentication boundary:

| HTTP | Result |
| --- | --- |
| `GET /admin/api/projects/{id}/files` | `{files: [...]}` |
| `POST /admin/api/projects/{id}/files` with `{path, object_key}` | The binding, including its server-generated ID |
| `DELETE /admin/api/projects/{id}/files/{binding_id}` | `{success: true}`; repeat removal is idempotent |

Unknown create fields are rejected. Validation, missing records, path/dependency conflicts, and quota failures use HTTP 400, 404, 409 and 422 respectively. An empty Project still cannot be deleted while any file binding exists.

The [Project protocol](../proto/sms/project.proto) adds list/add/remove management RPCs and three internal read RPCs to the existing `ProjectService`, without a second service instance:

| RPC | Input | Output |
| --- | --- | --- |
| `ListTaskFiles` | Trusted `task_id`, optional `after_path`, `limit` | `files`, `next_path` |
| `StatTaskFile` | Trusted `task_id`, `path`, optional `binding_id` | `path`, `binding_id`, `size`, `content_type`, `available` |
| `ReadTaskFile` | File request, byte `offset`, `length` | `data`, `next_offset`, `eof`, `size` |

Lists are sorted by path, default to 32 entries and accept at most 64. Empty `next_path` ends pagination. Pages are live, not a snapshot across concurrent configuration changes. Missing content remains visible as `available=false`; reads fail explicitly.

## Authorization And Lifetime

[SMS file logic](../src/sms/project_files.rs) resolves the Task from authoritative snapshots, rejects missing/deleting tasks, and resolves only its Project's current bindings. Unknown paths or stale binding IDs are denied before Object lookup. Guests and models supply neither Project IDs nor Object keys.

Open records the binding ID, not a permanent permission. Read and seek recheck current authorization. Revocation denies subsequent reads, including on existing FDs; granting the same path again creates a new ID and cannot revive old FDs. An already admitted range read may finish, and delivered bytes cannot be recalled.

Each binding maintains a `project_file` Object consumer with explicit `project_id`. It protects deletion even before any Task exists. Consumers are a reverse dependency index, not the authorization source:

1. Grant: establish consumer protection, then publish the binding.
2. Revoke: remove the binding, then release stale protection.
3. Startup: reconcile all Project file consumers before serving; failures stop startup.

Partial failures may conservatively overprotect Objects until retry/startup reconciliation. The runtime-shared lifecycle read/write lock coordinates file reads, grant mutation and HTTP Object deletion; the Project membership lock also coordinates Project deletion. Reads retain their lifecycle guard through range I/O. This is single-SMS-writer coordination, not a cross-process transaction. It does not claim to repair every historical executable-reference race or protect external bucket mutation.

## MCP

The existing `core` server exposes `files.list`, `files.stat` and `files.read` through [FilesBuiltinDomain](../src/spearlet/mcp/builtin/files.rs). Tools require trusted runtime Task identity and reject unknown arguments, including `task_id` or `object_key`.

`files.read` accepts `path`, optional `offset` (default 0) and `length` (default 4096, maximum 8192). It returns `path`, `encoding`, `content`, `bytes_read`, `next_offset`, `eof`, `size`. Valid UTF-8 is returned intact; binary or split UTF-8 ranges use base64 automatically. All offsets count original bytes. No PDF/audio text extraction or lossy decoding is implied.

File JSON is never silently truncated by the common tool-output limiter. An oversized response fails explicitly and asks for a smaller page/read. File content is untrusted data; MCP reads can expose it to the Task's configured model provider.

## Wasm ABI

[TaskFilesClient](../src/spearlet/task_files.rs) is shared by MCP and [file hostcalls](../src/spearlet/execution/host_api/files.rs). The `spear` imports are registered as `BothRequired` for Wasmi and WasmEdge, with one [shared ABI](../src/spearlet/execution/runtime/wasm/shared_file_abi.rs).

```text
fs_list(after_ptr:i32, after_len:i32, limit:i32, out:i32, out_len_ptr:i32) -> i32
fs_stat(path_ptr:i32, path_len:i32, out:i32, out_len_ptr:i32) -> i32
fs_open(path_ptr:i32, path_len:i32, flags:i32) -> i32
fs_read(fd:i32, out:i32, length:i32) -> i32
fs_pread(fd:i32, out:i32, length:i32, offset:i64) -> i32
fs_seek(fd:i32, offset:i64, whence:i32) -> i64
fs_close(fd:i32) -> i32
```

List/stat return JSON bytes without a NUL. The length pointer contains a little-endian u32 capacity on entry and required/actual length on return; insufficient capacity returns `-ENOSPC` without truncated JSON. Paths use UTF-8 pointer/length. Open accepts only flags=0; nonzero flags return `-EROFS`. Read returns byte count, EOF=0, or negative errno. Seek accepts SET=0, CUR=1, END=2, returns a nonnegative offset or negative errno, and allows seeking beyond EOF.

Read advances the cursor only after successful guest copy; pread never advances it. Per-FD serialization does not hold the global FD-table lock during I/O. FDs use the existing execution ownership/teardown mechanism and cancellation. At most 128 file FDs are open per host execution scope; reads are limited to 65536 bytes. Remote calls have a 10-second timeout and honor execution cancellation. This is blocking, read-only Spear I/O, not libc/WASI FD interoperability or nonblocking epoll readiness.

Bindings are available in the [C header](../sdk/c/include/spear.h) and [Rust sys crate](../sdk/rust/crates/spear-wasm-sys/src/lib.rs). A safe `std::io::Read/Seek` Rust wrapper is not part of this first version.

## Storage And Deployment

`BlobStore::get_blob_range` performs local seek/read or a native RustFS/S3 Range request. Range responses are bounded; a small read does not fetch the entire Object. No guest-side storage credentials, signed URLs, predownload cache or remote FD registry is introduced.

This feature is not full tenant isolation. SMS RPCs and raw Object APIs remain trusted infrastructure/admin surfaces; a `task_id` is not authentication. Restrict network reachability and authenticate those services when deploying untrusted workloads. WASI preopens, native process files, external MCP and network tools are separate access paths and are not restricted by this catalog. Never expose Object storage directories or bucket credentials through them.

## Scope And Verification

Implemented: Project configuration/UI, shared direct-Task reads, current authorization, deletion consumers, MCP, dual-engine ABI adapters, C/Rust low-level bindings and native storage ranges. Tests live in [SMS tests](../src/sms/project_files_test.rs), [RustFS range tests](../src/sms/blob_store_rustfs/range_tests.rs), [Wasm contracts](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/project_files.rs), and [UI tests](../web-admin/src/features/projects/ProjectFilesPanel.test.tsx).

Verification must distinguish default Wasmi execution, optional WasmEdge execution, RustFS adapter tests and live storage/deployment acceptance. Unit tests do not certify network isolation, cross-process writer safety, allocation limits under load, or every partial-write failure.

The implementation run verified 22 Project/storage/Wasmi unit tests, 5 admin HTTP contracts, 2 WasmEdge/registry tests, and 36 frontend tests. Frontend build/typecheck, targeted lint, Rust test compilation and the Rust sys crate's `wasm32-wasip1` check passed. An isolated browser session verified upload selection, grant, revoke and light/dark rendering. The real Wasmi test exposed missing trusted Task identity; its host construction now uses the same Task-policy binding as WasmEdge.

RustFS tests use the existing in-memory storage client, not a live S3 server. No coverage percentage or allocator measurement was collected. Standalone C-header verification was blocked by the local WASI compiler/sysroot setup; low-level import signatures were exercised by the real VM test.

Deferred: writing, creating, append, Workspace, nested directories, safe Rust file wrappers, execute grants, AI/backend/MCP grants, inherited permissions, multi-writer transactions and complete sandbox/IAM integration. Full Project P2/P4 are not marked complete.
