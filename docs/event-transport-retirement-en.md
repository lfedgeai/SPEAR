# Public Event Transport Retirement

## Scope

Repository consumer inspection found no production subscribers remaining after Assignment reconciliation, Task lifecycle polling and atomic Instance/Execution commits. The shared `UnifiedEventBus`, public `EventsService.SubscribeEvents`, event envelopes, Task event DTOs, replay workers and publishing calls are removed. This is an intentional API removal, without compatibility aliases or a replacement general-purpose bus.

## Preserved Responsibilities

- Assignment changes commit derived state before immediate RPC hints; independent polling repairs missed hints.
- Task lifecycle polling and persistent deletion intent recover missed deletion acknowledgements.
- Instance/Execution records and query indexes commit atomically; stale reports remain rejected.
- Instance deletion still marks its agent mailbox orphaned after an accepted commit. Rejected stale deletion does not orphan the mailbox.
- Mailbox messages, execution logs/artifacts, MCP/credential watches, backend control streams and user conversation streams remain separate capabilities. They are not removed or converted into coalescible state notifications.
- No audit-log or reliable-delivery guarantee is inferred from the former best-effort event publisher.

## Storage Configuration

The former event database also contains authoritative Instance/Execution indexes. It remains a separate database, now configured through `index_kv` and `SMS_INDEX_KV_BACKEND` / `SMS_INDEX_KV_PATH`. Old configuration names are not aliases. Update external configuration to the new names and keep the intended storage path.

Default physical paths remain unchanged: `database.path/events_kv`, or `./data/sms-events` for an empty database path. Docker and Helm examples retain their existing paths. These directory names are storage locations, not active event capabilities.

No database, bucket, namespace, volume, event record or user cursor file is automatically deleted or migrated. Existing unused event keys may remain on disk; do not delete the entire former event database, because it contains live indexes.

The two databases continue to share the [SMS cache budget](sms-cache-budget-en.md). Cross-database atomicity, multi-process writers and runtime shutdown ownership are outside this change.

## Verification

Business tests exercise direct queries and persisted state instead of the removed replay protocol. Existing reconciliation and durability assertions remain enabled. Tests additionally cover reopening indexes without deleting unrelated keys, explicit index configuration, cache-budget parsing without cache-sized allocation, cleanup allocations independent of unrelated metadata, and accepted versus stale instance deletion with mailbox retention. These focused allocation tests are not a complete memory or RSS assessment.

See [index commit contracts](instance-execution-index-commits-en.md), [Task reconciliation](task-events-subscriber-en.md), and the [modularity roadmap](architecture-modularity-roadmap-en.md).
