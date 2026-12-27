# RocksDB Support Documentation

## Overview

RocksDB is the current persistent KV backend used by SMS. Memory remains available for ephemeral and test scenarios, but RocksDB is the normal metadata backend for persistent deployments.

This document describes the current RocksDB configuration and usage model. Older references to `KV_BACKEND`, `KV_PATH`, removed environment-factory helpers, or “optional-by-default” feature wiring are no longer current.

## Current Build Model

RocksDB is part of the active build and runtime model. The current project no longer documents RocksDB as an opt-in backend behind `default = []` for normal SMS usage.

Typical commands are:

```bash
# Build
cargo build

# Run tests
cargo test

# Release build
cargo build --release
```

If you are working on a local environment that needs explicit RocksDB troubleshooting, see the platform notes below.

## Current Configuration Model

### SMS Configuration File

RocksDB is selected through the SMS database config:

```toml
[database]
db_type = "rocksdb"
path = "./data/sms.db"
max_cache_size_mb = 64
```

### CLI Overrides

```bash
sms --db-type rocksdb --db-path ./data/sms.db
```

### Environment Variable Overrides

```bash
export SMS_DB_TYPE=rocksdb
export SMS_DB_PATH=./data/sms.db
sms
```

## Programmatic Usage

The current programmatic path still goes through `KvStoreConfig` and `create_kv_store_from_config`:

```rust
use spear_next::storage::kv::{KvStoreConfig, create_kv_store_from_config};

async fn setup_rocksdb_storage() -> Result<(), Box<dyn std::error::Error>> {
    let config = KvStoreConfig::rocksdb("/path/to/rocksdb/data");
    let kv_store = create_kv_store_from_config(&config).await?;

    kv_store.put(&"key".to_string(), &b"value".to_vec()).await?;
    let value = kv_store.get(&"key".to_string()).await?;

    Ok(())
}
```

Older helper paths based on `create_kv_store_from_env()` should be treated as historical documentation, not the current recommended configuration surface.

## Performance Characteristics

### 1. High Throughput
- RocksDB is optimized for high write loads
- Supports batch operations for improved performance
- LSM-tree structure provides excellent write performance

### 2. Data Compression
- Built-in multiple compression algorithms (LZ4, Snappy, ZSTD)
- Automatic compression to save storage space
- Configurable compression strategies

### 3. Durability Guarantees
- WAL (Write-Ahead Log) ensures data durability
- Configurable sync strategies
- Crash recovery mechanisms

## Configuration Options

### 1. Basic Configuration

```rust
// Use default configuration
let config = KvStoreConfig::rocksdb("/path/to/db");

// Custom configuration parameters
let config = KvStoreConfig::rocksdb("/path/to/db")
    .with_param("max_open_files", "1000")
    .with_param("write_buffer_size", "67108864"); // 64MB
```

### 2. Advanced Configuration

```rust
use rocksdb::{DB, Options};

// Note: Direct RocksDB API usage requires implementation at application layer
```

## Troubleshooting

### 1. Compilation Issues

**Problem**: RocksDB compilation failure
```
error: failed to run custom build command for `rocksdb-sys`
```

**Solution**:
```bash
# macOS
brew install rocksdb

# Ubuntu/Debian
sudo apt-get install librocksdb-dev

# Or use static linking
export ROCKSDB_STATIC=1
cargo build --features rocksdb
```

### 2. Runtime Issues

**Problem**: Database open failure
```
Error: Failed to open RocksDB: IO error: lock /path/to/db/LOCK: Resource temporarily unavailable
```

**Solution**:
- Ensure no other process is using the same database directory
- Check file permissions
- Ensure directory exists and is writable

### 3. Performance Issues

**Problem**: Slow write performance

**Solution**:
- Increase write_buffer_size
- Enable batch writes
- Adjust compression strategy
- Use SSD storage

## Best Practices

### 1. Directory Management
```bash
# Use different data directories for different environments
/var/lib/spear/rocksdb/production
/var/lib/spear/rocksdb/staging
/tmp/spear/rocksdb/development
```

### 2. Backup Strategy
```bash
# Regular database backup
cp -r /var/lib/spear/rocksdb /backup/spear-$(date +%Y%m%d)
```

### 3. Monitoring
```rust
// Regular database statistics check
let count = kv_store.count().await?;
println!("Total keys: {}", count);
```

## Testing

### 1. Unit Tests
```bash
# Run RocksDB-related tests
cargo test test_rocksdb
```

### 2. Integration Tests
```bash
# Run full integration tests
cargo test
```

### 3. Performance Tests
```bash
# Run performance benchmarks
cargo bench --features rocksdb
```

## Migration Guide

### Migrating from Memory Storage
```rust
// 1. Export existing data
let memory_store = MemoryKvStore::new();
let all_data = memory_store.all().await?;

// 2. Create RocksDB storage
let config = KvStoreConfig::rocksdb("/path/to/rocksdb");
let rocksdb_store = create_kv_store_from_config(&config).await?;

// 3. Import data
for pair in all_data {
    rocksdb_store.put(&pair.key, &pair.value).await?;
}
```

### Migrating from Sled Storage
```rust
// Similar migration process
// Can use the same KvStore trait methods
```

## Version Compatibility

| Spear-Next Version | RocksDB Version | Compatibility |
|-------------------|-----------------|---------------|
| 0.1.0+            | 0.22.x          | ✅ Full Support |

## References

- [RocksDB Official Documentation](https://rocksdb.org/)
- [RocksDB Rust Bindings](https://docs.rs/rocksdb/)
- [LSM-tree Principles](https://en.wikipedia.org/wiki/Log-structured_merge-tree)
