# SMS Command Line Interface Enhancement

## Overview

This document records the current SMS CLI shape after the command-line configuration work landed. SMS now exposes a proper `clap`-based interface, supports config-file loading, supports selected environment variable overrides, and uses the current `database.db_type` / `database.path` configuration model.

## What Changed

The SMS binary now supports:

- `-h` / `--help` and `-V` / `--version`
- overriding bind addresses and runtime settings from CLI
- loading TOML config files through `--config`
- overriding the database backend with `--db-type`
- overriding the database path with `--db-path`
- toggling Swagger, Console, and Web Admin from CLI

Older references to `sled`, `db_pool_size`, or “future configuration-file support” no longer describe the current implementation.

## Current `CliArgs`

The CLI structure in `src/sms/config.rs` now includes the current SMS options:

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

Key differences from older documentation:

- `db_type` accepts the current backends: `rocksdb` and `memory`
- there is no `db_pool_size`
- config-file loading is already implemented
- environment-variable overrides are already implemented

## Current Configuration Loading

`SmsConfig::load_with_cli` now merges:

1. built-in defaults
2. optional TOML config file from `--config`
3. selected environment variables such as `SMS_DB_TYPE` / `SMS_DB_PATH`
4. explicit CLI overrides

This means `--config` and environment variables are not future work anymore; they are part of the current configuration path.

## Current CLI Options

| Option | Short | Description | Example |
|--------|-------|-------------|---------|
| `--config` | `-c` | Config file path | `-c config/sms/config.toml` |
| `--grpc-addr` | | gRPC bind address | `--grpc-addr 127.0.0.1:50052` |
| `--http-addr` | | HTTP gateway bind address | `--http-addr 127.0.0.1:8081` |
| `--web-admin-addr` | | Web Admin bind address | `--web-admin-addr 127.0.0.1:8082` |
| `--db-type` | | Database type (`rocksdb` or `memory`) | `--db-type memory` |
| `--db-path` | | Database path for persistent backends | `--db-path ./data/sms.db` |
| `--enable-swagger` | | Enable Swagger UI | `--enable-swagger` |
| `--disable-swagger` | | Disable Swagger UI | `--disable-swagger` |
| `--enable-console` | | Enable SPEAR Console | `--enable-console` |
| `--disable-console` | | Disable SPEAR Console | `--disable-console` |
| `--enable-web-admin` | | Enable Web Admin | `--enable-web-admin` |
| `--disable-web-admin` | | Disable Web Admin | `--disable-web-admin` |
| `--log-level` | | Log level | `--log-level debug` |
| `--heartbeat-timeout` | | Heartbeat timeout in seconds | `--heartbeat-timeout 30` |
| `--cleanup-interval` | | Cleanup interval in seconds | `--cleanup-interval 60` |
| `--assignment-reconcile-interval` | | Task assignment reconcile interval | `--assignment-reconcile-interval 45` |
| `--max-upload-bytes` | | Embedded object-store upload cap | `--max-upload-bytes 67108864` |
| `--mcp-dir` | | MCP server config directory | `--mcp-dir ./config/sms/mcp.d` |
| `--execution-logs-dir` | | Execution-log directory | `--execution-logs-dir ./data/execution-logs` |
| `--help` | `-h` | Show help information | `-h` |
| `--version` | `-V` | Show version | `-V` |

## Current Usage Examples

### Help Output

```bash
sms -h
```

### Persistent Startup With Explicit Path

```bash
sms --db-type rocksdb --db-path ./data/sms.db
```

### Ephemeral Local Startup

```bash
sms --db-type memory --log-level debug
```

### Production-style Startup

```bash
sms \
  --config config/sms/config.toml \
  --grpc-addr 0.0.0.0:9090 \
  --http-addr 0.0.0.0:8090 \
  --web-admin-addr 0.0.0.0:8081
```

## Benefits

1. **Improved usability**: operators can inspect help/version and configure SMS directly from CLI
2. **Flexible configuration**: CLI, config-file, and environment overrides now compose cleanly
3. **Current backend alignment**: docs and flags now match the `rocksdb` + `memory` backend model
4. **Better deployment ergonomics**: startup scripts and containers can override only the needed fields
5. **Consistent interface**: SMS now follows the same modern CLI approach used elsewhere in the project

## Files Involved

- `src/sms/config.rs`: current `CliArgs`, config merge logic, env handling
- `src/bin/sms/main.rs`: CLI parsing and startup path integration

## Follow-up Work

Future CLI work can still improve:

1. stronger validation messages for invalid values
2. shell completion generation
3. more explicit startup diagnostics for conflicting override sources
