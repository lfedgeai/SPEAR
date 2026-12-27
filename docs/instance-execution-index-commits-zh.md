# Instance 与 Execution 索引提交

## 所有权

`InstanceExecutionIndex` 统一管理记录及查询索引。RPC 上报、孤儿清理、执行对账与归档删除均调用同一索引的类型化方法。克隆共享领域互斥锁；SMS 中每个 KV 命名空间只构造一个所有者。这是进程内协调，不是多写者分布式事务。

实现拆分为[模型](../src/sms/instance_execution_index.rs)、[提交](../src/sms/instance_execution_index/commit.rs)、[实例提交](../src/sms/instance_execution_index/instances.rs)、[执行提交](../src/sms/instance_execution_index/executions.rs)与[查询](../src/sms/instance_execution_index/queries.rs)。

## 提交契约

- 接受实例上报时，原子写入记录、清除 tombstone 并更新任务成员关系，包括移除旧任务归属。
- 删除实例时，原子移除记录和成员关系，并写入 tombstone。
- 接受执行上报时，原子写入记录、替换全局及任务历史键、更新有界最近历史及淘汰水位，并应用实例状态变化。
- 删除执行时，在同一 KV 批次中移除全部历史索引及当前实例关联。归档内容删除仍为独立操作，不是跨存储事务。
- 较旧时间戳在任何索引变化之前被拒绝；相等时间戳沿用既有接受规则。
- 派生实例的时间戳来自执行上报，不使用事件重放时间。执行上报不替换真实实例心跳或元数据。终态上报清除真实实例上匹配的当前执行，并为派生实例写入 tombstone。

## 故障与查询

领域锁覆盖批次构建所需的读取和完整原子提交。提交开始后，即使调用者取消，独立任务仍持锁至提交结束。明确拒绝保留此前状态。结果未知不视为回滚：后续读写必须先成功同步 KV，再重新读取权威数据。

查询共享同一屏障，不修复或回写持久视图。新鲜度仍在查询时过滤。活跃成员不静默截断；最近执行历史保持有界。现有历史排序及分页格式不变。

仅支持当前包装形式的最近历史载荷。不保留旧裸向量读取器、迁移、双写或自动数据删除。

## 事件边界

已移除重放 projector、索引的事件解码入口及 checkpoint API。成功上报不再依赖事件送达。公共事件发布与共享订阅服务也已删除，见[公共事件传输退役](event-transport-retirement-zh.md)。

## 验证

[行为测试](../src/sms/instance_execution_index/tests.rs)保留分页、保留水位、完整活跃成员集合及终态实例契约。[持久性测试](../src/sms/instance_execution_index/durability_tests.rs)覆盖明确拒绝、未知结果、取消、克隆并发、过时上报、真实实例元数据、执行迁移与删除、只读查询以及 RocksDB 重开。

资源测试检查返回页容量，并复用仅用于测试的当前线程 Rust 分配计量器，比较不同最近历史上限下单条执行提交的分配。不测量进程 RSS，也不证明完整成员扫描具有有界内存。
