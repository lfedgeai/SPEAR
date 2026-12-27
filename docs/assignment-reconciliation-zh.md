# Assignment 状态对账

[English](assignment-reconciliation-en.md) · [架构实施路线](architecture-modularity-roadmap-zh.md)

## 边界

这是事件机制收敛的第一批实现，只处理 Task 副本分配。没有引入新的消息中间件、订阅协议、通用通知框架或旧接口兼容层。

SMS 的 `TaskAssignmentService` 保存根据 Task 与节点计算的内存分配状态；本批没有新增持久化 Assignment 数据库。Spearlet 以成功返回的完整节点分配集合为目标，而不是回放分配事件。

## 调用路径

```text
SMS 更新分配状态
  -> 向新增、更新、移除分配的节点发送 ReconcileTaskAssignmentsNow
  -> Spearlet 调用 ListNodeTaskAssignments
  -> 校验完整响应
  -> 应用目标副本数

Spearlet 启动立即查询，随后每 15 秒独立查询
  -> 与即时对账使用相同入口
```

- 即时 RPC 是尽力而为的加速提示；网络连接超时为 3 秒，调用超时为 5 秒。失败只记录日志，不回滚已经提交的分配。
- 轮询不依赖 `EventsService`、事件订阅成功、持久日志、游标或回放。漏通知时由后续轮询恢复，不提供严格的 15 秒收敛 SLA。
- 分配查询有 10 秒读取超时；查询失败或超时不改变已有目标，不解释为空集合。快照应用不使用此超时，避免中途取消状态修改。
- 周期与即时对账共享互斥锁，覆盖查询到应用全过程，避免两个 SMS 查询响应交错覆盖目标。
- 响应中的节点必须匹配请求，Task ID 不能为空白，Task ID 不能重复；全部验证完成后才开始应用。
- 完整成功响应中缺失的本地 Task 目标为零；指定 Task 的即时对账只应用该 Task。重复快照不应重复创建已有副本。
- `TaskAssignmentReconciler` 由进程的 `ControllerGroup` 启动。停机时不再轮询，已经开始的一轮继续完成；`RunningControllers::shutdown` 等待所有控制器退出，超出进程截止时间则报错。

## 删除与部署

移除分配也会通知原节点。目标副本数为零只负责缩容，不替代完整 Task 删除中的执行取消、资源清理和删除确认。

已删除 Assignment 的事件发布、订阅入口及 `RESOURCE_TYPE_TASK_ASSIGNMENT`，包括原编号和名称的 reserved 声明；其余 protobuf 编号不变。SMS 与 Spearlet 必须配套部署，不支持新旧混跑。本批不删除实际事件数据库或用户数据。

Spearlet 现已使用 [Task 生命周期对账](task-events-subscriber-zh.md)，即时提示先检查生命周期再检查分配状态。公共 Task 与 Instance/Execution 事件发布已删除，见[公共事件传输退役](event-transport-retirement-zh.md)；查询索引 projector 已由[原子提交](instance-execution-index-commits-zh.md)替代。Mailbox、一次性执行和审计事实不能套用可合并的最新状态通知语义。

## 代码与验证

- [SMS 提交与通知](../src/sms/task_assignment_rpc.rs)
- [Spearlet 周期控制器](../src/spearlet/task_assignments.rs)
- [统一对账入口](../src/spearlet/execution/manager.rs)
- [SMS 通知测试](../src/sms/task_assignment_rpc/tests.rs)：提交先于通知、通知失败不回滚、移除通知、节点去重、不再写事件日志。
- [轮询测试](../src/spearlet/task_assignments/tests.rs)：没有事件服务仍可启动、失败重试、停止行为。
- [快照测试](../src/spearlet/execution/manager/assignment_sync_tests.rs)：错误与超时保留目标、非法响应不部分应用、并发串行化、指定 Task 清理。
- [副本测试](../src/spearlet/execution/manager/tests.rs)：重复快照保留相同实例，完整空快照清空副本但保留 Task，重复清零仍然安全。

Task 生命周期轮询、删除补偿与 Instance/Execution 索引持久提交已实现。后续删除没有消费者的事件设施，再推进整体模块化；这些后续阶段尚未完成。
