# Spear Hostcall API: Chat Completion

## Overview

This document describes the Chat Completion API design for Spear WASM hostcalls. The API follows a syscall-like abstraction using file descriptors (fd) and supports incremental request construction for OpenAI Chat Completion, including message writes, tool/function registration (with a WASM function offset for callbacks), parameter control, request send, and response receive.

The API supports automatic tool invocation: when the model response contains `tool_calls`, the host can call back into the WASM guest using the registered `fn_offset`, execute the corresponding function, and merge results into the conversation.

For troubleshooting and backend introspection, the host may attach two top-level metadata objects to the returned JSON:

- `_spear`: runtime/routing truth exported by Spear. It reflects the backend actually selected by the router, and `_spear.model` prefers the real response model when the upstream payload or adapter metadata provides one.
- `_backend`: structured backend metadata filled by the selected adapter and attached uniformly by `cchat`. Fields include `backend_name`, `provider_name`, `api_profile`, `model`, and `endpoint`. Here `model` means the effective backend model for the final response when the adapter can determine it.

`provider_name` and `api_profile` preserve the configured backend identity. For
example, a `my-company-gateway / vllm` backend retains those values even though it
uses the shared HTTP chat adapter. `api_profile` is not the Rust adapter class.
The same field names are used by semantic, transport and error capture artifacts
and the Rust SDK `BackendDebugView`. The old `provider` and `adapter_kind` fields
are no longer emitted or mapped as aliases. Rebuild guests that consume the SDK
fields; this is a breaking JSON/source contract change, not a hostcall ABI change.
Directly constructed adapters without configured vendor identity omit it instead
of inferring a vendor from the protocol.
Capture layers reuse the same backend metadata projection. If the adapter supplies
a structured error, its `error.json` is persisted once; a generic host error must
not overwrite the provider/profile, error code or retryability. The generic
artifact is used only when no structured adapter error is available.

## Function Signatures

All functions are `extern "C"` and WASM-friendly (e.g., `i32`, `*const u8`). ABI errors return negative errno values.

## Error Codes

- `0`: Success
- `-EBADF`: Invalid or closed fd
- `-EFAULT`: Invalid guest memory
- `-ENOSPC`: Output buffer too small (writes required length back to `*len`)
- `-EINVAL`: Invalid argument/control command
- `-EIO`: Internal error
- `-EAGAIN`: Pending response/metrics in nonblocking mode
- `-ECANCELED`: Execution scope no longer accepts work

### Versioning and breaking changes

To align with the general fd/epoll subsystem (shared `-errno` conventions, generic `spear_fd_ctl`, and making response fds pollable), breaking changes to `cchat_*` are acceptable.

Engineering spec:

- [fd-epoll-subsystem-en.md](./fd-epoll-subsystem-en.md)

Ordinary sends now return pending response FDs. Use `spear_fd_ctl` for flags and metrics,
and epoll `EPOLLIN` for readiness. No separate `cchat_send_async` or legacy error-code shim
is introduced. Automatic guest tool calls retain their synchronous ABI behavior.

Breaking-change update requirements (must):

- Docs: this file and `chat-completion-zh.md`
- C SDK and sample:
  - `sdk/c/include/spear.h`
  - `examples/guests/c/chat_completion.c`
- Rust tests:
  - `src/spearlet/execution/runtime/wasm.rs` (WAT import symbol tests)
  - `src/spearlet/execution/host_api.rs` (cchat pipeline unit tests)
  - `tests/wasm_openai_e2e_tests.rs` (if relying on specific semantics)

### 1. `cchat_create() -> i32`
- **Description**: Create a new chat completion session and return its fd.
- **Args**: None.
- **Returns**: fd (>0) or error code (<0).

### 2. `cchat_write_msg(fd: i32, role: *const u8, role_len: usize, content: *const u8, content_len: usize) -> i32`
- **Description**: Write one message into the session message list.
- **Args**:
  - `fd`: Session descriptor.
  - `role`: Role string (e.g., "user").
  - `role_len`: Role length.
  - `content`: Content string.
  - `content_len`: Content length.
- **Returns**: `0` on success or an error code.

### 3. `cchat_write_fn(fd: i32, fn_offset: i32, fn_json: *const u8, json_len: usize) -> i32`
- **Description**: Register one tool/function definition and its WASM callback offset.
- **Args**:
  - `fd`: Session descriptor.
  - `fn_offset`: WASM function table offset/index used for callbacks.
  - `fn_json`: Tool/function schema JSON (e.g., `{ "name": "get_weather", "parameters": { ... } }`).
  - `json_len`: JSON length.
