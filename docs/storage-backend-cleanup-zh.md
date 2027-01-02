# 存储后端收敛

最终范围内分配检查（原样输出；pending 项未经验证）：

```json
{"allocation_check": {"items": 21, "measured": 2, "excluded": [{"id": "allocation-437", "reason": "BASE and target production parser are identical; the added hunk is cfg(test) assertions only. No production capacity or allocation source changes at this position.", "source": "src/sms/config.rs:parse_object_storage_backend", "status": "not_applicable"}], "pending": 18}}
```

## 支持的后端

生产 metadata 使用 RocksDB。Memory 保留为测试和易失服务显式选择的后端，
不是持久化缓存。Sled、evmap 的实现、依赖和 feature 已移除。
OpenDAL 仍负责 Objects 与 ProjectFS 的内容，不负责其 metadata。

`create_kv_store_from_config` 是配置化创建入口。具体工厂校验后端与参数，
不再使用全局可替换工厂，也不再读取旧 `KV_STORE_*` / `SPEAR_KV_*` 环境路径。
服务保留自身的配置加载，并接受注入的 `Arc<dyn KvStore>`。

[KV 契约](../src/storage/kv.rs)与
[配置](../src/storage/kv/config.rs)、
[工厂](../src/storage/kv/factory.rs)、
[Memory](../src/storage/kv/memory.rs)、
[RocksDB](../src/storage/kv/rocksdb.rs)、分页、原子校验和序列化分离。
领域 Repository 仍然独立，共享 runtime 的权威存储。

## 配置

Cargo 默认 feature 和 Makefile 的双引擎构建均包含 `rocksdb`。
SMS 默认配置、TOML 示例与 Helm 统一使用 RocksDB。
仍可用 `--no-default-features --features wasmi` 构建仅含 Memory 的版本；
此时必须显式配置 Memory。不支持的后端直接失败，不静默降级。

移除未生效的 `pool_size` / `--db-pool-size` / `SMS_DB_POOL_SIZE`，
以及被忽略的 `compression_enabled`。数据库 TOML 与 KV 参数拒绝未知选项。
RocksDB 保持库默认的压缩配置。

SMS 将 `database.max_cache_size_mb`（默认 64 MiB）分给 admin 与 event 数据库。
每个 RocksDB 另允许两个 16 MiB 写缓冲。读缓存、memtable、compaction、
请求缓冲和操作系统内存是不同预算；缓存上限不是进程 RSS 上限。
不引入 Moka。

## 已有数据

此次不是数据格式迁移。保留旧 Sled 目录与内容数据。
RocksDB 只在新的空目录初始化，或打开带 `CURRENT` 的已有 RocksDB 目录；
未知非空目录被拒绝，manifest 由 RocksDB 自身验证。
不自动删除或转换旧文件。

runtime 先初始化 admin，再初始化默认的 `events_kv` 子目录，
不改变已有事件路径。同格式 RocksDB 重启保留数据。
打开任一数据库之前，先验证两份配置。
Sled 切换需要明确的数据迁移方案；只改 `db_type` 不会迁移 metadata。
不能把已有 Objects/ProjectFS 内容连接到空 metadata 后期待自动接管。

## 构建与验证

使用 `make build`、`make test` 或 `bash scripts/cargo.sh <cargo 参数>`。
重复工厂示例已合并为 [kv-config](../examples/kv-config.rs)，通过
`bash scripts/cargo.sh run --example kv-config` 运行；既有
[操作示例](../examples/kv-examples.rs)现演示 RocksDB 持久化。
两个示例的持久化操作均使用临时目录，不接触用户数据库路径。
macOS 包装入口通过 `xcrun` 发现当前 SDK，检查 C++ 标准库头文件并保留调用方参数。
它不安装工具、不修改 shell 配置。前提为 Xcode Command Line Tools、
libclang 及项目正常的原生依赖；其他平台直接透传。

