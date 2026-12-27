# KV Abstraction Layer

Current error contract: [KV error boundary](kv-error-boundary-en.md).

> Historical API reference below. The current backend set is RocksDB and Memory;
> Sled, evmap, `KvStoreType` and global/environment factories have been removed.
> Use the [current consolidation guide](storage-backend-cleanup-en.md) for
> construction, configuration, data safety and build commands.

## Overview

The KV (Key-Value) abstraction layer provides a unified interface for the current storage backends in the project. The active backend set is now RocksDB plus Memory. Historical references to Sled, evmap, the old factory, or removed environment-based creation paths are retained only for migration context.

## Architecture

### Core Components

1. **KvStore Trait**: The main abstraction interface that defines all storage operations
2. **MemoryKvStore**: In-memory implementation for testing and development
3. **RocksDbKvStore**: Persistent storage implementation used by current deployments
4. **Serialization Module**: Helper functions for data serialization and key generation

### Key Features

- **Async/Await Support**: All operations are asynchronous for better performance
- **Type Safety**: Strong typing with `KvKey` (String) and `KvValue` (Vec<u8>)
- **Range Queries**: Support for prefix-based and range-based queries
- **Batch Operations**: Efficient batch put and delete operations
- **Serialization Helpers**: Built-in JSON serialization for complex data types

## API Reference

### Bounded Pages and Atomic Commits

`scan_prefix_page(prefix, after_key, limit, reverse)` accepts an exclusive cursor
inside the prefix and at most 1024 entries. Zero returns an empty page; invalid
cursors and larger limits are rejected. UTF-8 keys, including NUL characters,
are ordered lexicographically. Pages are not a multi-page snapshot. Memory and
RocksDB seek to the range and apply the limit before copying results. Older
notes that mention Sled or evmap describe removed backends, not the current
implementation.

`apply_atomic(&[KvMutation])` applies ordered puts and deletes together. Batches
are limited to 1024 operations and 16 MiB of combined key/value bytes before
backend allocation. RocksDB uses a native WriteBatch with synchronous WAL.
Memory remains volatile. Unsupported
backends reject the operation, without a sequential-write fallback.
`Rejected` means no writes started; `Unknown` must not be treated as rollback.
Native blocking writes continue after cancellation, so repository coordinators
must retain their domain lock through completion before using this API.

The factory honors `max_cache_size_mb` (positive integer, default 64 MiB **per
database**). RocksDB separately allows two 16 MiB write buffers. These settings
do not bound total RSS, compaction memory, operating-system cache, individual
stored values or simultaneous requests. SMS overrides this per-instance default
using its [combined admin/event budget](sms-cache-budget-en.md), default 64 MiB total.
Repository query migration remains separate work; this foundation alone does not make
existing full scans bounded. See the [storage proposal](metadata-storage-cache-design-en.md).

### KvStore Trait

```rust
#[async_trait]
pub trait KvStore: Send + Sync + Debug {
    // Basic CRUD operations
    async fn get(&self, key: &KvKey) -> Result<Option<KvValue>, KvError>;
    async fn put(&self, key: &KvKey, value: &KvValue) -> Result<(), KvError>;
    async fn delete(&self, key: &KvKey) -> Result<bool, KvError>;
    async fn exists(&self, key: &KvKey) -> Result<bool, KvError>;
    
    // Query operations
    async fn keys_with_prefix(&self, prefix: &str) -> Result<Vec<KvKey>, KvError>;
    async fn range(&self, options: &RangeOptions) -> Result<Vec<KvPair>, KvError>;
    async fn all(&self) -> Result<Vec<KvPair>, KvError>;
    
    // Utility operations
    async fn count(&self) -> Result<usize, KvError>;
    async fn clear(&self) -> Result<(), KvError>;
    
    // Batch operations
    async fn batch_put(&self, pairs: &[KvPair]) -> Result<(), KvError>;
    async fn batch_delete(&self, keys: &[KvKey]) -> Result<usize, KvError>;
}
```

### Range Query Options

```rust
#[derive(Debug, Clone, Default)]
pub struct RangeOptions {
    pub start_key: Option<KvKey>,    // Inclusive start key
    pub end_key: Option<KvKey>,      // Exclusive end key
    pub limit: Option<usize>,        // Maximum number of results
    pub reverse: bool,               // Reverse order
}
```

## Usage Examples

### Basic Operations

```rust
use spear_next::storage::{MemoryKvStore, KvStore};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let store = MemoryKvStore::new();
    
    // Put a value
    store.put(&"key1".to_string(), &b"value1".to_vec()).await?;
    
    // Get a value
    if let Some(value) = store.get(&"key1".to_string()).await? {
        println!("Value: {:?}", String::from_utf8(value)?);
    }
    
    // Check existence
    let exists = store.exists(&"key1".to_string()).await?;
    println!("Key exists: {}", exists);
    
    // Delete a key
    let deleted = store.delete(&"key1".to_string()).await?;
    println!("Key deleted: {}", deleted);
    
    Ok(())
}
```

### Working with Serialization

```rust
use spear_next::storage::{MemoryKvStore, KvStore, serialization};
use spear_next::common::node::NodeInfo;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let store = MemoryKvStore::new();
    let node = NodeInfo::new("127.0.0.1".to_string(), 8080);
    
    // Serialize and store a node
    let key = serialization::node_key(&node.uuid);
    let value = serialization::serialize(&node)?;
    store.put(&key, &value).await?;
    
    // Retrieve and deserialize
    if let Some(data) = store.get(&key).await? {
        let retrieved_node: NodeInfo = serialization::deserialize(&data)?;
        println!("Retrieved node: {:?}", retrieved_node);
    }
    
    Ok(())
}
```

