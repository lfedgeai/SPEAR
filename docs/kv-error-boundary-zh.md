# KV 错误边界

## 归属

[KvError](../src/storage/kv/error.rs) 属于存储层。KV 接口、Memory/RocksDB、工厂、分页和序列化均返回该类型，不导入 SMS、Spearlet、tonic 或 axum。应用拥有领域与协议转换。不增加存储管理器、兼容别名或并行实现。

[SmsError::Storage](../src/sms/services.rs) 保留 `KvError` 及其原始错误链。后端、I/O、工作线程与编解码错误保留有类型的 `source`，不再仅压缩为字符串。SMS 配置断言移到 [SMS 配置测试](../src/sms/config/tests.rs)，包含既有分配量回归测试。

## 契约

| 存储结果 | 含义 | SMS gRPC | Project HTTP |
|---|---|---|---|
| `Ok(None)` / `Ok(false)` | 键不存在 / 未删除记录 | 由领域决定 | 由领域决定 |
| `InvalidArgument` | 游标、范围参数或键格式无效 | InvalidArgument | 400 |
| `Configuration` | 不支持的后端配置 | InvalidArgument | 400 |
| `Unsupported` | 后端不能执行该操作 | Internal | 500 |
| `Backend` | 后端、文件系统或工作线程故障 | Internal | 500 |
| `Codec` | 序列化或解码失败 | Internal | 500 |

领域 `NotFound` 与 `Conflict` 仍为领域错误，保留原映射。不能把存储失败转换为记录不存在。应用仓储在现有边界转换错误，不增加自动重试。

`AtomicWriteError::Rejected` 和 `Unknown` 保持独立且语义不变。Unknown 表示写入可能已提交，不等于回滚。普通批次仍按顺序执行，并非原子批次。数据键、序列化格式、缓存预算、锁、持久化及用户数据不变。

## 明确变化

- 公开 KV Rust 签名返回 `KvError`，不再返回 `SmsError`；自定义后端和故障夹具实现新契约。
- 不支持的后端配置现在归为配置错误，而非序列化错误。经 SMS 转换后为 InvalidArgument，不再是 Internal。
- 原生后端及工作线程故障显示 `Storage error: …`；不支持同步显示 `Unsupported storage operation: sync`。编解码消息保留序列化类别。
- 无法检查数据库目录归为后端错误，不再是无效请求。拒绝在非空未知目录初始化仍为无效参数，保留目录内容。
- node/resource 键前缀无效归为无效参数，UUID 内容错误仍为编解码失败。
- 既有协议专属上下文包装保留，因此完整文案可能包含新的嵌套存储错误文本。

SDK 和 WASM hostcall 不需要签名变化：它们消费未改变的协议契约，而非 Rust KV trait。

## 验证

[边界测试](../tests/kv_error_boundary_tests.rs)检查有类型的错误来源、完整错误消息、缺失与读取失败的区别、分页校验、工厂分类、已有文件保护，以及整个 storage 不存在应用或协议依赖。Project HTTP 适配器测试其真实转换。既有 Memory/RocksDB CRUD、分页、原子写入及恢复测试保留原断言。

定向验证通过 399 条 Rust 测试（376 条库测试、23 条集成测试），保留一条原有 Docker/RustFS ignored 测试。另有 130 条继承前端测试通过。本批新增 11 条测试、修改或迁移两条，未采集覆盖率百分比。

资源检查中，32/64 MiB 缓存预算的配置选择均分配 772 字节；在 2/64 条匹配记录中读取一条 Memory 分页均分配 415 字节。扫描共十个位置：两个仅有局部测量、一个因构造函数已删除而排除、七个仍待验证。这些结果不能证明整个差异段、原生分配或进程 RSS 的上限。

触发 `348cfa39-cc1e-4421-af6d-04746c94dba5` 的正式发布受 `INPUT_UNBOUND` 阻塞：`task_repository.rs` 同时包含生产代码与内联测试，但执行身份仅将其归为测试输入。403 条唯一报告用例与两项实际复验的继承缺陷均保留；尚未发布报告，也未关闭触发。最终定向 Rust 执行：`2206d739-98ed-4622-9bd8-6b45d11d74b2`。

磁盘空间恢复后，完整 `make test` 已通过，包括[修正后的 KV 示例](../examples/kv-examples.rs)的编译。WasmEdge 通过 1084 条库测试，Wasmi 通过 1088 条；两个引擎也均完成集成测试。Web Admin 通过 242 条，Console 通过 52 条。本次仅关闭测试构建的调试符号和增量编译以减少磁盘占用，未改变测试范围。这一工程验收结果不改变上文单独记录的正式报告发布状态。
