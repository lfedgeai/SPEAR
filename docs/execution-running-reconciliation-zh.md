# Running Execution 自动收口

## 概览

SMS 现在会自动收口那些已经持久化为 `running`、但其底层实例已经无法继续证明存活性的 execution。

这补上了下面两段链路之间的空档：

- spearlet manager 会较早把 execution 写成 `running`
- 终态更新仍然依赖稍后到达的异步 completion 或 fatal-exit 信号

## 为什么会出现 stale `running`

execution 会在异步工作真正完成之前先被写成 `running`。正常情况下，最终状态会由后续链路补齐：

- runtime 发出的 completion event
- 当前 spearlet 进程观察到 runtime fatal exit 后合成的失败终态

异步 inflight tracking 只保存在内存里。如果进程重启，或者 completion 链路中断，持久化 execution 记录就可能长期停留在 `running`。

## SMS 侧自动收口

为了让这条链路具备自愈能力，SMS 现在会在两个时机执行 stale `running` reconciliation：

- SMS 启动期间，在既有 startup cleanup 完成后执行一次
- 复用现有 cleanup loop 周期性执行

周期性扫描直接复用 `cleanup_interval` 的节奏，并使用与实例新鲜度判断一致的窗口；该窗口仍然由 `heartbeat_timeout` 推导。

## 收口规则

SMS 会扫描所有持久化状态为 `running` 的 execution，并在以下任一条件成立时把它标记为失败：

- 引用的 task 记录已经不存在
- 引用的 task 已经进入 `deleting`
- 引用的 instance 记录不存在
- instance 已经不再 active and fresh
- instance 仍然 fresh，但它的 `current_execution_id` 在超过一个 stale window 后已经不再指向该 execution

仍然 fresh 且 current 的 execution 会保持不变。

此外，在 task 删除真正完成前，SMS 还会先对该 task 下残留的 `running` execution 做一次定向收口。这样 task 删除完成后，execution history 不需要再等下一轮 cleanup loop 才变成终态。

现在这一步定向收口会先于 task 活跃实例检查执行，因此仅仅由 stale `running` execution 投影出来的 synthetic instance 行，不会再把 task 永久卡在 `deleting`。

## 收口后的状态

当 SMS 收口一条 stale `running` execution 时，会执行以下动作：

- 将状态改为 `failed`
- 设置 `completed_at_ms`
- 推进 `updated_at_ms`
- 不依赖事件发布或消费

在同一次[索引原子提交](instance-execution-index-commits-zh.md)中，SMS 还会直接更新实例读模型，不再发布事件：

- 删除那些仅由 execution 投影临时生成的 synthetic instance 行
- 对于 runtime 显式上报过的实例，清空已经结束的 `current_execution_id`

同时还会写入以下 metadata，方便运维和 Web Admin 区分“自动收口失败”和“runtime 主动上报失败”：

- `stale_running_reconciled=true`
- `stale_running_reason=missing_task | task_deleting | task_deleted | missing_instance | instance_inactive | instance_not_current`
- `stale_running_reconciled_at_ms=<timestamp>`

## 删除顺序测试

服务的后台清理循环和删除 RPC 都可能收口 running execution。任务处于 `deleting` 时由后台清理收口，会记录 `task_deleting`；由删除完成流程主动收口，则记录 `task_deleted`。两者都是合法的删除结果。一个收口过程完成后，后续扫描只选择 running 记录，不改写已有终态记录中的原因或时间戳。

删除 RPC 集成测试不能假设哪条路径先执行。测试必须验证执行进入已完成的失败终态、存在收口标记、原因严格属于上述两种删除原因，并保留原有合成实例清理及归档检查。确定性的收口测试显式执行两种顺序，每次都比较完整终态记录，并确认第二次扫描处理零条执行，避免依赖 sleep、停用后台清理或调度顺序的断言。
