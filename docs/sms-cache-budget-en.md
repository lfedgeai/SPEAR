# SMS Database Cache Budget

`database.max_cache_size_mb` is the combined read-cache budget for the SMS metadata and index databases, in MiB. The default is 64. This is not a process RSS limit.

The shared business-metadata handle is named `metadata_kv`, distinct from `index_kv`. The index configuration is renamed as documented in [public event transport retirement](event-transport-retirement-en.md); physical paths, persisted keys and data formats remain unchanged.

```toml
[database]
db_type = "rocksdb"
path = "./data/sms"
max_cache_size_mb = 64

[index_kv]
backend = "rocksdb"
params = { path = "./data/events", max_cache_size_mb = "16" }
```

In this example, metadata receives 48 MiB and indexes receive 16 MiB. Without an explicit index allocation, two persistent databases divide the total equally; metadata receives an odd MiB remainder. When only one database is persistent, it receives the whole budget unless indexes have an explicit smaller allocation.

Memory does not receive a database read cache. Its records remain volatile and are not bounded by this setting. A cache parameter on a Memory index backend is rejected instead of ignored.

Zero, overflow, unsupported backends, invalid index values, and allocations leaving a persistent database without at least 1 MiB are rejected before either database is opened. Explicit index allocation cannot exceed the total. Both configurations remain unchanged when allocation is rejected.

The runtime owns database creation. `SmsServiceImpl::with_storage_config` forwards the existing `StorageConfig.max_cache_size_mb` as the combined budget and no longer opens an unused database before constructing the runtime.

RocksDB applies its share as block-cache capacity, including index/filter caching; its two 16 MiB write buffers remain separate per database. Compaction, serialization, query results, ProjectFS buffers, Memory records and OS page cache are not covered. Configuration tests are not RSS measurements; see [backend consolidation and workload validation](storage-backend-cleanup-en.md).

Tests in [the cache budget module](../src/sms/runtime/cache_budget/tests.rs) cover allocation, invalid input without partial updates, TOML defaults, runtime selection and isolated real-RocksDB service construction.

[Runtime configuration tests](../src/sms/runtime/tests.rs) also verify that metadata backend selection preserves configured persistent paths, omits paths for Memory, and rejects unsupported backends with a metadata-specific diagnostic.

Objects metadata migration, ProjectFS query indexes and query memory limits are implemented separately as described in [the storage design](metadata-storage-cache-design-en.md).
