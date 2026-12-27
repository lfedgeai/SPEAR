# Task-level MCP server subset selection: Design (EN)

## Background

In real deployments, a task usually needs only a small subset of MCP servers (e.g. `gitlab` + `fs`), not the full MCP registry. Exposing everything to the model tends to:

- Increase cost and latency: injection needs `tools/list` per enabled server
- Reduce reliability: one flaky server degrades the whole experience
- Expand security risk: more visible tools increase the attack surface
- Hurt tool choice quality: the model is more likely to pick the wrong tool among many

We need a task-level MCP subset selection mechanism that stays aligned with the current architecture boundaries while being **default-minimal, governable, auditable, and extensible**. (Invocation-level override can be added later if needed.)

## Current state (based on existing code)

### Builtin Core Boundary

Builtin `core` and external MCP servers share task authorization and session selection. New SMS tasks persist `mcp.enabled=true`, default IDs `["core"]`, and an allowlist equal to the default IDs. Explicit false, empty lists, and supplied allowlists are preserved. Existing tasks are not migrated or implicitly granted core access.

Wasm discovery merges both kinds into `servers`, with `kind`, `is_selected`, and `is_available`. There is no core-specific availability flag. Builtin availability uses trusted context: mailbox requires a nonblank instance ID; ProjectFS requires nonblank Task and execution IDs. An unavailable builtin includes `unavailable_reason`. External availability means a registry entry exists, not a successful network health check. File operations still enforce Project permissions.

The Admin capability list merges shared builtin metadata with external records; core is read-only and remains visible with a warning if the external registry is unavailable. The creation UI defaults MCP on and inherits catalog selections, but preserves explicit deselection and submits false/empty lists. Empty default selections are valid. SMS registry storage remains external-only; builtin IDs cannot be overwritten or deleted.

Disabling MCP suppresses all MCP tools, including core, without disabling guest tools or file hostcalls. Discovery, injection and dispatch respect task permission and session selection; dispatch also rejects unadvertised builtin calls. Debug logs record the session switch, selected IDs and injected count without arguments.

Rust `ChatRequestContext::send_default()` / `send_with_defaults()` and JS/Boa enable automatic calling when guest tools are registered, or when MCP is enabled and a selected MCP capability is available. Explicit low-level `send(0)` remains single-turn. Update SMS, Spearlet, the Admin bundle, and rebuild SDK consumers for the new discovery schema. Upload rebuilt Wasm as a new object; rebuilding locally does not replace existing task artifacts.

### MCP tool injection entrypoint (data plane)

Spearlet injects MCP tools before sending Chat Completions:

- Injection: [`src/spearlet/execution/host_api/cchat_mcp.rs`](../src/spearlet/execution/host_api/cchat_mcp.rs)
  - `cchat_inject_mcp_tools`: reads `snapshot.mcp` (the in-memory `McpSessionParams`), calls `tools/list` for selected servers, and injects tools
- Policy helpers: [`src/spearlet/mcp/policy.rs`](../src/spearlet/mcp/policy.rs)
  - `present_openai_mcp_tools`: converts server-returned tools into short provider-facing OpenAI tool defs
  - `resolve_mcp_tool_target`: resolves request-local aliases back to `(server_id, tool_name)`
  - `parse_namespaced_mcp_tool_name`: keeps accepting legacy `mcp__...__...` and `mcp.<server_id>.<tool_name>` forms for compatibility

This means subset selection is already supported at runtime; what’s missing is a clean way to populate the chat session’s `McpSessionParams` from task intent.

### Current implementation scope (important)

As of the current code:

- Supported: task-level policy from `Task.config` is auto-applied to chat session params, with hostcall-level enforcement.
- Not supported: per-invocation override via invocation metadata/context_data (e.g. `mcp.server_ids` in metadata). This is intentionally deferred.

### MCP registry (control plane)

SMS owns the registry and can bootstrap it from a directory:

- Directory bootstrap: [`src/sms/service.rs`](../src/sms/service.rs) (`bootstrap_mcp_from_dir`)
- Registry proto: [`proto/sms/mcp_registry.proto`](../proto/sms/mcp_registry.proto)

