# Running Execution Reconciliation

## Overview

SMS now performs automatic reconciliation for persisted executions that remain in `running` after their backing instance can no longer prove liveness.

This closes the gap between:

- the spearlet manager persisting `running` early, and
- terminal state updates that still depend on async completion or fatal-exit signals.

## Why stale `running` happens

An execution is written as `running` before asynchronous work fully completes. The final status is normally produced later by:

- a completion event from the runtime, or
- a synthesized failure when the current spearlet process observes a runtime fatal exit.

The async inflight tracking lives in memory. If the process restarts or the completion path is interrupted, the persisted execution record can remain stuck in `running`.

## SMS-side reconciliation

To make this self-healing, SMS now reconciles stale `running` executions in two places:

- once during SMS startup, after existing startup cleanup steps finish
- periodically inside the existing cleanup loop

The periodic pass reuses the existing `cleanup_interval` cadence and evaluates liveness using the same instance freshness window derived from `heartbeat_timeout`.

## Reconciliation rules

SMS scans persisted executions whose status is `running` and marks them as failed when any of the following becomes true:

- the referenced task record is missing
- the referenced task is already in `deleting`
- the referenced instance record is missing
- the instance is no longer active and fresh
- the instance is still fresh, but its `current_execution_id` has moved away from the execution for longer than one stale window

Fresh and current executions are left untouched.

Task deletion also performs an eager reconciliation pass before the task record is removed. This closes any remaining `running` executions for the task with a terminal state immediately, instead of waiting for the next periodic cleanup pass.

## Resulting state

When SMS reconciles a stale `running` execution, it:

- changes status to `failed`
- sets `completed_at_ms`
- advances `updated_at_ms`
- republishes the execution through unified events

SMS also annotates the execution metadata with:

- `stale_running_reconciled=true`
- `stale_running_reason=missing_task | task_deleting | task_deleted | missing_instance | instance_inactive | instance_not_current`
- `stale_running_reconciled_at_ms=<timestamp>`

These fields allow operators and the Web Admin UI to distinguish reconciled failures from runtime-reported failures.
