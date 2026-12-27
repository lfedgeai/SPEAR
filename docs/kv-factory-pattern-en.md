# KV Store Factory Pattern Documentation

Current error contract: [KV error boundary](kv-error-boundary-en.md).

> Current storage supports RocksDB (persistent) and Memory (volatile). References here to Sled/evmap, the old factory and legacy environment variables are historical, not executable configuration. See [backend consolidation](storage-backend-cleanup-en.md) for current commands, data protection and validation limits.

## Overview

This document is primarily historical. The current runtime backend set is `memory` plus `rocksdb`. Older references to `sled`, legacy environment factories, or dynamically switching among removed backends are migration context only.

## Key Components

### 1. KvStoreConfig

The `KvStoreConfig` struct holds configuration information for creating KV stores:

```rust
use spear_next::storage::KvStoreConfig;

// Create memory store configuration
let memory_config = KvStoreConfig::memory();

// Create RocksDB store configuration
let rocksdb_config = KvStoreConfig::rocksdb("/path/to/database");

// Add custom parameters
let config_with_params = KvStoreConfig::memory()
    .with_param("cache_size", "1000")
    .with_param("timeout", "30");
```

### 2. KvStoreFactory Trait

The `KvStoreFactory` trait defines the interface for creating KV stores:

```rust
use spear_next::storage::{KvStoreFactory, DefaultKvStoreFactory};

let factory = DefaultKvStoreFactory::new();

// Check supported backends
let backends = factory.supported_backends();
println!("Supported backends: {:?}", backends);

// Validate configuration
let config = KvStoreConfig::memory();
factory.validate_config(&config)?;

// Create store
let store = factory.create(&config).await?;
```

### 3. Global Factory Functions

Convenient functions for common use cases:

```rust
use spear_next::storage::{
    create_kv_store_from_config,
    get_kv_store_factory
};

// Create from configuration
let config = KvStoreConfig::memory();
let store = create_kv_store_from_config(&config).await?;

// Get global factory instance
let factory = get_kv_store_factory();
```

## Configuration Methods

### 1. Programmatic Configuration

```rust
use spear_next::storage::KvStoreConfig;

// Memory store
let memory_config = KvStoreConfig::memory()
    .with_param("cache_size", "5000")
    .with_param("debug", "true");

// RocksDB store
let rocksdb_config = KvStoreConfig::rocksdb("/var/lib/app/data")
    .with_param("max_open_files", "1000")
    .with_param("write_buffer_size", "67108864");
```

### 2. Environment Variable Configuration

The old generic `KV_STORE_*` environment-based factory flow is historical. For current SMS runtime configuration, prefer the service-level database variables:

```bash
export SMS_DB_TYPE=rocksdb
export SMS_DB_PATH=./data/sms.db
```

### 3. Configuration File (JSON/TOML)

You can serialize/deserialize `KvStoreConfig` using serde:

```rust
use spear_next::storage::KvStoreConfig;
use serde_json;

// Serialize to JSON
let config = KvStoreConfig::memory().with_param("cache_size", "1000");
let json = serde_json::to_string(&config)?;

// Deserialize from JSON
let config: KvStoreConfig = serde_json::from_str(&json)?;
let store = create_kv_store_from_config(&config).await?;
```

## Usage Patterns

### 1. Application Mode-based Selection

```rust
use spear_next::storage::{KvStoreConfig, create_kv_store_from_config};

async fn create_store_for_mode(mode: &str) -> Result<Box<dyn KvStore>, Box<dyn std::error::Error>> {
    let config = match mode {
        "test" => KvStoreConfig::memory(),
        "dev" => KvStoreConfig::memory().with_param("debug", "true"),
        "prod" => KvStoreConfig::rocksdb("/var/lib/app/data")
            .with_param("max_open_files", "1000"),
        _ => return Err("Unsupported mode".into()),
    };
    
    Ok(create_kv_store_from_config(&config).await?)
}
```

### 2. Runtime Backend Switching

```rust
use spear_next::storage::{KvStoreConfig, create_kv_store_from_config};

async fn create_store_based_on_conditions() -> Result<Box<dyn KvStore>, Box<dyn std::error::Error>> {
    let config = if std::env::var("TESTING").is_ok() {
        KvStoreConfig::memory()
    } else if let Ok(db_path) = std::env::var("DATABASE_PATH") {
        KvStoreConfig::rocksdb(db_path)
    } else {
        KvStoreConfig::memory()
    };
    
    Ok(create_kv_store_from_config(&config).await?)
}
```

### 3. Custom Factory Implementation

```rust
use spear_next::storage::{DefaultKvStoreFactory, KvError, KvStoreConfig, KvStore};

#[derive(Debug)]
struct LoggingKvStoreFactory {
    inner: DefaultKvStoreFactory,
}

impl LoggingKvStoreFactory {
    async fn create(&self, config: &KvStoreConfig) -> Result<Box<dyn KvStore>, KvError> {
        println!("Creating KV store with backend: {}", config.backend);
        self.inner.create(config).await
    }
    
    fn supported_backends(&self) -> Vec<String> {
        self.inner.supported_backends()
    }
    
    fn validate_config(&self, config: &KvStoreConfig) -> Result<(), KvError> {
        println!("Validating config for backend: {}", config.backend);
        self.inner.validate_config(config)
    }
}
```

## Error Handling

The factory pattern includes comprehensive error handling:

```rust
use spear_next::storage::{KvStoreConfig, create_kv_store_from_config};

async fn safe_create_store(config: &KvStoreConfig) -> Result<Box<dyn KvStore>, Box<dyn std::error::Error>> {
    // Validate configuration first
    let factory = get_kv_store_factory();
    factory.validate_config(config)?;
    
    // Create store
    let store = factory.create(config).await?;
    
    // Test basic functionality
    let test_key = "__health_check__".to_string();
    let test_value = "ok".as_bytes().to_vec();
    
    store.put(&test_key, &test_value).await?;
    let retrieved = store.get(&test_key).await?;
    store.delete(&test_key).await?;
    
    if retrieved != Some(test_value) {
        return Err("Store health check failed".into());
    }
    
    Ok(store)
}
```

## Environment Variables Reference

| Variable | Description | Example |
|----------|-------------|---------|
| `SMS_DB_TYPE` | Current SMS database backend | `rocksdb` |
| `SMS_DB_PATH` | Current SMS database path | `./data/sms.db` |
| `SMS_INDEX_KV_BACKEND` | Optional index KV backend override | `rocksdb` |
| `SMS_INDEX_KV_PATH` | Optional index KV path override | `./data/sms-index` |

## Best Practices

1. **Configuration Validation**: Always validate configuration before creating stores
2. **Error Handling**: Implement proper error handling for store creation failures
3. **Health Checks**: Test basic functionality after creating stores
4. **Environment Separation**: Use different configurations for different environments
5. **Parameter Documentation**: Document custom parameters for your application
6. **Factory Customization**: Implement custom factories for specialized requirements

## Testing

The factory pattern includes comprehensive tests:

```bash
# Run all factory-related tests
cargo test test_kv_store_config test_factory_validation test_global_factory --lib

# Run specific test
cargo test test_new_kv_store_factory --lib
```

## Examples

The obsolete factory examples were consolidated into [kv-config.rs](../examples/kv-config.rs), which demonstrates explicit configuration and shared-instance injection without global factories.
