# 公共事件传输退役

## 范围

Assignment 对账、Task 生命周期轮询及 Instance/Execution 原子提交完成后，仓库消费者检查未发现剩余生产订阅者。共享 `UnifiedEventBus`、公共 `EventsService.SubscribeEvents`、事件信封、Task 事件 DTO、重放任务及发布调用已删除。这是明确的 API 删除，不提供兼容别名，也不引入新的通用总线。

## 保留职责

- Assignment 变更先提交派生状态，再通过即时 RPC 提示；独立轮询补偿漏通知。
- Task 生命周期轮询及持久化删除意图补偿丢失的删除确认。
- Instance/Execution 记录与查询索引原子提交，继续拒绝过时上报。
- Instance 删除成功提交后仍将 agent mailbox 标记为 orphaned；拒绝过时删除时不改变 mailbox 生命周期。
- Mailbox 消息、执行日志与产物、MCP/凭证 watch、后端控制流及用户对话流仍是独立能力，不删除，也不改为可合并的状态通知。
- 不把原来的尽力事件发布误认为审计日志或可靠送达保证。

## 存储配置

原事件数据库同时包含 Instance/Execution 权威索引。因此保留独立数据库，配置改名为 `index_kv` 与 `SMS_INDEX_KV_BACKEND` / `SMS_INDEX_KV_PATH`，旧名称不作为别名。外部配置需更新名称，并保留预期的存储路径。

默认物理路径保持不变：`database.path/events_kv`，数据库路径为空时为 `./data/sms-events`。Docker 与 Helm 示例也保留现有路径。这些目录名称只是存储位置，不代表仍启用事件能力。

不自动删除或迁移数据库、bucket、namespace、volume、事件记录或用户游标文件。未使用的旧事件键可能仍保留在磁盘；不要删除整个原事件数据库，其中仍包含有效索引。

两个数据库继续共享 [SMS 缓存预算](sms-cache-budget-zh.md)。跨数据库原子性、多进程写者及运行时关闭所有权不属于本次改动。

## 验证

业务测试直接检查查询及持久状态，不再依赖已删除的重放协议。已有对账与持久性断言继续启用，另覆盖重开索引且不删除无关键、显式索引配置、缓存预算解析不按配置额度预分配内存、清理过程分配不随无关元数据增长，以及接受/拒绝过时实例删除时的 mailbox 保留行为。这些定向分配测试不代表完整内存或 RSS 验收。

参见[索引提交契约](instance-execution-index-commits-zh.md)、[Task 对账](task-events-subscriber-zh.md)及[模块化路线](architecture-modularity-roadmap-zh.md)。
