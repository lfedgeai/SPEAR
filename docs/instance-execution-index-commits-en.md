# Instance and Execution Index Commits

## Ownership

`InstanceExecutionIndex` owns records and their query indexes. RPC reporting, orphan cleanup, execution reconciliation, and archive deletion use typed methods on the same index. Clones share a domain mutex; construct one owner per KV namespace in SMS. This is process-local coordination, not a multi-writer distributed transaction.

The implementation is split into [models](../src/sms/instance_execution_index.rs), [publication](../src/sms/instance_execution_index/commit.rs), [instance commits](../src/sms/instance_execution_index/instances.rs), [execution commits](../src/sms/instance_execution_index/executions.rs), and [queries](../src/sms/instance_execution_index/queries.rs).

## Commit Contract

- Each node observation binds one immutable owner. A higher sequence advances the snapshot and SMS receipt time; an identical replay does not refresh it.
- Retirement replaces the snapshot with a permanent terminal record and removes task membership in one batch. A later stop confirmation can strengthen evidence without changing the original retirement time.
- Execution writes update only the record, global and task history, and bounded recent history. Deletion removes the same indexes without changing membership. Archive content deletion remains separate.
- See [retirement and deployment](instance-retirement-design-en.md) before opening an existing durable index.

## Failure and Queries

The mutex covers reads used to construct the batch and the complete atomic publication. Once publication starts, a spawned task retains the guard even if the caller cancels. A definite rejection leaves prior state intact. An unknown result is not treated as rollback: later reads and writes require successful KV synchronization before rereading authoritative data.

Queries share the same barrier and do not repair or rewrite persisted views. Freshness filtering remains query-time behavior. Active membership is not silently capped; recent execution history remains bounded. Existing history ordering and pagination formats remain unchanged.

Only the current wrapped recent-history payload is supported. No legacy-vector reader, migration, dual write, or automatic data deletion is included.

## Event Boundary

The replay projectors, event-decoding index entry points, and checkpoint API are removed. Successful reporting no longer depends on event delivery. Public event publishing and the shared subscription service are also removed; see [public event transport retirement](event-transport-retirement-en.md).

## Verification

The [runtime reopen test](../src/sms/runtime/tests.rs) checks that the configured RocksDB retains execution history and unrelated keys, while only explicitly observed instances appear in task membership after restart.

[Behavior tests](../src/sms/instance_execution_index/tests.rs) preserve pagination, retention, full active membership, and terminal-instance contracts. [Durability tests](../src/sms/instance_execution_index/durability_tests.rs) cover rejected and unknown commits, cancellation, concurrent clones, stale reports, real-instance metadata, execution moves/deletes, read-only queries, and RocksDB reopen.

Resource tests check returned page capacity and use the existing test-only, current-thread Rust allocator meter to compare one execution commit at different recent-history limits. They do not measure process RSS or establish bounded memory for a full membership scan.