Each `McpServerRecord` includes:

- `budgets`: timeout/concurrency/output limits

This is the basis for platform governance.

## Goals and non-goals

### Goals

- Support task-level default MCP server subset (default subset)
- Preserve a layered policy model: platform governance → task constraint → session selection (explicit session params; if absent, use task default)
- Failure-tolerant: empty subset means “inject none” (not “fail the task”); one server failure doesn’t affect others
- Auditable: record the effective server/tool set and rejection reasons

### Non-goals (not required in the first iteration)

- No mandatory new DB schema or complex UI
- No requirement to fully standardize secret/auth resolution for HTTP transports (can be added later)

## Design principles (industry best practices)

1. Minimal creation defaults: new tasks select only core; external servers require explicit opt-in. Existing unconfigured tasks remain disabled.
2. Layered narrowing: each layer can only reduce permissions, never expand them
3. Stable external naming for tools to avoid collisions and improve auditability, while keeping provider-facing names within upstream limits
4. Observability-first: injection/execution should emit structured logs/metrics
5. Minimize changes: reuse the existing `cchat_ctl_set_param` + `cchat_create` control path

## Core design: three-layer policy + subset composition

### Three layers

1. **Platform layer (SMS registry)**
   - Which MCP servers are eligible
   - Per-server `budgets`
2. **Task layer (task default + upper bound)**
   - Task default enabled servers (default subset)
   - Task maximum allowed servers (allowed subset / upper bound)
3. **Session layer (chat session params selection)**
   - Requested subset for this chat session (usually task defaults, or explicitly narrowed by the WASM guest)

Effective set = `platform_allowed ∩ task_allowed ∩ session_requested` (if session request is absent, use task_default).

### Subset composition algorithm (recommend as a pure function)

Inputs:

- `registry_servers`: registry snapshot (server_id → record)
- `task_policy`: task defaults and constraints
- `session_policy`: session request from chat session params (optional)

Outputs:

- `effective_server_ids`: servers effectively injected in this chat session
- `decision_log`: exclusion reasons (missing env, not allowed, unknown server, etc.)

Rules:

1. `platform_allowed_server_ids = builtin_catalog.keys() ∪ registry_servers.keys()`
2. `task_allowed_server_ids`:
   - if not explicitly provided, default to `task_default_enabled_server_ids` (least privilege)
3. `requested_server_ids`:
   - if session params provide it: use it
   - else: use `task_default_enabled_server_ids`
4. `effective_server_ids = requested ∩ task_allowed ∩ platform_allowed`
5. Per-server:
   - if `tools/list` fails: inject none for this server (do not affect other servers)

## Configuration and data model (phased rollout)

We recommend two phases:

- Phase A: no proto changes; use `Task.config` for MCP selection policy (fastest)
- Phase B: add Profiles/Bundles and server tags (governance upgrade)

### Phase A: encode task-level subset policy in Task.config

`Task` already has `config: map<string,string>` (see [`proto/sms/task.proto`](../proto/sms/task.proto)). Define these keys (values as JSON strings):

- `mcp.enabled`: `"true" | "false"`
- `mcp.default_enabled_server_ids`: JSON array string, e.g. `["gitlab","fs"]`
- `mcp.allowed_server_ids`: JSON array string (optional; if absent, equals default)

#### Relationship between allow and default (key semantics)

Treat these as two different sets with a strict relationship:

- `default_enabled_server_ids` (Enabled by Default):
  - the servers enabled by default when the session does not explicitly override
  - meant to be the smallest “works out of the box” set
- `allowed_server_ids` (Allow / upper bound):
  - the maximum set the task is allowed to ever use
  - a hard ceiling: session params (and task code) can only narrow within this set

Invariants:

- `default_enabled_server_ids ⊆ allowed_server_ids`
- Empty `default_enabled_server_ids` is valid: no MCP capability is selected until the application explicitly selects an allowed one.

Two common patterns:

1. **Least privilege (recommended default)**: `allowed_server_ids = default_enabled_server_ids`
2. **Larger allow, smaller default**: `allowed_server_ids ⊃ default_enabled_server_ids` (reserve room for session-level narrowing)