- **Returns**: `0` on success or an error code.
- **Note**: When `tool_calls` appear, the host calls into the guest by `fn_offset`. A typical guest ABI can be: `fn(args_ptr: i32, args_len: i32, out_ptr: i32, out_len_ptr: i32) -> i32`.

### 4. `cchat_ctl(fd: i32, cmd: i32, arg_ptr: *mut u8, arg_len: *mut usize) -> i32`
- **Description**: Control operations on a session/response descriptor (fcntl-like).
- **Args**:
  - `fd`: Session fd or response fd.
  - `cmd`: Command code (e.g., `CTL_SET_PARAM = 1`, `CTL_GET_METRICS = 2`).
  - `arg_ptr`: In/out buffer.
  - `arg_len`: In length / out actual length.
- **Returns**: `0` for set operations; bytes written for get operations; or an error code.
- **Supported commands**:
  - `CTL_SET_PARAM (1)`: Set a parameter with JSON like `{ "key": "model", "value": "gpt-4" }`.
  - `CTL_GET_METRICS (2)`: Read metrics (usage) into `arg_ptr`.

### 5. `cchat_send(fd: i32, flags: i32) -> i32`
- **Description**: Send the request and return `response_fd`.
- **Args**:
  - `fd`: Session descriptor.
  - `flags`: Bit flags (`bit 0`: enable metrics, `bit 1`: enable auto tool call).
- **Returns**: `response_fd` (>0) or an error code.
- **Note**: With auto tool call enabled, the host processes `tool_calls`, calls into the guest, and may loop send/recv until the final assistant message is produced.
- **Contract**: If the request does not advertise any tools, but the backend still returns `tool_calls`, Spear now returns `error.code = "unexpected_tool_calls"` instead of silently treating the response as a partial assistant turn.
- **UI fallback**: Console-style chat surfaces a readable fallback message when a turn ends without assistant text after a tool-call-only response, so users do not see a blank bubble.
- **Response metadata**: Successful JSON responses may include both `_spear` and `_backend`. `_spear` is stable runtime metadata from Spear, while `_backend` is backend-specific structured metadata normalized into one extensible top-level object.

#### Ordinary Send Lifecycle

Without auto tool call, send snapshots messages, tools, parameters, engine and MCP registry,
then returns a pending response FD without waiting for network I/O. Concurrent sends have
independent snapshots; later session writes or closing the session do not change accepted work.
MCP discovery, routing, model I/O and capture persistence run in one tracked task.

Configured `timeout_ms` covers that work from submission. Request-local MCP sessions are
cleaned up after success, failure, cancellation or timeout with a separate two-second total
budget. Cleanup retains session IDs received during initialization, but remote deletion is
best-effort and cannot cancel an already-submitted provider request.

Completion publishes cached bytes and optional metrics, then signals `EPOLLIN` (also
`EPOLLERR` for error JSON). Closing the response cancels its work and wakes blocked readers.
Execution teardown closes response FDs and rejects new sends until another execution begins.
See [implementation status](../../ai-async-invocation-proposal-en.md).

#### Automatic Tool Lifecycle

`AUTO_TOOL_CALL` includes builtin `core` only when MCP is enabled and the task allows and
session selects it, exactly like external MCP. New tasks default to core. Mailbox tools require a trusted instance ID; ProjectFS tools require trusted Task
and execution IDs, and file permissions are checked when called. Builtin tools execute in the
host and do not require a guest callback or tool arena.

Discovery includes builtins and external entries in `servers`, with `kind`, `is_selected`,
and `is_available`. Rust `send_default()` / `send_with_defaults()` and JS/Boa high-level chat
use this unified selection while MCP is enabled, or guest tools, to enable automatic calling. Explicit raw `send(0)`
remains single-turn and does not inject builtin tools. See [MCP boundaries](../../mcp-task-subset-design-en.md).

AUTO_TOOL_CALL retains a synchronous guest ABI, but its model requests, MCP discovery/execution
and captures are awaited by one async orchestrator. Borrowed guest callbacks remain on the
calling VM thread, not a background task. The same task scope tracks this inline work and
waits for bounded MCP cleanup after completion, cancellation, timeout or panic.

