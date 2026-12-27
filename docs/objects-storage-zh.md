# Objects 存储

[English](objects-storage-en.md)

## 实例归属

SMS 创建一个 `KvBlobStore`，供 RPC、HTTP 和 Admin 共享。Objects 与
ProjectFS 使用运行时业务 KV，但保持独立 Repository 和内容命名空间。
OpenDAL 负责不可变字节，KV 是唯一 metadata 权威。LocalFS JSON sidecar
和 AWS 内容实现已移除，AWS SDK 仅保留 RustFS 建桶职责。

## 布局与恢复

`object:layout=kv-v1` 标识布局。`object:meta:<uuid>` 保存版本化记录，
`object:by_updated:<20位时间>:<uuid>` 索引就绪对象，
`object:pending:<uuid>` 索引未完成上传和删除。
记录与索引通过一个可靠持久化的 KV 原子批次提交。

上传先发布 `uploading`，写内容，再发布 `ready`。删除检查 pin、保留引用
和消费者后发布 `deleting`，删除内容，最后删除 metadata。启动及下一次
上传会恢复 pending 操作，不通过任意无引用内容推断所属关系。

首次激活要求 Objects metadata 和内容命名空间均为空。发现已有内容、
未知标记或不完整索引时拒绝启动。启动双向校验索引以及就绪内容长度。
没有在线导入、sidecar 回退或自动清理旧数据。部署应使用新空命名空间，
复用旧数据须单独授权离线迁移。

全部生命周期修改使用消费者领域共享写锁。调用方取消后，提交任务仍持有
owned 锁直到提交结束。KV 提交结果未知时，Objects 与消费者读写均等待
成功的同步屏障后恢复。这是单 SMS 协调，不是分布式事务或 CAS。
上传重试不提供请求级去重。

Task 引用在快照发布前先持久化保护。已释放关系对应的持久化 Task 仍引用
对象时继续保护；回滚清理先同步并确认快照不存在。缺失依赖保留既有
blocked Task 行为，uploading/deleting 对象拒绝新消费者。
Task 写失败时可能保守地保留额外保护。

## 内存与成本

- KV 每页最多 128 条，单条 metadata 最多 8 KiB。
- 对象列表默认返回 100 条，最多 1000 条，保留精确总数。
- 筛选和 offset 仍需扫描候选，总工作量可能为 O(N)。
- 内容及列表查询并发上限为 16。metadata 点查共享生命周期读锁。
  写操作在整个 Objects 领域串行执行。
- 上传及完整下载使用 `max_upload_bytes` 限制。完整下载按 1 MiB 范围
  分块组装，单次范围读取最多 16 MiB。
- 消费者响应超过 1024 条明确拒绝，不静默截断。
  删除检查按页流式执行，找到首个保护引用即可停止。
- 数据库缓存使用既有[共享预算](sms-cache-budget-zh.md)，没有额外对象缓存，
  以上边界不等于进程 RSS 上限。

> 当前存储实现已收敛为 RocksDB（持久化）和 Memory（易失）。本文涉及 Sled/evmap、旧工厂和旧环境变量的内容仅作历史记录，不再是可执行配置。当前命令、数据保护和验收边界见[后端清理说明](storage-backend-cleanup-zh.md)。

## IDE 功能选择

[工作区设置](../.vscode/settings.json) 在 Cargo 默认功能之外，为 Rust Analyzer
启用 `sms-rustfs`。受此功能控制的代码会参与分析，不再因未启用而变暗。
该设置不改变命令行或 Docker 的构建参数，不选择运行时后端，
也不会执行被忽略的 E2E 测试。
如果编辑器未自动刷新，请在命令面板执行 `rust-analyzer: Restart server`。

## 历史验证

测试覆盖完整二进制、筛选和总数、重启、pin/refcount、pending 恢复、
旧内容保护、损坏索引、并发 retain、拒绝及未知提交、发布过程中取消。
容量测试比较不同对象大小下的固定范围读取，测量的是返回缓冲容量，
不是峰值分配或原生数据库缓存内存。

启用 `sms-rustfs,sled,rocksdb,evmap` 的库回归通过 1016 项，
一项既有 ProjectFS 真实后端用例保持 ignored。独立的 Objects RustFS
容器用例已显式执行并通过，没有跳过。HTTP 边界测试验证初始化仅建桶一次、
复用已有桶及创建权限。最终 `make test` 成功：WasmEdge 976 项库测试、
Wasmi 988 项、两套集成测试、Web Admin 235 项与 Console 52 项均通过。
外部 AI 测试保留既有凭证门禁，无关 E2E 的 ignored 保持不变。
没有屏蔽测试或编译警告。

正式报告包含 216 项去重用例：186 项继承用例与 30 项新增/修改用例全部
通过，两条继承的 fixed 缺陷均已复验。未采集覆盖率百分比。
混合 `make` 证据包装器因缺少 Go-result 标记拒绝登记，底层命令实际退出
为零；正式报告使用分别有效的 Rust 和前端执行记录。

资源审计的 37 项候选中实测两项，排除一项不分配的 trait 声明，
34 项在时间预算结束时尚未开始。固定 16 字节范围读取在 256 与 4096
字节对象下的返回容量均为 16。这不代表分配审计全部完成，
不宣称已完成原生缓存/RSS 负载测量或物理断电验证。

参见[metadata 设计](metadata-storage-cache-design-zh.md)及
[内容适配器](content-storage-zh.md)。
