# KV存储工厂模式文档

当前错误契约: [KV 错误边界](kv-error-boundary-zh.md).

> 当前存储实现已收敛为 RocksDB（持久化）和 Memory（易失）。本文涉及 Sled/evmap、旧工厂和旧环境变量的内容仅作历史记录，不再是可执行配置。当前命令、数据保护和验收边界见[后端清理说明](storage-backend-cleanup-zh.md)。

## 概述

本文档主要保留历史背景。当前运行时后端集合已经收敛为 `memory` 与 `rocksdb`。文中涉及 `sled`、旧环境变量工厂或已移除后端切换逻辑的内容，仅作为迁移上下文保留。

## 核心组件

### 1. KvStoreConfig 配置结构体

`KvStoreConfig` 结构体保存创建KV存储的配置信息：

```rust
use spear_next::storage::KvStoreConfig;

// 创建内存存储配置
let memory_config = KvStoreConfig::memory();

// 创建 RocksDB 存储配置
let rocksdb_config = KvStoreConfig::rocksdb("/path/to/database");

// 添加自定义参数
let config_with_params = KvStoreConfig::memory()
    .with_param("cache_size", "1000")
    .with_param("timeout", "30");
```

### 2. KvStoreFactory Trait 工厂特征

`KvStoreFactory` trait定义了创建KV存储的接口：

```rust
use spear_next::storage::{KvStoreFactory, DefaultKvStoreFactory};

let factory = DefaultKvStoreFactory::new();

// 检查支持的后端
let backends = factory.supported_backends();
println!("支持的后端: {:?}", backends);

// 验证配置
let config = KvStoreConfig::memory();
factory.validate_config(&config)?;

// 创建存储
let store = factory.create(&config).await?;
```

### 3. 全局工厂函数

为常见用例提供的便利函数：

```rust
use spear_next::storage::{
    create_kv_store_from_config,
    get_kv_store_factory
};

// 从配置创建
let config = KvStoreConfig::memory();
let store = create_kv_store_from_config(&config).await?;

// 获取全局工厂实例
let factory = get_kv_store_factory();
```

## 配置方法

### 1. 编程式配置

```rust
use spear_next::storage::KvStoreConfig;

// 内存存储
let memory_config = KvStoreConfig::memory()
    .with_param("cache_size", "5000")
    .with_param("debug", "true");

// RocksDB 存储
let rocksdb_config = KvStoreConfig::rocksdb("/var/lib/app/data")
    .with_param("max_open_files", "1000")
    .with_param("write_buffer_size", "67108864");
```

### 2. 环境变量配置

旧的 `KV_STORE_*` 通用工厂环境变量流程已经属于历史路径。对于当前 SMS 运行时配置，应优先使用服务级数据库变量：

```bash
export SMS_DB_TYPE=rocksdb
export SMS_DB_PATH=./data/sms.db
```

### 3. 配置文件（JSON/TOML）

您可以使用serde序列化/反序列化`KvStoreConfig`：

```rust
use spear_next::storage::KvStoreConfig;
use serde_json;

// 序列化为JSON
let config = KvStoreConfig::memory().with_param("cache_size", "1000");
let json = serde_json::to_string(&config)?;

// 从JSON反序列化
let config: KvStoreConfig = serde_json::from_str(&json)?;
let store = create_kv_store_from_config(&config).await?;
```

## 使用模式

### 1. 基于应用模式的选择

```rust
use spear_next::storage::{KvStoreConfig, create_kv_store_from_config};

async fn create_store_for_mode(mode: &str) -> Result<Box<dyn KvStore>, Box<dyn std::error::Error>> {
    let config = match mode {
        "test" => KvStoreConfig::memory(),
        "dev" => KvStoreConfig::memory().with_param("debug", "true"),
        "prod" => KvStoreConfig::rocksdb("/var/lib/app/data")
            .with_param("max_open_files", "1000"),
        _ => return Err("不支持的模式".into()),
    };
    
    Ok(create_kv_store_from_config(&config).await?)
}
```

### 2. 运行时后端切换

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

### 3. 自定义工厂实现

```rust
use spear_next::storage::{DefaultKvStoreFactory, KvError, KvStoreConfig, KvStore};

#[derive(Debug)]
struct LoggingKvStoreFactory {
    inner: DefaultKvStoreFactory,
}

impl LoggingKvStoreFactory {
    async fn create(&self, config: &KvStoreConfig) -> Result<Box<dyn KvStore>, KvError> {
        println!("创建KV存储，后端: {}", config.backend);
        self.inner.create(config).await
    }
    
    fn supported_backends(&self) -> Vec<String> {
        self.inner.supported_backends()
    }
    
    fn validate_config(&self, config: &KvStoreConfig) -> Result<(), KvError> {
        println!("验证配置，后端: {}", config.backend);
        self.inner.validate_config(config)
    }
}
```

## 错误处理

工厂模式包含全面的错误处理：

```rust
use spear_next::storage::{KvStoreConfig, create_kv_store_from_config};

async fn safe_create_store(config: &KvStoreConfig) -> Result<Box<dyn KvStore>, Box<dyn std::error::Error>> {
    // 首先验证配置
    let factory = get_kv_store_factory();
    factory.validate_config(config)?;
    
    // 创建存储
    let store = factory.create(config).await?;
    
    // 测试基本功能
    let test_key = "__health_check__".to_string();
    let test_value = "ok".as_bytes().to_vec();
    
    store.put(&test_key, &test_value).await?;
    let retrieved = store.get(&test_key).await?;
    store.delete(&test_key).await?;
    
    if retrieved != Some(test_value) {
        return Err("存储健康检查失败".into());
    }
    
    Ok(store)
}
```

## 环境变量参考

| 变量 | 描述 | 示例 |
|------|------|------|
| `SMS_DB_TYPE` | 当前 SMS 数据库后端 | `rocksdb` |
| `SMS_DB_PATH` | 当前 SMS 数据库路径 | `./data/sms.db` |
| `SMS_INDEX_KV_BACKEND` | 可选 index KV 后端覆盖 | `rocksdb` |
| `SMS_INDEX_KV_PATH` | 可选 index KV 路径覆盖 | `./data/sms-index` |

## 最佳实践

1. **配置验证**：在创建存储之前始终验证配置
2. **错误处理**：为存储创建失败实现适当的错误处理
3. **健康检查**：创建存储后测试基本功能
4. **环境分离**：为不同环境使用不同配置
5. **参数文档**：为您的应用程序记录自定义参数
6. **工厂定制**：为特殊需求实现自定义工厂

## 测试

工厂模式包含全面的测试：

```bash
# 运行所有工厂相关测试
cargo test test_kv_store_config test_factory_validation test_global_factory --lib

# 运行特定测试
cargo test test_new_kv_store_factory --lib
```

## 示例

过时的工厂示例已合并为 [kv-config.rs](../examples/kv-config.rs)，演示显式配置与共享实例注入，不再使用全局工厂。
