# SMS 命令行界面增强

## 概述

本文档记录当前 SMS CLI 的实际形态。命令行配置工作已经落地，SMS 现在提供基于 `clap` 的正式命令行接口，支持配置文件加载、部分环境变量覆盖，以及当前的 `database.db_type` / `database.path` 配置模型。

## 已落地的能力

SMS 二进制现在支持：

- `-h` / `--help` 与 `-V` / `--version`
- 通过 CLI 覆盖监听地址和运行时参数
- 通过 `--config` 加载 TOML 配置文件
- 通过 `--db-type` 覆盖数据库后端
- 通过 `--db-path` 覆盖数据库路径
- 通过 CLI 显式开启或关闭 Swagger、Console、Web Admin

旧文档里关于 `sled`、`db_pool_size`，以及“配置文件/环境变量支持还是未来工作”的说法，都已经不再符合当前实现。

## 当前 `CliArgs`

`src/sms/config.rs` 中的 CLI 结构当前包含：

```rust
pub struct CliArgs {
    pub config: Option<String>,
    pub grpc_addr: Option<String>,
    pub http_addr: Option<String>,
    pub db_type: Option<String>,
    pub db_path: Option<String>,
    pub enable_swagger: bool,
    pub disable_swagger: bool,
    pub log_level: Option<String>,
    pub heartbeat_timeout: Option<u64>,
    pub cleanup_interval: Option<u64>,
    pub assignment_reconcile_interval: Option<u64>,
    pub max_upload_bytes: Option<u64>,
    pub enable_web_admin: bool,
    pub disable_web_admin: bool,
    pub enable_console: bool,
    pub disable_console: bool,
    pub web_admin_addr: Option<String>,
    pub mcp_dir: Option<String>,
    pub execution_logs_dir: Option<String>,
}
```

与旧版本说明相比，当前有几个关键变化：

- `db_type` 的当前合法后端是 `rocksdb` 与 `memory`
- 已经没有 `db_pool_size`
- 配置文件加载已经实现
- 环境变量覆盖已经实现

## 当前配置加载路径

`SmsConfig::load_with_cli` 当前会合并：

1. 内置默认值
2. `--config` 指定的 TOML 配置文件
3. `SMS_DB_TYPE` / `SMS_DB_PATH` 等部分环境变量
4. 显式 CLI 覆盖

因此，`--config` 和环境变量支持已经不是 future work，而是当前配置路径的一部分。

## 当前 CLI 选项

| 选项 | 简写 | 描述 | 示例 |
|------|------|------|------|
| `--config` | `-c` | 配置文件路径 | `-c config/sms/config.toml` |
| `--grpc-addr` | | gRPC 监听地址 | `--grpc-addr 127.0.0.1:50052` |
| `--http-addr` | | HTTP 网关监听地址 | `--http-addr 127.0.0.1:8081` |
| `--web-admin-addr` | | Web Admin 监听地址 | `--web-admin-addr 127.0.0.1:8082` |
| `--db-type` | | 数据库类型（`rocksdb` 或 `memory`） | `--db-type memory` |
| `--db-path` | | 持久化后端数据库路径 | `--db-path ./data/sms.db` |
| `--enable-swagger` | | 启用 Swagger UI | `--enable-swagger` |
| `--disable-swagger` | | 禁用 Swagger UI | `--disable-swagger` |
| `--enable-console` | | 启用 SPEAR Console | `--enable-console` |
| `--disable-console` | | 禁用 SPEAR Console | `--disable-console` |
| `--enable-web-admin` | | 启用 Web Admin | `--enable-web-admin` |
| `--disable-web-admin` | | 禁用 Web Admin | `--disable-web-admin` |
| `--log-level` | | 日志级别 | `--log-level debug` |
| `--heartbeat-timeout` | | 心跳超时时间（秒） | `--heartbeat-timeout 30` |
| `--cleanup-interval` | | 清理间隔时间（秒） | `--cleanup-interval 60` |
| `--assignment-reconcile-interval` | | task assignment 收敛间隔 | `--assignment-reconcile-interval 45` |
| `--max-upload-bytes` | | 内嵌对象存储上传上限 | `--max-upload-bytes 67108864` |
| `--mcp-dir` | | MCP 配置目录 | `--mcp-dir ./config/sms/mcp.d` |
| `--execution-logs-dir` | | 执行日志目录 | `--execution-logs-dir ./data/execution-logs` |
| `--help` | `-h` | 显示帮助信息 | `-h` |
| `--version` | `-V` | 显示版本 | `-V` |

## 当前使用示例

### 查看帮助

```bash
sms -h
```

### 显式指定 RocksDB 路径启动

```bash
sms --db-type rocksdb --db-path ./data/sms.db
```

### 本地临时内存模式

```bash
sms --db-type memory --log-level debug
```

### 类生产启动方式

```bash
sms \
  --config config/sms/config.toml \
  --grpc-addr 0.0.0.0:9090 \
  --http-addr 0.0.0.0:8090 \
  --web-admin-addr 0.0.0.0:8081
```

## 带来的收益

1. **可用性更高**：运维和开发都可以直接查看帮助、版本并按需配置
2. **配置更灵活**：CLI、配置文件、环境变量可以组合使用
3. **与当前后端模型一致**：文档与参数都对齐 `rocksdb` + `memory`
4. **部署体验更好**：脚本和容器只需要覆盖真正需要的字段
5. **接口更统一**：SMS 现在也采用了项目内更现代的 CLI 模式

## 相关文件

- `src/sms/config.rs`：当前 `CliArgs`、配置合并逻辑、环境变量处理
- `src/bin/sms/main.rs`：CLI 解析与启动路径接入

## 后续可继续增强的方向

未来 CLI 仍可以继续改进：

1. 更强的非法参数校验信息
2. shell 自动补全生成
3. 冲突覆盖来源时更明确的启动诊断