持久化重开与进程突退测试改用 RocksDB；易失原子可见性和有界分页测试使用 Memory。
进程突退绕过析构，但不代表物理断电测试。
容量、Rust 分配字节、原生缓存使用量与 RSS 必须分别报告。
后端专用测试辅助函数及导入仅在 RocksDB 或 RustFS 测试需要时编译，
避免 Memory-only 构建出现未使用辅助函数的 warning。

AWS SDK 用于显式创建 RustFS bucket，以及 `sms-rustfs` feature 下的窄接口
[不可变上传适配器](../src/storage/content/upload.rs)。适配器签名条件 PUT，
并通过 HEAD 检查真实 SHA-256；不替换 OpenDAL 的读取/删除，也不持有元数据。
参见[分布式写入方案](project-filesystem-distributed-write-zh.md)。
`object_store` 保留为独立 S3 验收客户端的开发依赖。

## 资源测量

隔离 RocksDB 测试写入 8,192 / 65,536 条各 1 KiB 的记录（逻辑值共 8 / 64 MiB），
flush 生成 SST 后运行 16 个并发点查/分页读者。
block cache 为 1 MiB 时，启用 feature 的库回归成功执行测得：

| 测量项 | 8 MiB 数据集 | 64 MiB 数据集 |
| --- | ---: | ---: |
| Block cache 容量（字节） | 1,048,576 | 1,048,576 |
| Block cache 使用量（字节） | 1,036,838 | 1,046,545 |
| 采样最大 memtable（字节） | 9,439,232 | 33,319,904 |
| 负载前 RSS（字节） | 18,841,600 | 18,857,984 |
| 负载后 RSS（字节） | 57,556,992 | 88,473,600 |
| 进程峰值 RSS（字节） | 57,573,376 | 88,489,984 |

这是进程隔离的受控测量，不是整个 SMS 的稳态上限。
测试值可压缩，逻辑大小不等于 SST 物理大小。RSS 包含原生分配及运行时内存；
Rust 分配测试仅统计被测调用线程，排除框架和后台线程噪声。
测试断言原生缓存容量/使用量、两个写缓冲的边界、完整数据、有界分页，
以及 RSS 增量小于数据集增量。这些检查和进程突退恢复都不证明物理断电持久性，
也不等于完整分配审计。

## 验收状态

- 启用 feature 的库回归使用 `--include-ignored`：1,023 项通过，无失败或忽略，
  包含真实 ProjectFS RustFS 验收。KV 集成测试通过 15 项，
  Objects RustFS 生命周期验收通过一项。Docker 事件确认两个隔离 RustFS
  容器实际启动并在结束后回收；未复用生产容器或 bucket。
- 继承的 Admin/Console 用例：123 项通过。这是选定的历史回归集，不是前端完整测试集。
- 配置解析使用 32/64 MiB 缓存预算时，隔离执行均分配 3,745 字节 Rust 内存。
  两个输入经过相同的 TOML 数值解析分支；解析配置不会立即分配缓存容量。
- Shell 语法、Helm lint/渲染与 Docker Compose 配置校验通过。
- 完整 `make test` 通过：WasmEdge 库测试 1,001 项、Wasmi 库测试 1,013 项、
  所有启用的集成测试、Admin 235 项、Console 52 项。
  外部服务测试保留原有显式启用条件；该命令本身不证明外部服务已验收。
- benchmark/示例编译，以及 `kv-config`、`kv-examples` 的实际运行均通过。
  Memory-only KV 与 ProjectFS 测试 23 项全部通过，无编译 warning。
  完整 `make test` 之后唯一的代码调整是为测试辅助函数增加 feature 条件；
  调整后的 Memory-only 与启用 feature 的后端测试均再次通过。
  此前一次完整构建因外部 `cargo clean` 删除增量编译文件而中断；
  验收结果以之后成功的完整重跑为准。
- 本轮分配审计有 21 个候选：两项已测，一项因仅涉及测试而排除，18 项未开始。
  上述资源测试不等于穷尽审计。

参见 [Objects 存储](objects-storage-zh.md)、
[ProjectFS 索引](project-filesystem-indexes-zh.md)及
[SMS 缓存预算](sms-cache-budget-zh.md)。
