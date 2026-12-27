# 命令行配置指南

## 概述

SMS 支持通过命令行参数、TOML 配置文件和部分环境变量加载配置。当前数据库配置模型围绕 `database.db_type` 与 `database.path` 展开，对应的 CLI 参数是 `--db-type` 与 `--db-path`。

当前支持的数据库后端只有：

- `rocksdb`：持久化元数据存储
- `memory`：用于测试或临时开发的易失存储

旧的 `--storage-backend`、`--storage-path`、`KV_STORE_*` 以及 `sled` 示例都属于历史配置方式，不应再用于当前 SMS 部署。

## 命令行参数

### 基本用法

```bash
cargo run --bin sms -- [选项]
```

### 常用选项

| 选项 | 类型 | 描述 | 默认值 |
|------|------|------|--------|
| `--config <文件>` | String | 配置文件路径 | 无 |
| `--grpc-addr <地址>` | String | gRPC 监听地址 | `0.0.0.0:50051` |
| `--http-addr <地址>` | String | HTTP 网关监听地址 | `0.0.0.0:8080` |
| `--web-admin-addr <地址>` | String | Web Admin 监听地址 | `127.0.0.1:8081` |
| `--db-type <类型>` | String | 数据库类型：`rocksdb` 或 `memory` | `rocksdb` |
| `--db-path <路径>` | String | 持久化后端数据库路径 | `./data/sms` |
| `--log-level <级别>` | String | 日志级别 | `info` |
| `--heartbeat-timeout <秒数>` | u64 | 心跳超时时间 | `90` |
| `--cleanup-interval <秒数>` | u64 | 清理间隔 | `30` |
| `--assignment-reconcile-interval <秒数>` | u64 | task assignment 收敛间隔 | `60` |
| `--max-upload-bytes <字节数>` | u64 | 内嵌对象存储上传上限 | `67108864` |
| `--mcp-dir <路径>` | String | MCP 配置目录 | `./config/sms/mcp.d` |
| `--execution-logs-dir <路径>` | String | 执行日志目录覆盖 | 默认空字符串，表示未启用 |
| `--enable-swagger` / `--disable-swagger` | 标志 | 开启 / 关闭 Swagger UI | 默认关闭 |
| `--enable-console` / `--disable-console` | 标志 | 开启 / 关闭 SPEAR Console | 默认开启 |
| `--enable-web-admin` / `--disable-web-admin` | 标志 | 开启 / 关闭 Web Admin | 默认关闭 |

### 数据库示例

#### 默认持久化启动

```bash
cargo run --bin sms
```

#### 显式指定 RocksDB 路径

```bash
cargo run --bin sms -- --db-type rocksdb --db-path ./data/sms.db
```

#### 临时内存模式

```bash
cargo run --bin sms -- --db-type memory
```

## 配置文件

### 文件格式

SMS 配置文件使用 TOML，通过 `--config` 指定。

### 当前 TOML 结构

```toml
[grpc]
addr = "0.0.0.0:50051"

[http]
addr = "0.0.0.0:8080"

[web_admin]
addr = "127.0.0.1:8081"
enable_tls = false

[database]
db_type = "rocksdb"
path = "./data/sms.db"
max_cache_size_mb = 64
```

### 说明

- `database.db_type` 只接受 `rocksdb` 和 `memory`
- `database.path` 用于持久化后端
- `max_cache_size_mb` 表示 metadata/index 读缓存预算（MiB），不是进程 RSS 上限
- `index_kv` 可选，用来覆盖 instance/execution 权威索引存储

## 环境变量

### 当前数据库相关变量

```bash
export SMS_DB_TYPE=rocksdb
export SMS_DB_PATH=./data/sms.db
cargo run --bin sms
```

### 支持的变量

| 变量 | 描述 | 示例 |
|------|------|------|
| `SMS_DB_TYPE` | 数据库类型 | `rocksdb`, `memory` |
| `SMS_DB_PATH` | 数据库路径 | `./data/sms.db` |
| `SMS_MCP_DIR` | MCP 配置目录 | `./config/sms/mcp.d` |
| `SMS_INDEX_KV_BACKEND` | 可选 index KV 后端覆盖 | `rocksdb` |
| `SMS_INDEX_KV_PATH` | 可选 index KV 路径覆盖 | `./data/sms-index` |
| `SMS_ENABLE_SWAGGER` | 是否启用 Swagger UI | `true` |
| `SMS_ENABLE_CONSOLE` | 是否启用 SPEAR Console | `true` |

## 配置优先级

配置按以下顺序生效，优先级从高到低：

1. 命令行参数
2. `--config` 指定的配置文件
3. 支持的环境变量
4. 内置默认值

## 示例

### 开发环境

```bash
# 默认持久化开发环境
cargo run --bin sms

# 可丢弃的内存模式
cargo run --bin sms -- --db-type memory
```

### 类生产启动方式

```bash
# 使用生产配置文件
cargo run --bin sms -- --config production-config.toml

# 在配置文件之上覆盖监听地址
cargo run --bin sms -- \
  --config production-config.toml \
  --grpc-addr 0.0.0.0:9090 \
  --http-addr 0.0.0.0:8090 \
  --web-admin-addr 0.0.0.0:8081
```

### 测试当前后端

```bash
# 测试 memory 后端
cargo run --bin sms -- --db-type memory

# 使用隔离路径测试 RocksDB
cargo run --bin sms -- --db-type rocksdb --db-path ./test-data/sms.db
```

## 故障排除

### 常见问题

1. **变量族用错**：当前应使用 `SMS_DB_TYPE` / `SMS_DB_PATH`，不要再用 `KV_STORE_*`
   ```bash
   # 错误
   export KV_STORE_BACKEND=rocksdb

   # 正确
   export SMS_DB_TYPE=rocksdb
   ```

2. **持久化模式缺少数据库路径**：请设置 `--db-path` 或 `database.path`
   ```bash
   cargo run --bin sms -- --db-type rocksdb --db-path ./data/sms.db
   ```

3. **配置文件不存在**：确认配置文件实际存在
   ```bash
   ls -la config.toml
   ```

### 验证

SMS 会在启动时校验配置，并对以下问题报错：

- 不支持的数据库后端
- 格式错误的配置文件
- 非法的持久化数据库路径
- 非法的 index KV 覆盖组合

## 最佳实践

1. 生产环境优先使用配置文件
2. 除非明确需要临时内存模式，否则保持 `rocksdb` 作为默认持久化元数据后端
3. 把 `max_cache_size_mb` 当作读缓存预算，而不是完整内存上限
4. 本地实验和测试使用独立的 `--db-path`
5. 部署前先验证配置变更
