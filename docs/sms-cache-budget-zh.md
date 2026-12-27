# SMS 数据库缓存预算

`database.max_cache_size_mb` 表示 SMS metadata 与 index 数据库共享的读缓存总预算，单位为 MiB，默认值为 64。它不是进程 RSS 上限。

共享业务元数据句柄统一命名为 `metadata_kv`，与 `index_kv` 区分。索引配置改名见[公共事件传输退役](event-transport-retirement-zh.md)；物理路径、持久化键及数据格式不变。

```toml
[database]
db_type = "rocksdb"
path = "./data/sms"
max_cache_size_mb = 64

[index_kv]
backend = "rocksdb"
params = { path = "./data/events", max_cache_size_mb = "16" }
```

上述示例给 metadata 分配 48 MiB，给 index 分配 16 MiB。未显式配置 index 额度时，两份持久化数据库均分总额，奇数 MiB 的余量归 metadata。只有一份持久化数据库时，它获得全部预算，除非为 index 显式指定了更小的额度。

Memory 不分配数据库读缓存，其中的记录仍是易失数据，也不受这个参数限制。为 Memory index 后端配置缓存参数会被拒绝，不会静默忽略。

总额为零、溢出、不支持的后端、非法 index 数值，以及导致任一持久化数据库不足 1 MiB 的分配，都会在打开任一数据库前被拒绝。显式 index 额度不能超过总额。拒绝分配时，两份配置保持不变。

数据库创建统一由运行时负责。`SmsServiceImpl::with_storage_config` 将现有 `StorageConfig.max_cache_size_mb` 传入作为共享预算，不再提前打开一份未使用的数据库。

RocksDB 将分配值用于 block cache，包括 index/filter 缓存；两个 16 MiB 写缓冲仍按数据库实例单独计算。Compaction、序列化、查询结果、ProjectFS buffer、Memory 记录及 OS page cache 均不包含在内。配置测试不能替代 RSS 测量，参见[后端收敛与负载验证](storage-backend-cleanup-zh.md)。

[缓存预算测试模块](../src/sms/runtime/cache_budget/tests.rs) 覆盖分配策略、非法输入不产生部分更新、TOML 默认值、运行时选择，以及隔离环境下的真实 RocksDB 服务构造。

[运行时配置测试](../src/sms/runtime/tests.rs) 还验证元数据后端选择会保留配置的持久化路径、为 Memory 省略路径，并以明确指向元数据存储的错误信息拒绝不支持的后端。

Objects metadata 迁移、ProjectFS 查询索引及查询内存限制已分别实现，详见[存储设计](metadata-storage-cache-design-zh.md)。
