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
- the referenced instance is still missing after one freshness window
- the instance is no longer active and fresh
- the instance is still fresh, but its `current_execution_id` has moved away from the execution for longer than one stale window

Fresh and current executions are left untouched.

Deletion intent alone does not imply failure. Once task absence is durable, cleanup closes any remaining running executions.

## Resulting state

When SMS reconciles a stale `running` execution, it:

- changes status to `failed`
- sets `completed_at_ms`
- advances `updated_at_ms`
- does not require event publication or consumption

The [atomic index commit](instance-execution-index-commits-en.md) updates execution history only.

SMS also annotates the execution metadata with:

- `stale_running_reconciled=true`
- `stale_running_reason=missing_task | task_deleted | missing_instance | instance_inactive | instance_not_current`
- `stale_running_reconciled_at_ms=<timestamp>`

These fields allow operators and the Web Admin UI to distinguish reconciled failures from runtime-reported failures.

## Deletion Ordering Tests

A deterministic test runs the periodic scan before and after deletion cleanup. A fresh execution survives intent, history survives deletion, and a later running report cannot reopen a terminal execution.
