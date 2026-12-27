# Object Safe Deletion and Consumer Tracking Design

This document proposes the next design phase for SMS object lifecycle management so object deletion becomes safe, explainable, and aligned with task lifecycle semantics.

## Problem

The current object model already allows a task executable to reference one object by structured `object_key`, but object deletion still only checks:

- `ref_count > 0`
- `pinned = true`

This is not sufficient for task safety because:

- a task can still reference an object while the object's `ref_count` remains `0`
- deleting that object breaks the task only later at runtime or readiness evaluation
- operators cannot see which tasks currently depend on one object

The current model is therefore "delete first, detect damage later", while the desired model is "detect impact first, then block or explicitly override".

## Current Status

The current repository now implements Phase 2 for `task_executable` consumers:

- `DELETE /admin/api/objects/{key}` rejects deletion when the authoritative consumer store still has active consumers
- `GET /admin/api/objects/{key}` includes `active_consumer_count`, `blocking_delete`, and `consumer_kinds`
- `GET /admin/api/objects/{key}/consumers` reads the durable consumer store instead of scanning task snapshots
- task register / update / delete lifecycle paths now maintain consumer records automatically
- HTTP gateway and Web Admin reuse the runtime-injected repository instance instead of creating a second store from config
- Web Admin shows a `Used By` section and disables delete while active task consumers exist

The remaining follow-up is to extend the same model beyond task executables when new consumer kinds become first-class.

## Goals

The design should:

1. prevent deleting an object that is still referenced by active task configuration
2. show which tasks and executions depend on that object
3. keep object lifecycle and task lifecycle consistent
4. avoid mixing business references with storage-retention semantics
5. support future consumer kinds beyond task executables

## Non-Goals

This phase does not:

- redesign the full object catalog key format
- remove `ref_count` or `pinned`
- introduce automatic cascading task deletion when an object is deleted
- solve every garbage-collection policy for execution artifacts

## Design Principles

### 1. Consumer Relationships Are First-Class

Object usage should be represented by explicit consumer records, not inferred ad hoc from strings or temporary scans.

### 2. Business References and Retention Are Different

Business references answer "who depends on this object".

Retention answers "should the bytes remain stored".

These are related but not identical, so they should not be collapsed into one counter.

### 3. Safe Deletion Is the Default

If an object still has active consumers, normal deletion must be rejected with a structured conflict response.

### 4. Impact Must Be Visible

Operators should see object consumers before deletion, not only after a task becomes blocked.

## Proposed Model

### Object Metadata

Keep the existing object metadata such as:

- `key`
- `classification`
- `state`
- `ref_count`
- `pinned`

### Object Consumer Record

Add a new authority record owned by SMS:

```text
ObjectConsumerRecord
- object_key
- consumer_kind
- consumer_id
- consumer_display_name
- consumer_status
- task_id (optional)
- execution_id (optional)
- created_at_ms
- updated_at_ms
```

### Consumer Kinds

Initial kinds:

- `task_executable`
- `execution_artifact`

Future kinds can be added without changing the delete contract.

### Consumer Status

Recommended statuses:

- `active`
- `releasing`
- `released`

For deletion checks, only `active` blocks normal deletion.

## Lifecycle Rules

### Task Create

When task creation stores an executable object reference:

- create one `task_executable` consumer record
- keep it `active`

### Task Update

When task executable changes:

- mark the old consumer as `released`
- create or activate the new consumer

### Task Delete

When task deletion begins:

- keep the consumer `active` while the task is still logically present

When task deletion is fully finalized:

- mark the consumer `released`

This matches the current task deletion model, where task cleanup can remain pending until runtime state is fully reconciled.

### Execution Artifacts

Execution artifacts may continue using `ref_count` and classification-specific cleanup at first.

Later phases can migrate them to the same consumer model if needed.

## Delete Policy

### Default Delete

`DELETE /admin/api/objects/{key}` should:

1. load object metadata
2. load active consumer records
3. reject deletion when active consumers exist
4. reject deletion when the object is pinned
5. proceed only when the object has no active consumers and is not pinned

### Conflict Response

Recommended failure:

```json
{
  "success": false,
  "error": "OBJECT_IN_USE",
  "message": "object is still referenced by active consumers",
  "consumers": [
    {
      "kind": "task_executable",
      "consumer_id": "task-123",
      "task_id": "task-123",
      "consumer_status": "active",
      "task_status": "running",
      "active_instances": 1,
      "running_executions": 1
    }
  ]
}
```

### Force Delete

Not recommended in the first phase.

If force delete is introduced later, it should:

- be admin-only
- require explicit `force=true`
- record audit logs
- still refuse deletion when a running execution directly depends on the object

## API Additions

### List Object Consumers

- `GET /admin/api/objects/{key}/consumers`

Current response shape:

```json
{
  "key": "obj-1",
  "consumers": [
    {
      "kind": "task_executable",
      "consumer_id": "task-123",
      "consumer_display_name": "demo-task",
      "consumer_status": "active",
      "task_id": "task-123",
      "task_name": "demo-task",
      "task_status": "active",
      "endpoint": "demo-endpoint"
    }
  ]
}
```

### Object Detail Expansion

`GET /admin/api/objects/{key}` now includes a lightweight summary:

- `active_consumer_count`
- `blocking_delete`
- `consumer_kinds`

The full consumer list remains in the dedicated endpoint.

## UI Design

### Object Detail

Add a `Used By` section showing:

- consumer kind
- task name or task ID
- task status
- endpoint when available

### Delete Dialog

Before deletion, the dialog should show:

- whether deletion is blocked
- how many consumers exist
- which tasks are affected

### Navigation

Add links:

- object detail -> task detail
- task detail -> referenced object detail

## Why This Is Better Than Only Using `ref_count`

Using only `ref_count` is too weak because it cannot reliably answer:

- which task is using this object
- whether the reference is still active
- whether the impact is only retention-related or business-critical

The consumer model keeps `ref_count` for retention while using explicit records for business safety.

## Migration Plan

### Phase 1: Safety Patch

- reject deletion when any task currently references `object_key`
- compute the blocking task list at delete time
- return a structured conflict response
- expose the scan result in admin detail and the `Used By` UI

Status: implemented.

### Phase 2: First-Class Consumer Store

- add persistent object consumer records
- maintain them on task create, update, status changes, and delete finalization
- replace on-demand task scans with the authoritative consumer store
- keep `GET /admin/api/objects/{key}/consumers` backed by those records
- retain released history while only active records block deletion

Status: implemented for `task_executable` consumers.

### Phase 3: Advanced Lifecycle Controls

- add audit trail for object deletion attempts
- consider soft-delete or archived states
- optionally add guarded admin override

## Recommended Direction

The cleanest design is:

- explicit object consumer records
- task lifecycle automatically maintains `task_executable` consumers
- object deletion is blocked by active consumers
- UI always shows who is using one object

This keeps control-plane behavior predictable and prevents task breakage from appearing only after deletion.

## Related Documents

- [object-storage-admin-api-en.md](./object-storage-admin-api-en.md)
- [object-storage-frontend-design-en.md](./object-storage-frontend-design-en.md)
- [rustfs-object-storage-design-en.md](./rustfs-object-storage-design-en.md)
