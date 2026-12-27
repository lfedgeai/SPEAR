# Task 状态对账

[English](task-events-subscriber-en.md) · [Assignment 对账](assignment-reconciliation-zh.md)

## 边界

`TaskStateReconciler` 替代 Spearlet 的 Task 事件订阅器与持久游标。正确清理依赖 SMS 权威 Task 状态，不依赖某一条事件必达。不新增消息中间件、RPC、墓碑存储或兼容订阅器。

新 Task 由现有分配和 invocation 路径按需物化，不再广播到每个 Spearlet。本次不新增运行中 Task 配置替换能力。

## 查询与清理

启用 SMS 连接时，现有 `ControllerGroup` 启动生命周期对账：立即执行，之后每 15 秒执行，独立于分配轮询和事件传输。

1. 遍历本地 SMS 所属 Task（`InvocationType::ExistingTask`）；排除临时 `NewTask` 调用。
2. 调用已有 `TaskService.GetTask`，单次读取超时 5 秒。
3. RPC 错误、超时、缺失载荷、ID 不匹配、未知状态或矛盾响应均保留本地状态。
4. 只有合法 `Deleting` 快照或 `found=false, item=None` 响应允许完整运行态清理。
5. 复用 `delete_task_runtime`：排空并销毁实例，移除本地 Task 及 artifact 关联，清理副本目标，再发送已有的尽力而为删除确认。

单 Task 失败不阻断其他 Task 检查。未完成的清理可在后续轮询重试；生命周期检查不会重新创建本地不存在的 Task。

副本为零不等于删除。生命周期查询共享分配同步互斥锁；完整清理共享单 Task 副本锁。正在停止的 Task 不能通过副本对账继续扩容。

已有 `ReconcileTaskAssignmentsNow` 提示先检查生命周期，再检查分配状态。生命周期读取失败会使本次提示失败，独立的分配轮询仍继续运行。

## SMS 收尾

已有 SMS 分配对账循环同时扫描持久 Task 快照中的 `Deleting`，重试 `complete_task_deletion_inner`。活跃实例记录会延迟完成；满足条件后，既有收尾入口释放 Object consumer、删除 Task 快照和运行态、将 mailbox 标为孤立，并移除分配。

持久删除意图可在确认丢失或 SMS 重启后继续处理，不需要单独重试队列。实例注销失败仍依赖已有实例过期和对账机制；本次未引入多节点确认协议。

## 限制与部署

- 顺序轮询，15 秒不是收敛 SLA。shutdown 停止后续轮次并允许当前轮完成；同步控制器接口不等待 join。
- 公共 Task/Instance/Execution 事件发布与订阅已删除，见[公共事件传输退役](event-transport-retirement-zh.md)；索引继续显式原子提交。
- Spearlet 不再读写 `task_events_cursor_{node_uuid}.json`。不会自动删除已有游标文件、数据库、bucket 或数据卷。
- SMS 与 Spearlet 配套部署，不保留新旧混跑兼容层。

## 代码与测试

- [生命周期控制器](../src/spearlet/task_sync.rs)与[控制器测试](../src/spearlet/task_sync/tests.rs)：立即轮询、停止行为、不依赖 EventsService。
- [权威状态读取](../src/spearlet/execution/manager/task_sync.rs)。
- [真实 RPC 测试](../src/spearlet/execution/manager/task_sync_tests.rs)：完整清理、已删除与存活零副本 Task 的区分、非法响应/错误/超时保留状态、失败隔离、临时 Task 排除。
- [物化与清理测试](../src/spearlet/task_sync_materialization_tests.rs)：保留旧订阅测试中的 artifact 身份和移除断言。
- [SMS 周期收尾测试](../src/sms/task_assignment_rpc/tests.rs)：活跃实例阻止删除，随后无需确认 RPC 即可由周期对账完成。
- [删除意图重启测试](../src/sms/task_status_test.rs)：重新打开存储后，删除中快照仍不可路由。
