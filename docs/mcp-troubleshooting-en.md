# MCP Troubleshooting

This note explains why the model might respond like:

> "I can't access external files or systems, including the MCP filesystem tools you mentioned"

and how to verify MCP is actually available in Spear.

## What the response means

That text is a normal model message (finish_reason = "stop"), not an MCP execution error.
It almost always means the OpenAI request did not include any callable `tools`, so the model had no way to invoke MCP.

## How MCP tools are injected (current implementation)

MCP tools are injected and executed only in the **cchat host API** auto tool-call loop:

- Tool injection: `cchat_inject_mcp_tools` in [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
- Tool execution: `cchat_exec_mcp_tool` in [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
- MCP registry sync (from SMS): [registry_sync.rs](../src/spearlet/mcp/registry_sync.rs)

If you are using a different call path (not cchat auto tool-call), MCP tools may not be attached.

## Required session params

MCP tool injection is gated by the chat session’s MCP params:

- `mcp.enabled`: boolean, must be `true`
- `mcp.server_ids`: array of strings, must include the server id (e.g. `"fs"`)

Where they come from (current code):

- Guest writes session-level params via `cchat_ctl_set_param` in [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
- Guest can inspect the current task/session-available MCP servers via `cchat_ctl(GET_AVAILABLE_MCP_SERVERS)` before setting `mcp.server_ids`
- Host applies task defaults at session creation via `cchat_create` → `cchat_apply_task_mcp_defaults` in [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
If either is missing, no MCP tools are injected and the model will respond as if tools do not exist.

Note: if the task has MCP policy in `Task.config`, `cchat_create` may auto-apply defaults for `mcp.enabled` / `mcp.server_ids`, so you may not need to set them manually.

## Tool names you should expect to see

The injected OpenAI tool names now use short provider-facing aliases so they stay below strict upstream function-name limits:

- Injected tool name format: `mcp_<server_slug>_<tool_slug>_<hash>`
- Runtime execution resolves that alias through a request-local catalog back to the real `(server_id, tool_name)`
- Routing still accepts legacy compat forms:
  - `mcp__...__...` (legacy encoded form)
  - `mcp.<server_id>.<tool_name>` (compat dot form)

See: [policy.rs](../src/spearlet/mcp/policy.rs) (`present_openai_mcp_tools`, `resolve_mcp_tool_target`, and `parse_namespaced_mcp_tool_name`).

## Symptom: "connection isn't active in this session"

If an MCP server requires a connect/select step before later tools can read data, this usually indicates session-state loss rather than a pure tool failure.

Current runtime behavior:

- Spear keeps one request-scoped MCP transport session per `server_id` during a single chat/tool loop
- `tools/list` and later `tools/call` reuse that same session
- the session is closed only after the host call finishes

If this symptom still appears after the fix, inspect whether:

- the failing tools are routed to the same `server_id`
- the server itself invalidates active connections between calls
- the chat loop is being restarted, which intentionally creates a fresh MCP request scope

## Symptom: websocket closes with code 1005 and Spearlet restarts

If connecting to an MCP-enabled endpoint immediately drops the websocket (for example code `1005`), the root cause can be the host-side chat bridge crashing before the first reply is written.

Current runtime expectation:

- synchronous cchat host calls may run on an already-active Tokio worker thread
- host-side MCP helpers must therefore re-enter async work through a runtime-safe blocking bridge
- directly calling `Handle::block_on(...)` from that worker thread can panic with `Cannot start a runtime from within a runtime`

When this happens in production, the typical external symptoms are:

- the upstream execution stream dies
- SMS disconnects the endpoint websocket
- Spearlet restarts and reconcile creates a replacement instance for the task

See the host-side bridge in [util.rs](../src/spearlet/execution/host_api/util.rs).

## Symptom: endpoint stays up but MCP tools are never injected or executed

If the endpoint no longer crashes, but MCP appears unavailable after the bridge fix, inspect whether the cchat path still wraps MCP helpers with more than one sync-to-async bridge.

Correct runtime shape:

- `cchat` is synchronous and may use one outer host-side bridge to enter async work
- `RequestScopedClient` and request-scoped MCP helpers should stay async end-to-end inside that bridge
- helper methods such as MCP `list_tools` / `call_tool` must not call another nested `block_on(...)`
- MCP timeout and output fallback constants are now centralized in `src/spearlet/mcp/budgets.rs`

Otherwise, the symptom is usually:

- MCP tool injection finishes with zero tools
- MCP tool execution never starts or silently stalls behind the nested blocking bridge

See the request-scoped MCP path in [cchat.rs](../src/spearlet/execution/host_api/cchat.rs).

## Common root causes

1. **MCP not enabled in params** (`mcp.enabled` / `mcp.server_ids` missing)
2. **SMS registry has no servers** (SMS did not bootstrap `--mcp-dir` / `SMS_MCP_DIR`, or the directory is empty)
3. **Spearlet has no MCP registry sync** (not connected to SMS, or SMS not providing MCP registry)
3. **Server not found** in registry snapshot (server id mismatch)
4. **No tools are exposed by the selected server** (the MCP server itself returns an empty `tools/list`)
5. **list_tools timed out / failed**, resulting in an empty tool list
6. **Task policy denied**: the task has MCP disabled or you tried to set server_ids outside task allowed set
7. **Node MCP server reports EPIPE**: the host timed out/cancelled and closed stdio, then the MCP server wrote a response (common when `tools/list` is slow)
8. **Nested-runtime panic in the host bridge**: synchronous host code tried to run MCP async work with an unsafe `block_on`, causing the endpoint websocket to drop and Spearlet to restart
9. **Nested sync bridge in cchat MCP helpers**: the outer cchat bridge was fixed, but MCP helper methods still used another inner `block_on`, preventing MCP injection/execution from progressing correctly

## What to check

- Does the response contain `choices[0].message.tool_calls`?
  - If not present, tools were likely not attached or the model chose not to call tools.
- Spearlet logs for registry sync:
  - `MCP registry watch start failed`
  - `MCP registry watch ended`
  - These indicate SMS connectivity / MCP registry issues.
- Session server selection:
  - `mcp.server_ids` must include the MCP server you expect to use.
