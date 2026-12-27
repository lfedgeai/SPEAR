# Project and Resource Access Design

Status: P1 foundation and Project-shared read-only files implemented. Execute authorization and P4 remain planned. The [current file contract](./project-file-access-en.md) supersedes the earlier Task-manifest intersection design in this roadmap.

**Current file behavior:** Project `ProjectFileBinding` records directly grant all existing and future direct tasks access. No `Task.files` subset is required; no parent/child inheritance exists. `project_file` consumers protect configured Objects, and grants block Project deletion. The broader `ProjectObjectGrant`, `ProjectAccessService`, execute/readiness checks and `project_object`/`task_file` consumers discussed below remain future design, not shipped API.

## 1. Core Decision

A Project organizes tasks and bounds their resource-use permissions. Tasks declare resource usage but cannot expand permissions. Authorization remains separate from resource storage, scheduling, and user authentication.

```text
Project
  |-- Subprojects (at most 3 levels, including root)
  |-- Tasks (each task belongs to exactly one project)
  |-- Object grants (initially: read and executable use)
  |-- AI backend grants (later)
  `-- External MCP grants (later)

File access = current bindings of the Task's direct Project
```

For example, a Project binds A/B/C; all of its direct tasks can read A/B/C through MCP and hostcalls. Adding D exposes D to existing and future direct tasks immediately. Tasks in another Project do not gain access.

## 2. Minimal Data Model

| Entity | Initial fields and responsibility |
| --- | --- |
| `Project` | `project_id`, immutable `parent_project_id` (empty for root), `name`, `description`, creation/update timestamps; server-generated UUID identity. |
| `Task.project_id` | Required typed field, immutable after creation; never inferred from metadata, environment, or endpoint. |
| `ProjectObjectGrant` | `project_id`, `object_key`, and the set of allowed object operations. |
| `ProjectFileBinding` | Implemented read-only `{binding_id, path, object_key}` shared by direct tasks; no Task manifest. |

Initially define only `read` and `execute`, with neither implying the other. `execute` permits runtime infrastructure to fetch an object as the task executable, not guest access to arbitrary bytes; `read` does not grant executable use. Neither grants modification, deletion, or delegation rights. Operations are typed; reject unknown operations and arbitrary policy JSON.

Start with concrete `ProjectObjectGrant`, not a general Resource plugin layer with only one implementation. Later MCP/backend grants retain their domain entities and typed permissions behind the same Project access-service boundary. Provider names remain open strings; Project does not introduce provider enums.

The runtime creates Project/grant repositories with the same metadata KV and injects them into services. Tasks remain in their existing repository and object contents remain in BlobStore. Do not create per-project KV stores, buckets, or backend instances.

## 3. Ownership Is Not Authorization

A Project owns its Tasks. Objects, backends, and MCP servers initially retain their existing independent identities. Grants allow resource sharing across projects without copying bytes or backend instances.

Initially, trusted platform administrators manage projects and grants. Member-managed uploads, resource ownership, or cross-project sharing would require a separate delegation policy. Never let arbitrary users grant themselves access merely by knowing a resource ID.

Project resource-use rights, Project membership administration, and resource management rights are different concerns. This proposal covers the first and task ownership, not full multi-tenant IAM. Resource users do not automatically receive backend secrets or object deletion rights.

## 4. Planned General Resource Enforcement

This section describes future generalized authorization, especially executable grants. Current file reads are enforced directly in `src/sms/project_files.rs` through `ProjectService`.

Add a small SMS `ProjectAccessService` over existing task and new project/grant repositories. It resolves a trusted task's project and authorizes concrete resource operations; it performs neither file I/O nor model routing.

| Entry point | Required check |
| --- | --- |
| Task creation | Project exists; caller may create tasks; object executable has `execute`; future file bindings have `read`. |
| New execution/instance reuse | Execution dependencies remain authorized; cached executables cannot bypass checks. |
| Executable fetch | Verify task binding and project `execute` before infrastructure reads the payload. |
| Core MCP files and Wasm fs | `TaskFileService` uses the same access service to check path binding and current project `read`. |
| Project resource lists/pickers | Server-side filtering by grants and usage; UI filtering is not enforcement. |

Runtime/server code resolves project_id from task_id. Guests and models cannot select a different project. A project_id in an API request locates a resource; it is not an authentication credential. Direct-ID queries, lists, and mutations must also check the caller's management rights.

Initially, object-use paths check current SMS authorization online, without durable authorization copies in ArtifactSpec or FDs. Return an explicit access-denied classification; readiness distinguishes denied access, missing objects, and unavailable storage. Readiness is diagnostic and never replaces actual enforcement.

Raw object downloads, arbitrary URI executables, WASI preopens, native process files, and external MCP can bypass object grants. Keep raw interfaces infrastructure-only; task-originated downloads must pass task/project checks. Non-object URI/process/container sources initially remain an explicit platform-administrator privilege, not a claimed part of Project object isolation. Untrusted deployments should disable uncontrolled sources and network bypasses. The file proposal's deployment isolation requirements continue to apply.

## 5. Planned General Grant Changes

For implemented files, use the current file contract: Project catalogs are mutable, all direct tasks share them, and stale FD binding IDs remain revoked even after regrant. The Task-specific declarations below belong to the older generalized proposal.

Project grants are mutable; task project_id and file bindings initially are not. Grant mutation and authorization need a defined ordering: checks starting after a successful revocation response must not see the old allow state. Implement this inside the shared coordination boundary for the initial single-writer SMS; eventual event delivery alone is insufficient.

- Revoking `read` denies the next read on already-open file FDs; an FD is not a permanent authorization token.
- Guest file lists include only declared and currently authorized bindings. Admin task detail retains the complete declaration and marks invalid bindings.
- Revoking `execute` blocks new executions and reloads, even when the runtime caches the payload.
- Already admitted reads may complete, and delivered bytes cannot be recalled. Existing executions are not automatically killed; use the existing cancel/terminate facility as a separate operation.
- Refresh affected task readiness, but enforcement must not wait for that asynchronous diagnostic update.
- Missing grants/projects and unavailable authorization storage fail closed, without global/default fallback.

Do not add recall of downloaded bytes, globally instantaneous termination, or distributed leases in the first version.

## 6. Planned General Deletion Protection

Implemented file grants use one `project_file` consumer per binding, not the proposed `project_object`/`task_file` combination below. The file lifecycle boundary and its limits are documented in the current file contract.

Grants answer whether a resource may be used; consumers identify remaining configuration dependencies. Revocation must not automatically delete tasks, content, or task consumers.

Treat enabled project object grants as declared dependencies with a `project_object` consumer, preventing deletion of project-configured resources even before a task exists. Maintain one record per `(project_id, object_key)`, regardless of how many operations are granted.

Revoking the last operation releases the project consumer. Referencing `task_executable`/`task_file` consumers remain, and the task becomes unavailable. Delete the object only after all project/task references are released and other retention conditions permit it. Regranting access can restore use without fabricating or rebuilding a task.

The current consumer model is primarily task-indexed. Add explicit project ownership indexing and idempotent synchronization; do not store project IDs in task_id. Reverse indexes never become the permission authority.

Task creation, grant changes, consumer creation, and object deletion share one lifecycle coordination boundary, with partial-write and restart reconciliation tests. Existing KV batches are not transactions; process-local locks do not protect multiple SMS writers. Retain the file proposal's single-writer-first and fail-closed recovery constraints rather than creating another lock framework.

Project deletion defaults to restrict: reject while tasks (including deleting tasks), subprojects, or future object grants remain. Require explicit dependency cleanup, never cascade-delete shared resources. Historical executions/logs retain trusted project_id ownership so task deletion does not turn them into unscoped data.

## 7. API, UI, and Existing Data

Suggested minimal management interfaces:

| Interface scope | Capability |
| --- | --- |
| `/admin/api/projects` | Create and list. |
| `/admin/api/projects/{project_id}` | Detail, name/description updates, restricted deletion. |
| `/admin/api/projects/{project_id}/objects` | List granted objects and allowed operations. |
| `/admin/api/projects/{project_id}/objects/{object_key}` | Idempotently set operations or revoke; trusted resource administrators only. |
| Task API | Require project_id at creation, allow project filtering, return ownership. |

UI flow: create/select Project, configure resource grants in Project detail, then create tasks inside it. File pickers show `read` objects; executable pickers show `execute` objects with compatible types. Changing Project clears incompatible form selections; servers still revalidate.

Do not change global endpoint uniqueness or prefix task IDs with project names. Existing task/instance scheduling remains unchanged; Project is not another scheduling layer.

Existing tasks require a one-time explicit Project mapping and minimal grants for known executable references, or user-approved recreation of development data. Missing mappings block migration/affected task startup with diagnostics, not an automatically all-powerful default project. Report affected tasks and grant changes before migration; never delete data without approval.

### P1 Implemented Contract

- `sms.ProjectService` exposes create/get/list/update/delete over the existing trusted SMS gRPC transport. Web Admin uses that service, not another repository instance.
- Project records are protobuf values under `project:record:{project_id}` in the runtime-owned metadata KV. Persistence follows the configured backend; `memory` does not survive process restarts.
- HTTP create returns `201` and a Project object; get/update return the object; list returns `{projects, total_count, max_depth}`; delete returns `{success: true}`. Validation/not-found/dependency errors return `400`/`404`/`409`. These routes retain the existing admin authentication boundary.
- Create/update accept `name` and optional `description`. Names are trimmed, nonempty, at most 128 UTF-8 bytes, with no control characters. Descriptions allow at most 4096 UTF-8 bytes. IDs are server-generated canonical UUIDs and cannot be edited.
- Project lists use `offset >= 0` and `limit` from 0 to 200 (0 means 100), ordered by ID. Task lists accept optional exact `project_id`, applied before counting, sorting and pagination. Omitting it lists all projects for trusted administrators; it is not a tenant authorization check.
- Both task creation APIs require `project_id`; task detail/list/deleted snapshots return it. Snapshot updates reject changes to existing ownership. Endpoint uniqueness remains global.
- Registration holds the shared Project membership read lock until task persistence completes; deletion takes the write lock and checks authoritative snapshots, including deleting tasks. This is single-writer SMS coordination, not multi-process transaction safety.
- `/projects` displays a collapsible directory on the left and the selected project's existing Task workflow on the right (stacked on smaller screens). Selection is stored in `?project_id=...`; switching directories resets task search, pagination and open dialogs. Only directly owned tasks are listed, not descendants. Task creation defaults to the selected project, but still allows explicit project selection. Resource pickers are not grant-filtered until P2.

### Project Hierarchy

Use a single immutable parent reference, with no closure table, materialized paths, separate subtree store or move API. SMS hardcodes `MAX_PROJECT_DEPTH = 3`: root is level 1, its child level 2, grandchild level 3. The list response exposes this limit so the UI does not duplicate policy. Create accepts optional `parent_project_id`; omitted or empty means root. A nonempty parent must exist. Updating metadata cannot change the parent; HTTP rejects unknown parent fields on update.

Project creation validates the ancestor chain while holding the same membership write lock used by deletion. Parent links never change and IDs are server-generated, so supported writes cannot create cycles. A fourth level is rejected with `FailedPrecondition` / HTTP `409` before any record is written. Existing flat Project records have an empty parent and remain roots.

**Only empty leaf projects can be deleted.** Any direct task, including deleting tasks, any direct subproject, or any file binding blocks deletion. Descendants must be removed from leaves upward after their tasks and file bindings are removed. There is no cascade. A parent with no direct tasks but a nonempty child is still protected.

The admin loads all bounded listing pages before building the directory, links by ID independently of page order, and sorts siblings by name/ID. Inconsistent catalogs (missing parents, duplicate IDs or cycles) show a retryable error, never a silently incomplete tree. This reuses the current modest-sized admin catalog; large-catalog lazy loading and transactional snapshot pagination are not introduced. Hierarchy does not add grant inheritance or broaden the exact Task `project_id` filter.

Creating a child uses the same endpoint:

```json
{"name":"Evaluation","parent_project_id":"<existing-parent-project-id>"}
```

Regression coverage includes level 3/4 boundaries, missing parents, persisted parent links, child/task deletion protection, both creation/deletion lock orders, HTTP rejection of reparenting, multi-page catalogs, tree selection/collapse, direct-task filtering and task-form project defaults.

### Admin UI Consistency

The directory, selected-project summary, loading/error states and empty states reuse the admin's shared `Card` surface and spacing. Tree navigation uses the shell's selected/hover colors and visible keyboard focus. Project selectors use the existing input theme tokens. Metadata dialogs use a compact width, spaced field labels and right-aligned actions; deletion uses the shared destructive button variant. Long project names wrap in summaries and remain truncated with full-path tooltips in the tree. Edit/delete actions retain project-specific accessible names without repeating long names on their buttons.

The shared Task list uses matching 14-track header/row grids for its existing column spans. In narrow panels, its minimum-width table scrolls horizontally inside the card, and the toolbar wraps without squeezing the heading. Standalone Tasks and Project-scoped Tasks use the same layout.

`DialogHeader` accepts the same optional `className` override as other UI primitives. Short Project dialogs use a static header to avoid overlapping the first field; other dialogs retain their existing sticky-header default.

These are presentation changes only: project hierarchy, deletion restrictions, pagination, task scoping and resource authorization are unchanged. Verification uses the existing Project/Task interaction tests plus browser checks for light/dark theme rendering.

Example request bodies, after creating a Project through `POST /admin/api/projects`:

```json
{"name":"Research","description":"Experiment tasks"}
```

Use its returned ID with `POST /admin/api/tasks` (or `/api/v1/tasks`):

```json
{"project_id":"<returned-project-id>","name":"worker","endpoint":"worker","version":"v1","priority":"normal"}
```

### Upgrade Gate

No migration command is shipped in P1. SMS startup checks every persisted task's Project before restoring tasks; a missing/invalid ID or unavailable Project store stops startup with the affected task ID. It does not mutate or delete records.

For an existing deployment: stop writers and back up both task and metadata KV; inventory task-to-project mappings and obtain explicit approval; implement and validate an offline migration that creates Project records and sets each snapshot's typed ID while preserving all other fields and indexes; verify every task resolves to an existing Project before restarting. The immutable runtime update API is not a migration API. Do not deploy P1 onto legacy task data until that migration is ready. For disposable development data, recreation also requires explicit approval. P2 will separately inventory and migrate grants; P1 does not infer them.

## 8. Later Resource Integration

| Resource | Boundary and considerations |
| --- | --- |
| Objects | Initial implementation; separate `read` from `execute`. |
| AI backends | Later grant invocation by stable backend_id, enforced during candidate selection and before dispatch; default model and fallback paths must comply. Capability checks remain orthogonal. |
| External MCP | Later grant server use by server_id; existing Task/session subsets can only narrow it, with checks at tool execution. |
| Credentials | Server-side dependencies of backend/MCP configuration; invocation rights do not allow secret reads. Do not initially expose credentials as guest-visible resources. |
| Core MCP | A builtin entry point is not blanket authorization; files use object grants, while mailbox and other domains need their own later scoping design. |

Explicitly label resources not yet integrated as not Project-isolated. Adding project_id to tasks does not establish all-resource isolation.

## 9. Delivery and Acceptance

P1 and the read-only part of P2/P3 are implemented together through the current Project file catalog. Full P2 remains incomplete; file reads do not depend on future executable authorization.

1. **P1: Project foundation (implemented).** Model, repositories, CRUD, typed task ownership, filtering/detail, and the upgrade gate above. Tests cover required/missing projects, immutable ownership, restricted deletion, concurrent registration/deletion, filtering before pagination, shared storage and HTTP/UI flows. Tenant-level cross-project query authorization is not implemented; all queries remain trusted-admin operations.
2. **P2: Object authorization.** Grants, access service, executable fetch/reused-instance execution checks, project consumers, revocation/readiness, and recovery reconciliation. Test read/execute separation, guessed IDs, cache bypass prevention, concurrent revoke/create/delete, and fail-closed storage errors.
3. **P3: File access (read-only implemented).** Project configuration, direct-Task sharing, MCP, shared Wasm hostcalls and low-level SDK bindings use one SMS authorization path. Tests cover same-project sharing, cross-project denial, revoked open FDs, live grant changes and byte/cursor behavior. Deployment isolation, live storage validation and broader fault/load testing are separate acceptance work.
4. **P4: Other resources.** Integrate AI backends and external MCP individually; define revocation/cache semantics and cover all fallback paths before claiming isolation for each.

P1 alone provides organization, not resource isolation. Member roles, organization trees, policy DSLs, quotas/billing, full network isolation, and cross-project inheritance are outside the initial scope.

## 10. Related Documents

- [Chinese version](./project-resource-access-design-zh.md)
- [Project-authorized task file access](./task-file-access-design-en.md)
- [Implemented Project file access](./project-file-access-en.md)
- [Object safe deletion](./object-safe-deletion-design-en.md)
- [Existing MCP task subset design](./mcp-task-subset-design-en.md)