Recommended semantics:

- The runtime parser disables MCP unless `mcp.enabled=true`; task creation persists this switch as true by default.
- If `allowed_server_ids` is not set, treat it as `default_enabled_server_ids` (least privilege)
- If session params request servers outside `allowed_server_ids`, reject the request (and optionally record a reason)

#### Phase A integration points (aligned with the existing code)

The injection path depends on `ChatSessionState.mcp` (`snapshot.mcp`), typically populated via `cchat_ctl_set_param`. Phase A needs an automatic bridge:

- Before the first chat send, parse task.config into a structured `McpTaskPolicy`
- Compute the effective subset from task policy only (invocation-level override is deferred)
- Populate chat session defaults:
  - `cchat_create` applies task defaults via `cchat_apply_task_mcp_defaults`
  - Guest can further narrow via `cchat_ctl_set_param` (but cannot expand beyond task policy)

Implementation detail: task config parsing and enforcement is implemented in [`src/spearlet/mcp/task_subset.rs`](../src/spearlet/mcp/task_subset.rs) and enforced in [`src/spearlet/execution/host_api/cchat.rs`](../src/spearlet/execution/host_api/cchat.rs).

### Phase B: Profiles/Bundles and server tags

As MCP server counts grow, hardcoding server_id lists in each task becomes hard to maintain. Common production patterns:

- **Profile/Bundle**: `profile_name -> server_ids[]`
- **Tags/Labels**: servers have tags; tasks request by tags (e.g. `["scm","search"]`) which maps to server_ids

Phase B options:

1. Add a profiles config in SMS (file-based or DB-backed)
2. (Optional) add Web Admin UI to manage profiles
3. Extend task config:
   - `mcp.profile = "code-review"`
   - `mcp.profile_overrides` to further narrow

Why Phase B is worth it:

- Lower task configuration overhead
- Central governance and auditability (profile changes can be reviewed)
- Environment isolation (dev/staging/prod profiles)

## Runtime behavior and failure policy

### Missing environment variables / server unavailable

If env references can’t be resolved, `tools/list` fails and injection for that server becomes empty. This matches the current MCP client facade resolution path in `client/mod.rs` plus the error-swallowing behavior in `cchat_inject_mcp_tools`. Recommended as an explicit contract:

- A single server injection failure only affects that server
- If the final injected set is empty, the chat still proceeds (the model just sees no MCP tools)

### Empty subset

- If `mcp.enabled=true` but the effective subset is empty, emit a warning and continue (unless you add a future “require at least one server” flag).

## Security and compliance

- All MCP servers must be registered and governed via SMS registry (platform allowlist)
- Task layer can only narrow, never expand
- Audit logs should include server_id, tool_name, and denial reasons

## Observability (recommended)

Suggested logs/metrics (to implement during rollout):

- `mcp_injection_total{server_id,status}`: injection attempts (success/failed/denied)
- `mcp_list_tools_latency_ms{server_id}`: list latency
- `mcp_effective_servers{task_id}`: effective server list per session (as structured log fields)
- `mcp_denied_reason{server_id,reason}`: reason distribution (unknown_server/not_allowed/env_missing/list_timeout/etc.)

## Migration plan

- Phase A: enable for a small set of tasks using `Task.config`, validate latency/cost improvements
- Phase B: introduce profiles and gradually replace `default_enabled_server_ids` with `profile` references
- Final: standardize subset selection as a platform capability with optional UI and governance workflows

## Appendix: examples

### Task.config example

```json
{
  "mcp.enabled": "true",
  "mcp.default_enabled_server_ids": "[\"gitlab\",\"fs\"]",
  "mcp.allowed_server_ids": "[\"gitlab\",\"fs\",\"duckduckgo-search\"]"
}
```

### Session override example (narrow to a smaller subset)

- Request `gitlab` only via chat session params (using `cchat_ctl_set_param`):
  - `mcp.server_ids=["gitlab"]`
  - The host validates `gitlab ∈ task.allowed_server_ids`; otherwise it rejects with `-EACCES`.
