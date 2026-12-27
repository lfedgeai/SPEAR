# RocksDB 支持说明 / RocksDB Support Documentation

## 概述 / Overview

RocksDB 是 SMS 当前使用的持久化 KV 后端。Memory 仍可用于临时环境和测试，但在需要持久化部署时，RocksDB 是默认的元数据后端。

本文档描述当前 RocksDB 的配置和使用方式。旧的 `KV_BACKEND`、`KV_PATH`、环境变量工厂 helper，以及“默认不启用 RocksDB feature” 这类说明都已不再符合当前实现。

## 当前构建模型 / Current Build Model

RocksDB 已属于当前构建与运行模型的一部分。当前项目不再把 RocksDB 作为普通 SMS 使用场景下需要额外说明的 `default = []` 可选后端。

常见命令为：

```bash
# 构建 / Build
cargo build

# 运行测试 / Run tests
cargo test

# 发布构建 / Release build
cargo build --release
```

若本地环境需要单独排查 RocksDB 相关构建问题，可参考下方平台说明。

## 当前配置模型 / Current Configuration Model

### SMS 配置文件 / SMS Configuration File

RocksDB 通过 SMS 的数据库配置启用：

```toml
[database]
db_type = "rocksdb"
path = "./data/sms.db"
max_cache_size_mb = 64
```

### CLI 覆盖 / CLI Overrides

```bash
sms --db-type rocksdb --db-path ./data/sms.db
```

### 环境变量覆盖 / Environment Variable Overrides

```bash
export SMS_DB_TYPE=rocksdb
export SMS_DB_PATH=./data/sms.db
sms
```

## 编程方式使用 / Programmatic Usage

当前程序化路径仍通过 `KvStoreConfig` 与 `create_kv_store_from_config`：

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

基于 `create_kv_store_from_env()` 的旧 helper 路径应视为历史说明，而不是当前推荐配置入口。

## 性能特性 / Performance Characteristics

### 1. 高吞吐量 / High Throughput
- RocksDB 针对高写入负载进行了优化
- 支持批量操作以提高性能
- LSM-tree 结构提供优秀的写入性能

### 2. 数据压缩 / Data Compression
- 内置多种压缩算法（LZ4、Snappy、ZSTD）
- 自动压缩以节省存储空间
- 可配置的压缩策略

### 3. 持久化保证 / Durability Guarantees
- WAL（Write-Ahead Log）确保数据持久性
- 可配置的同步策略
- 崩溃恢复机制

## 配置选项 / Configuration Options

### 1. 基本配置 / Basic Configuration

```rust
// 使用默认配置 / Use default configuration
let config = KvStoreConfig::rocksdb("/path/to/db");

// 自定义配置参数 / Custom configuration parameters
let config = KvStoreConfig::rocksdb("/path/to/db")
    .with_param("max_open_files", "1000")
    .with_param("write_buffer_size", "67108864"); // 64MB
```

### 2. 高级配置 / Advanced Configuration

```rust
use rocksdb::{DB, Options};

// 注意：直接使用 RocksDB API 需要在应用层实现
// Note: Direct RocksDB API usage requires implementation at application layer
```

## 故障排除 / Troubleshooting

### 1. 编译问题 / Compilation Issues

**问题**: RocksDB 编译失败
```
error: failed to run custom build command for `rocksdb-sys`
```

**解决方案**:
```bash
# macOS
brew install rocksdb

# Ubuntu/Debian
sudo apt-get install librocksdb-dev

# 或者使用静态链接 / Or use static linking
export ROCKSDB_STATIC=1
cargo build --features rocksdb
```

### 2. 运行时问题 / Runtime Issues

**问题**: 数据库打开失败
```
Error: Failed to open RocksDB: IO error: lock /path/to/db/LOCK: Resource temporarily unavailable
```

**解决方案**:
- 确保没有其他进程在使用同一个数据库目录
- 检查文件权限
- 确保目录存在且可写

### 3. 性能问题 / Performance Issues

**问题**: 写入性能较慢

**解决方案**:
- 增加 write_buffer_size
- 启用批量写入
- 调整压缩策略
- 使用 SSD 存储

## 最佳实践 / Best Practices

### 1. 目录管理 / Directory Management
```bash
# 为不同环境使用不同的数据目录
# Use different data directories for different environments
/var/lib/spear/rocksdb/production
/var/lib/spear/rocksdb/staging
/tmp/spear/rocksdb/development
```

### 2. 备份策略 / Backup Strategy
```bash
# 定期备份数据库 / Regular database backup
cp -r /var/lib/spear/rocksdb /backup/spear-$(date +%Y%m%d)
```

### 3. 监控 / Monitoring
```rust
// 定期检查数据库统计信息 / Regular database statistics check
let count = kv_store.count().await?;
println!("Total keys: {}", count);
```

## 测试 / Testing

### 1. 单元测试 / Unit Tests
```bash
# 运行 RocksDB 相关测试 / Run RocksDB-related tests
cargo test test_rocksdb
```

### 2. 集成测试 / Integration Tests
```bash
# 运行完整的集成测试 / Run full integration tests
cargo test
```

### 3. 性能测试 / Performance Tests
```bash
# 运行性能基准测试 / Run performance benchmarks
cargo bench --features rocksdb
```

## 迁移指南 / Migration Guide

### 从内存存储迁移 / Migrating from Memory Storage
```rust
// 1. 导出现有数据 / Export existing data
let memory_store = MemoryKvStore::new();
let all_data = memory_store.all().await?;

// 2. 创建 RocksDB 存储 / Create RocksDB storage
let config = KvStoreConfig::rocksdb("/path/to/rocksdb");
let rocksdb_store = create_kv_store_from_config(&config).await?;

// 3. 导入数据 / Import data
for pair in all_data {
    rocksdb_store.put(&pair.key, &pair.value).await?;
}
```

### 从 Sled 存储迁移 / Migrating from Sled Storage
```rust
// 类似的迁移过程 / Similar migration process
// 可以使用相同的 KvStore trait 方法 / Can use the same KvStore trait methods
```

## 版本兼容性 / Version Compatibility

| Spear-Next Version | RocksDB Version | 兼容性 / Compatibility |
|-------------------|-----------------|----------------------|
| 0.1.0+            | 0.22.x          | ✅ 完全支持 / Full Support |

## 参考资源 / References

- [RocksDB 官方文档](https://rocksdb.org/)
- [RocksDB Rust 绑定](https://docs.rs/rocksdb/)
- [LSM-tree 原理](https://en.wikipedia.org/wiki/Log-structured_merge-tree)
