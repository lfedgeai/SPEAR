# CLI Configuration Guide

## Overview

SMS loads configuration from command-line arguments, a TOML config file, and selected environment variables. The current database model is centered on `database.db_type` and `database.path`, with matching CLI flags `--db-type` and `--db-path`.

The supported database backends are:

- `rocksdb`: persistent metadata storage
- `memory`: volatile storage for tests or ephemeral development

Legacy `--storage-backend`, `--storage-path`, `KV_STORE_*`, and `sled` examples are historical and should not be used for current SMS deployments.

## Command Line Arguments

### Basic Usage

```bash
cargo run --bin sms -- [OPTIONS]
```

### Common Options

| Option | Type | Description | Default |
|--------|------|-------------|---------|
| `--config <FILE>` | String | Config file path | None |
| `--grpc-addr <ADDR>` | String | gRPC bind address | `0.0.0.0:50051` |
| `--http-addr <ADDR>` | String | HTTP gateway bind address | `0.0.0.0:8080` |
| `--web-admin-addr <ADDR>` | String | Web Admin bind address | `127.0.0.1:8081` |
| `--db-type <TYPE>` | String | Database type: `rocksdb` or `memory` | `rocksdb` |
| `--db-path <PATH>` | String | Database path for persistent backends | `./data/sms` |
| `--log-level <LEVEL>` | String | Log level | `info` |
| `--heartbeat-timeout <SECONDS>` | u64 | Heartbeat timeout | `90` |
| `--cleanup-interval <SECONDS>` | u64 | Cleanup interval | `30` |
| `--assignment-reconcile-interval <SECONDS>` | u64 | Task assignment reconcile interval | `60` |
| `--max-upload-bytes <BYTES>` | u64 | Embedded object-store upload cap | `67108864` |
| `--mcp-dir <PATH>` | String | MCP config directory | `./config/sms/mcp.d` |
| `--execution-logs-dir <PATH>` | String | Execution-log directory override | empty / disabled by default |
| `--enable-swagger` / `--disable-swagger` | Flag | Toggle Swagger UI | disabled by default |
| `--enable-console` / `--disable-console` | Flag | Toggle SPEAR Console | enabled by default |
| `--enable-web-admin` / `--disable-web-admin` | Flag | Toggle Web Admin | disabled by default |

### Database Examples

#### Default persistent startup

```bash
cargo run --bin sms
```

#### Explicit RocksDB path

```bash
cargo run --bin sms -- --db-type rocksdb --db-path ./data/sms.db
```

#### Ephemeral memory mode

```bash
cargo run --bin sms -- --db-type memory
```

## Configuration Files

### File Format

SMS configuration files use TOML. Pass a file with `--config`.

### Current TOML Shape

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

### Notes

- `database.db_type` accepts `rocksdb` and `memory`
- `database.path` is used by persistent backends
- `max_cache_size_mb` is the combined metadata/index read-cache budget in MiB, not an RSS cap
- `index_kv` may optionally override the authoritative instance/execution index store

## Environment Variables

### Current Database Variables

```bash
export SMS_DB_TYPE=rocksdb
export SMS_DB_PATH=./data/sms.db
cargo run --bin sms
```

### Supported Variables

| Variable | Description | Example |
|----------|-------------|---------|
| `SMS_DB_TYPE` | Database type | `rocksdb`, `memory` |
| `SMS_DB_PATH` | Database path | `./data/sms.db` |
| `SMS_MCP_DIR` | MCP config directory | `./config/sms/mcp.d` |
| `SMS_INDEX_KV_BACKEND` | Optional index KV backend override | `rocksdb` |
| `SMS_INDEX_KV_PATH` | Optional index KV path override | `./data/sms-index` |
| `SMS_ENABLE_SWAGGER` | Enable Swagger UI | `true` |
| `SMS_ENABLE_CONSOLE` | Enable SPEAR Console | `true` |

## Configuration Priority

Configuration is applied in this order, highest to lowest:

1. Command-line arguments
2. Config file passed with `--config`
3. Supported environment variables
4. Built-in defaults

## Examples

### Development

```bash
# Default persistent development setup
cargo run --bin sms

# Disposable in-memory startup
cargo run --bin sms -- --db-type memory
```

### Production-style startup

```bash
# Use a production config file
cargo run --bin sms -- --config production-config.toml

# Override bind addresses on top of the file
cargo run --bin sms -- \
  --config production-config.toml \
  --grpc-addr 0.0.0.0:9090 \
  --http-addr 0.0.0.0:8090 \
  --web-admin-addr 0.0.0.0:8081
```

### Testing Current Backends

```bash
# Test memory backend
cargo run --bin sms -- --db-type memory

# Test RocksDB backend with an isolated path
cargo run --bin sms -- --db-type rocksdb --db-path ./test-data/sms.db
```

## Troubleshooting

### Common Issues

1. **Wrong variable family**: use `SMS_DB_TYPE` / `SMS_DB_PATH`, not `KV_STORE_*`
   ```bash
   # Wrong
   export KV_STORE_BACKEND=rocksdb

   # Correct
   export SMS_DB_TYPE=rocksdb
   ```

2. **Missing database path for persistent data**: set `--db-path` or `database.path`
   ```bash
   cargo run --bin sms -- --db-type rocksdb --db-path ./data/sms.db
   ```

3. **Configuration file not found**: ensure the config file exists
   ```bash
   ls -la config.toml
   ```

### Validation

SMS validates configuration at startup and reports errors for:

- unsupported database backends
- malformed config files
- invalid persistent database paths
- invalid index KV override combinations

## Best Practices

1. Use config files for production rollouts
2. Keep `rocksdb` as the default persistent metadata backend unless you explicitly need ephemeral memory mode
3. Treat `max_cache_size_mb` as a read-cache budget, not a full process memory limit
4. Use isolated `--db-path` values for local experiments and tests
5. Validate config changes before deployment