### Range Queries

```rust
use spear_next::storage::{MemoryKvStore, KvStore, RangeOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let store = MemoryKvStore::new();
    
    // Insert some test data
    store.put(&"node:001".to_string(), &b"data1".to_vec()).await?;
    store.put(&"node:002".to_string(), &b"data2".to_vec()).await?;
    store.put(&"resource:001".to_string(), &b"resource1".to_vec()).await?;
    
    // Query all keys with "node:" prefix
    let node_keys = store.keys_with_prefix("node:").await?;
    println!("Node keys: {:?}", node_keys);
    
    // Range query with options
    let options = RangeOptions::new()
        .start_key("node:")
        .end_key("node:999")
        .limit(10);
    
    let results = store.range(&options).await?;
    for pair in results {
        println!("Key: {}, Value: {:?}", pair.key, String::from_utf8(pair.value)?);
    }
    
    Ok(())
}
```

### Using RocksDB Backend

```rust
use spear_next::storage::{KvStore, create_kv_store_from_config, KvStoreConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = KvStoreConfig::rocksdb("/tmp/test_db");
    let store = create_kv_store_from_config(&config).await?;
    
    // Use the same API as MemoryKvStore
    store.put(&"persistent_key".to_string(), &b"persistent_value".to_vec()).await?;
    
    Ok(())
}
```

## Integration with NodeRegistry

The KV abstraction layer is integrated into the `NodeRegistry` through the `KvNodeRegistry` implementation:

```rust
use spear_next::storage::{MemoryKvStore, KvStore};
use spear_next::common::node::{KvNodeRegistry, NodeInfo};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let kv_store: Box<dyn KvStore> = Box::new(MemoryKvStore::new());
    let mut registry = KvNodeRegistry::new(kv_store);
    
    let node = NodeInfo::new("127.0.0.1".to_string(), 8080);
    let uuid = registry.register_node(node).await?;
    
    if let Some(retrieved_node) = registry.get_node(&uuid).await? {
        println!("Retrieved node: {:?}", retrieved_node);
    }
    
    Ok(())
}
```

## Performance Considerations

### MemoryKvStore
- **Pros**: Extremely fast, no I/O overhead
- **Cons**: Data is lost on restart, limited by available RAM
- **Use Case**: Testing, development, temporary caching

### RocksDbKvStore
- **Pros**: Persistent storage, atomic batch writes, production-path durability
- **Cons**: Disk I/O overhead, requires file system access
- **Use Case**: Production environments, data persistence requirements

## Error Handling

All KV operations return `Result<T, KvError>` where `KvError` provides detailed error information:

```rust
use spear_next::storage::KvError;

match store.get(&key).await {
    Ok(Some(value)) => println!("Found value: {:?}", value),
    Ok(None) => println!("Key not found"),
    Err(KvError::Codec { context, source }) => {
        eprintln!("Serialization error: {context}: {source}");
    },
    Err(KvError::Backend { context, source }) => {
        eprintln!("Storage error: {context}: {source}");
    },
    Err(e) => eprintln!("Other error: {:?}", e),
}
```

## Testing

The KV abstraction layer includes a comprehensive test suite covering basic functionality, integration tests, performance tests, and edge case testing:

### Basic Unit Tests
```bash
# Run all basic KV tests
cargo test storage::kv

# Run NodeRegistry integration tests
cargo test common::node
```

### Integration Tests
```bash
# Run KV storage integration tests (cross-backend compatibility, performance comparison, concurrent operations, etc.)
cargo test --test kv_storage_integration_tests

# Run KV storage edge case tests (error handling, large data processing, memory pressure testing, etc.)
cargo test --test kv_storage_edge_cases
```

### Test Coverage

#### Integration Tests (kv_storage_integration_tests.rs)
- **Cross-backend Compatibility**: Verify consistency between Memory and RocksDB backends
- **Performance Comparison**: Compare read/write performance across different backends
- **Large Data Handling**: Test storage and retrieval of large key-value pairs
- **Range Operations**: Verify prefix scanning and range query functionality
- **Concurrent Operations**: Test data consistency in multi-threaded environments
- **Resource Cleanup**: Verify resource management and cleanup mechanisms
- **Error Handling**: Test handling of various error scenarios
- **Factory Configuration Validation**: Test storage factory configuration validation

#### Edge Case Tests (kv_storage_edge_cases.rs)
- **Empty and Whitespace Keys**: Handle edge cases with special key values
- **Problematic Values**: Test complex values with special characters, Unicode, JSON, etc.
- **Large Key-Value Tests**: Test extremely large keys and values (up to 100MB)
- **Concurrent Same-Key Access**: Test concurrent read/write operations on the same key
- **Rapid Creation/Deletion**: Test high-frequency key creation and deletion operations
- **Scan Operation Boundaries**: Test various boundary conditions for scan operations
- **Memory Pressure Testing**: Test memory limits and pressure situations

### Test Features
- **Multi-backend Support**: Tests focus on the current Memory and RocksDB backends
- **Async Testing**: Uses tokio for asynchronous operation testing
- **Timeout Protection**: Prevents long-running tests from blocking
- **Resource Cleanup**: Automatic cleanup of test data and temporary files
- **Performance Benchmarking**: Includes basic performance measurement and comparison

## Future Enhancements

- **Redis Backend**: Add Redis support for distributed caching
- **Compression**: Optional value compression for large data
- **Encryption**: At-rest encryption for sensitive data
- **Metrics**: Built-in performance and usage metrics
- **Backup/Restore**: Automated backup and restore functionality
