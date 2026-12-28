# Instance 与 Execution 索引提交

## 所有权

`InstanceExecutionIndex` 统一管理记录及查询索引。RPC 上报、孤儿清理、执行对账与归档删除均调用同一索引的类型化方法。克隆共享领域互斥锁；SMS 中每个 KV 命名空间只构造一个所有者。这是进程内协调，不是多写者分布式事务。

实现拆分为[模型](../src/sms/instance_execution_index.rs)、[提交](../src/sms/instance_execution_index/commit.rs)、[实例提交](../src/sms/instance_execution_index/instances.rs)、[执行提交](../src/sms/instance_execution_index/executions.rs)与[查询](../src/sms/instance_execution_index/queries.rs)。

## 提交契约

- 节点观测绑定不可转移的所有者。更高序号才更新快照和 SMS 接收时间；相同观测的重放不刷新心跳。
- 摘除时，在同一批次用永久终态记录替换快照并移除任务成员。迟到的停机确认可补全证据，不改变首次摘除时间。
- 执行写入只更新执行记录、全局与任务历史及有界最近历史。删除时清理同一组索引，不修改成员关系。归档内容仍单独删除。
- 打开已有持久索引前，请阅读[退出与部署说明](instance-retirement-design-zh.md)。

## 故障与查询

领域锁覆盖批次构建所需的读取和完整原子提交。提交开始后，即使调用者取消，独立任务仍持锁至提交结束。明确拒绝保留此前状态。结果未知不视为回滚：后续读写必须先成功同步 KV，再重新读取权威数据。

查询共享同一屏障，不修复或回写持久视图。新鲜度仍在查询时过滤。活跃成员不静默截断；最近执行历史保持有界。现有历史排序及分页格式不变。

仅支持当前包装形式的最近历史载荷。不保留旧裸向量读取器、迁移、双写或自动数据删除。

## 事件边界

已移除重放 projector、索引的事件解码入口及 checkpoint API。成功上报不再依赖事件送达。公共事件发布与共享订阅服务也已删除，见[公共事件传输退役](event-transport-retirement-zh.md)。

## 验证

[运行时重开测试](../src/sms/runtime/tests.rs)验证配置指定的 RocksDB 保留执行历史和无关键，同时确认重启后任务成员仅包含节点显式上报的实例。

[行为测试](../src/sms/instance_execution_index/tests.rs)保留分页、保留水位、完整活跃成员集合及终态实例契约。[持久性测试](../src/sms/instance_execution_index/durability_tests.rs)覆盖明确拒绝、未知结果、取消、克隆并发、过时上报、真实实例元数据、执行迁移与删除、只读查询以及 RocksDB 重开。

资源测试检查返回页容量，并复用仅用于测试的当前线程 Rust 分配计量器，比较不同最近历史上限下单条执行提交的分配。不测量进程 RSS，也不证明完整成员扫描具有有界内存。
