# Instance and Execution Index Commits

## Ownership

`InstanceExecutionIndex` owns records and their query indexes. RPC reporting, orphan cleanup, execution reconciliation, and archive deletion use typed methods on the same index. Clones share a domain mutex; construct one owner per KV namespace in SMS. This is process-local coordination, not a multi-writer distributed transaction.

The implementation is split into [models](../src/sms/instance_execution_index.rs), [publication](../src/sms/instance_execution_index/commit.rs), [instance commits](../src/sms/instance_execution_index/instances.rs), [execution commits](../src/sms/instance_execution_index/executions.rs), and [queries](../src/sms/instance_execution_index/queries.rs).

## Commit Contract

- Accepted instance reports atomically store the record, clear its tombstone, and update task membership, including removal from the previous task.
- Instance deletion atomically removes the record and membership and writes its tombstone.
- Accepted execution reports atomically store the record, replace global and task history keys, update bounded recent history and its eviction watermark, and apply instance effects.
- Execution deletion removes all its history indexes and current-instance effects in the same KV batch. Archive content deletion remains a separate operation, not a cross-storage transaction.
- Older timestamps are rejected before any index changes. Equal timestamps retain the existing acceptance rule.
- Synthetic instance timestamps come from the execution report, not replay time. Execution reports never replace a real instance's heartbeat or metadata. Terminal reports clear the matching current execution on real instances and tombstone synthetic instances.

## Failure and Queries

The mutex covers reads used to construct the batch and the complete atomic publication. Once publication starts, a spawned task retains the guard even if the caller cancels. A definite rejection leaves prior state intact. An unknown result is not treated as rollback: later reads and writes require successful KV synchronization before rereading authoritative data.

Queries share the same barrier and do not repair or rewrite persisted views. Freshness filtering remains query-time behavior. Active membership is not silently capped; recent execution history remains bounded. Existing history ordering and pagination formats remain unchanged.

Only the current wrapped recent-history payload is supported. No legacy-vector reader, migration, dual write, or automatic data deletion is included.

## Event Boundary

The replay projectors, event-decoding index entry points, and checkpoint API are removed. Successful reporting no longer depends on event delivery. Public event publishing and the shared subscription service are also removed; see [public event transport retirement](event-transport-retirement-en.md).

## Verification

[Behavior tests](../src/sms/instance_execution_index/tests.rs) preserve pagination, retention, full active membership, and terminal-instance contracts. [Durability tests](../src/sms/instance_execution_index/durability_tests.rs) cover rejected and unknown commits, cancellation, concurrent clones, stale reports, real-instance metadata, execution moves/deletes, read-only queries, and RocksDB reopen.

Resource tests check returned page capacity and use the existing test-only, current-thread Rust allocator meter to compare one execution commit at different recent-history limits. They do not measure process RSS or establish bounded memory for a full membership scan.