`timeout_ms` covers the whole invocation rather than resetting per model round. Cancellation
is observed at async waits and between callbacks; it cannot forcibly interrupt a running
synchronous guest function. Cleanup may consume up to two additional seconds.

The entire next tool batch must fit the remaining `max_total_tool_calls` budget before any
callback runs. History commits the assistant tool-call message and all corresponding results
together after a complete round. Cancellation can leave already-executed external side effects,
but not half a tool-call round in chat history; nothing is automatically retried or rolled back.
`max_iterations` still bounds model rounds. MCP output limits retain a valid UTF-8 prefix.

### 6. `cchat_recv(response_fd: i32, out_buf: *mut u8, buf_len: *mut usize) -> i32`
- **Description**: Receive the response JSON from `response_fd`.
- **Args**:
  - `response_fd`: Response descriptor.
  - `out_buf`: Output buffer.
  - `buf_len`: In max len / out actual len.
- **Returns**: Bytes received or an error code.
- **Readiness**: Waits by default; with `O_NONBLOCK`, pending reads return `-EAGAIN`.
  Completed responses can be read repeatedly without another model request. Pending metrics
  return `-EAGAIN` through `spear_fd_ctl`.

### 7. `cchat_close(fd: i32) -> i32`
- **Description**: Close a session/response descriptor.
- **Args**: `fd`.
- **Returns**: `0` on success or an error code.

## Example

### C
```c
#include <spear.h>

// Provide a writable arena for tool arguments + tool output
static uint8_t TOOL_ARENA[128 * 1024];

int32_t tool_call(int32_t args_ptr, int32_t args_len, int32_t out_ptr, int32_t out_len_ptr) {
  uint32_t cap = *(uint32_t *)(uintptr_t)out_len_ptr;
  const char *result = "{\"ok\":true}";
  uint32_t need = (uint32_t)strlen(result);
  if (cap < need) {
    *(uint32_t *)(uintptr_t)out_len_ptr = need;
    return -ENOSPC;
  }
  memcpy((void *)(uintptr_t)out_ptr, result, need);
  *(uint32_t *)(uintptr_t)out_len_ptr = need;
  return 0;
}

int fd = cchat_create();

char param_json[] = "{\"key\":\"model\", \"value\":\"gpt-4\"}";
size_t param_len = strlen(param_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, param_json, &param_len);

cchat_write_msg(fd, "user", strlen("user"), "Hello", strlen("Hello"));

char fn_json[] = "{\"name\":\"tool\", \"parameters\":{...}}";
cchat_write_fn(fd, 5 /* offset */, fn_json, strlen(fn_json));

// Required for AUTO_TOOL_CALL
// - tool_arena_ptr/tool_arena_len: guest memory region for tool I/O
// - max_total_tool_calls: hard cap per cchat_send
char arena_ptr_json[128];
snprintf(arena_ptr_json, sizeof(arena_ptr_json),
         "{\"key\":\"tool_arena_ptr\",\"value\":%u}",
         (unsigned)(uintptr_t)TOOL_ARENA);
size_t arena_ptr_len = strlen(arena_ptr_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, arena_ptr_json, &arena_ptr_len);

char arena_len_json[128];
snprintf(arena_len_json, sizeof(arena_len_json),
         "{\"key\":\"tool_arena_len\",\"value\":%u}",
         (unsigned)sizeof(TOOL_ARENA));
size_t arena_len_len = strlen(arena_len_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, arena_len_json, &arena_len_len);

char max_calls_json[] = "{\"key\":\"max_total_tool_calls\",\"value\":8}";
size_t max_calls_len = strlen(max_calls_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, max_calls_json, &max_calls_len);

int resp_fd = cchat_send(fd, SPEAR_CCHAT_SEND_FLAG_ENABLE_METRICS | AUTO_TOOL_CALL);

char buf[4096];
size_t len = 4096;
cchat_recv(resp_fd, buf, &len);

cchat_close(fd);
cchat_close(resp_fd);
```

## Implementation Notes

- Memory: the WASM side allocates `out_buf`, and the host writes into it.
- Tool callbacks: the guest should export a function table; the host calls by `fn_offset`.
- Errors: negative return values indicate failures; an optional `get_error` can be added later.
- Extensions: streaming can be enabled by setting a param like `"stream": true` via `cchat_ctl`.

Version: v1.0 (designed on 2025-12-16).
