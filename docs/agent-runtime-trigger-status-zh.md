# Agent Runtime Trigger Module 当前状态与后续计划

## 目的

这份文档用于记录 Agent Runtime Trigger Module 的当前交付状态，明确哪些内容已经可以视为完成，并把非阻塞的长期清理项与当前版本的交付标准区分开来。

它主要回答三个问题：

- 哪些能力已经实现并验证完成；
- 哪些内容仍未完全收口，但已经不再阻塞模块交付；
- 哪些内容应当进入后续长期重构 backlog。

相关文档：

- [agent-runtime-trigger-model-zh.md](./agent-runtime-trigger-model-zh.md)
- [endpoint-gateway-design-zh.md](./endpoint-gateway-design-zh.md)
- [task-execution-model-zh.md](./task-execution-model-zh.md)
- [spear-console-overview-zh.md](./spear-console-overview-zh.md)

## 当前 Phase

当前建议把这条模块主线判断为：

- `Phase 1 - 4`：完成
- `Phase 5`：实质完成，包括主要 correctness 与 operability 收口项
- 当前状态：已经进入更接近 `Phase 6` 的稳定化与长期清理阶段，而不再是交付阻塞型实现阶段

更实际的理解是：

- 这个模块已经处于可交付状态；
- 剩余工作主要是更深层的边界清理和长期模型简化；
- 这些剩余项不应再和“当前版本是否可以交付”混为一谈。

## 交付状态

### 总体判断

- 后端核心语义：`大约 90% 完成`
- 这条模块的端到端产品完成度：`大约 85% 完成`
- 当前里程碑是否可交付：`可以`

### 为什么现在可以视为可交付

最重要的 correctness 和 operability 风险已经完成收口：

- trigger/session/runtime 读模型已经显式化，而不是静默截断；
- bounded hot view 现在会暴露 pagination 和 retention 元信息，不再伪装成完整历史；
- task snapshot 已经 durable，并且会在 SMS 启动时恢复；
- task 写路径已经统一到 write-through + rollback；
- Admin UI 已经接住 gateway runtime 读模型；
- Console 也已经具备轻量 runtime inspection，而不再只有本地连接状态；
- 回归测试已经重新收敛，`make test` 通过。

## 已完成范围

### 1. Trigger 与 session 模型统一

已完成：

- session、schedule、webhook、system 路径已经收敛到统一 trigger 模型；
- session 触发与 detached trigger 共用统一的主执行语义；
- detached trigger 元信息已经具备显式的 target-function 和 call-kind 语义；
- remote-function admission 与 bootstrapped-instance prerequisite 已经接入。

### 2. 有界运行时视图显式化

已完成：

- gateway session 列表暴露分页元信息；
- gateway trigger 列表暴露分页元信息；
- gateway session detail 视图暴露分页元信息；
- recent executions 视图暴露 retention-limited 状态和 eviction watermark；
- bounded hot view 不再静默伪装成完整历史。

### 3. Task 权威状态硬化

已完成：

- task snapshot 已持久化到 KV-backed repository；
- SMS 启动时会先恢复 task snapshot，再执行 cleanup 与 reconciliation；
- restore 之后现在还会启动一个非阻塞的 task dependency validation sweep，并把结果写入持久化 `TaskOperationalState` 读模型；
- task 的 register、update、delete-mark、unregister、complete-delete 都已经走 write-through 持久化；
- durable write 失败时会回滚内存中的 task 修改；
- `get_task`、`list_tasks`、`resolve_endpoint` 现在已经由 durable task snapshot 支撑；
- `GetTask`、`ListTasks` 现在会返回把 `Task` 与 `TaskOperationalState` 绑在一起的 `TaskView` 读模型，不再依赖平行数组按位置对齐；
- `ResolveEndpoint` 现在会返回带有显式 `matched` 与 `routable` 语义的 `TaskResolution` 读模型，不再把“endpoint 不存在”和“task 命中了但当前 blocked”压扁成同一个布尔值；
- Admin HTTP 的 task list/detail 响应以及 public task HTTP 响应现在也会透出同一份 `operational_state`，不再只在 gRPC 里可见 restore 诊断；
- `resolve_endpoint` 与 placement 现在会把 `readiness = BLOCKED` 的 task 视为不可路由、不可调度，但不会偷偷改写用户可见的 lifecycle intent；
- endpoint ownership 也已经通过持久化 endpoint index 保存。

### 4. 控制面读路径不再只依赖内存 task 状态

已完成：

- stale-running reconciliation 已改为读取 durable task state；
- orphan-instance cleanup 已改为读取 durable task state；
- task mailbox 校验已改为读取 durable task state；
- 全量 task-assignment reconcile 已改为读取 durable task state。

内存 `TaskRegistry` 保留记录和端点占用，持久快照是控制面查询来源；它不是带淘汰策略的缓存。
- `SmsServiceImpl` 现在也把 Task registry、snapshot repository 和 operational-state 协作者聚合到同一个 task-domain context 里，使服务结构更容易理解。
- P1.3 将内存组件命名为 `TaskRegistry`，实现位于 `sms/tasks/registry.rs`；旧别名和模块入口已删除。查询由 `TaskQueries` 编排，纯过滤位于 `sms/tasks/query_filter.rs`。
- registry 侧残留的列表过滤转发层现在也已经删掉，对应断言直接落在 `tasks/query_filter` 自己的测试里，`TaskRegistry` 只保留内存状态与索引职责。
- task 维度的管理面/运行时查询辅助现在也在 `query_support` 里共享了一份 `GetTaskResponse -> task 是否存在` 的判断，`TaskView` 读模型的拆包逻辑不再在多个调用点重复展开。
- endpoint 规范化、唯一性校验以及旧 endpoint 释放规则现在也通过公共的 `task_indexing` helper 由 `TaskRegistry` 与 `TaskRepository` 共享，同时 durable task snapshot 也会统一持久化 canonical endpoint 值。
- SMS 统一使用具体类型 `TaskRepository` 保存 Task 当前记录、endpoint 索引与删除清理标记。旧 KV 专用名称和 snapshot 别名已删除，不增加 trait 或兼容包装层，存储键与编码保持不变。
- 基于 endpoint 的 task 读取现在也统一经由共享的 `task_lookup` 契约收口，registry 与 snapshot repository 只分别提供索引解析和 task 载入原语，`resolve_task_by_endpoint` / `resolve_routable_task_by_endpoint` 的语义只保留一份实现。
- runtime、mailbox 和 reconciliation 的句柄使用 `task_registry` 与 `task_repository`，明确区分内存协调和记录持久化。保存的 Task 是当前记录，不是历史版本。
- 构造器使用 `TaskRegistry::new()`，协议生成的 `TaskService` 名称不变，不保留业务兼容别名。

### 4.1 Restore 依赖就绪度语义收口

已完成：

- lifecycle `Task.status` 继续表示期望/观测到的任务生命周期状态，不再混装“依赖是否缺失”的运行时语义；
- restore 阶段发现的依赖问题现在通过 `TaskOperationalState` 表达，包含显式的 `readiness`、`failure_class`、`message` 和 `details`；
- 当前 validation sweep 已覆盖 object-backed executable、`file://` 本地可执行路径，以及通过 task config/metadata 约定显式携带的 credential 引用；
- restore 后如果依赖不满足，不会偷偷把 task 改写成 `INACTIVE`，而是保留 lifecycle intent，同时阻止路由与调度。

### 5. Admin UI 交付面

已完成：

- Task Detail 展示 gateway sessions；
- Task Detail 展示 recent triggers；
- Task Detail 展示按 session 聚合的 runtime inspection；
- Task Detail 现在还会展示 task operational readiness、failure class、validation message 以及 bootstrap-blocked 诊断；
- SMS HTTP gateway 与 Web Admin 现在共享同一份进程级 `SessionTriggerStore`，因此 Docker 和多 listener 部署下不会再出现写路径已经记录了 session/trigger、但 Admin 读路径仍然显示空面板的问题；
- SMS HTTP gateway 与 Web Admin 共享进程级 `ExecutionStreamRegistry`。它按 execution ID 登记连接独占的 hub；不会向新连接分配或复用空闲 execution。释放连接绑定即注销登记。
- SMS 启动流程现在会显式创建 `SmsProcessSharedState`，把 task assignment、backend snapshot、placement penalty state 这类 listener 共享的控制面内存状态提升到组合根装配，而不是继续隐藏在 `SmsServiceImpl::new` 内部偷偷创建；
- Instance Detail 展示 recent executions retention 提示；
- task/session/trigger 到 execution detail 的 drill-down 路径已经可用。

### 6. Console 交付面

已完成：

- Console Inspector 展示最近 gateway sessions；
- Console Inspector 展示所选 session 的 trigger 活动；
- Console Inspector 展示 bounded runtime view 的 retention 提示；
- Console Inspector 提供跳转到 Admin 完整 runtime inspector 的入口；
- 主聊天空态里残留的 execution-first 连接文案已经移除。

### 7. 回归收口

已完成：

- fail-fast KV 选择带来的测试和夹具回归已修复；
- `epoll`/`HUP` 关闭路径回归已修复；
- terminal execution 之后 synthetic instance 投影残留问题已修复；
- Wasmi timeout 测试断言已对齐当前 API 语义；
- 完整 `make test` 已通过。

## 哪些内容已经不再阻塞交付

下面这些内容仍然值得继续做，但现在应当视为非阻塞后续项，而不是模块完成前必须收口的最后缺口。

### 1. 更深层的 execution-id 边界清理

状态：

- 仍然值得做
- 但不再是当前交付所必需

原因：

- `execution_id` 作为内部 runtime identity 仍然合理；
- 当前剩余问题主要是某些更底层的 stream/binding surface 仍然把这个 identity 暴露得过高。

### 2. 进一步封装 Task 存储

状态：

- 仍然值得做
- 但不再是当前交付所必需

原因：

- 最高风险的 authority 问题已经解决；
- 剩下更多是 durable repository、cache/projection 和 RPC/application orchestration 的长期清晰化。

### 3. Session-upstream 与 stream-handle 抽象继续收口

状态：

- 属于长期设计优化
- 但不再是当前交付所必需

原因：

- 现有 endpoint/session-first 模型已经可运行；
- 剩余工作更偏向内部抽象质量，而不是修正一个已经错误的产品行为。

## 长期 Backlog

### 应继续保留在 backlog 中的项

- 继续减少 `execution_id` 在网络边界的暴露
- 在合适位置用 session/upstream handle 式的间接层替代 execution-bound stream routing
- 在已完成的 TaskRegistry 和 TaskQueries 边界上继续收紧仓储封装
- 保持已完成的 `task_rpc` 纯适配边界
- 更明确地分离 session identity、trigger identity、execution identity

### 建议的下一批候选项

- 引入独立的 session/upstream binding 抽象，而不是在低层 stream plumbing 中继续复用 execution identity
- 用结构化 active-run reference 替代 `current_execution_id` 的空串/非空串语义
- 继续减少 gateway/runtime observability 响应中的跨层耦合
- 增加更聚焦的 session/runtime drill-down 契约测试

### 可选优化项

- 只有在产品用户确实需要时，再继续丰富 Console Inspector 的更深层 session 字段
- 可以额外补一份更显式的状态总览文档，用来统一说明 task/session/execution 各类 retention policy

## 当前版本的完成标准

当以下条件全部满足时，这条模块主线就应被视为在当前里程碑中完成：

- task authority 可以跨 SMS 重启保留；
- trigger/session/runtime 读模型对 bounded retention 的语义表达真实且显式；
- Admin 与 Console 都具备足够的 runtime visibility 用于调试；
- trigger/session 路径与 endpoint/session-first 模型保持一致；
- 回归测试通过。

这些条件现在已经满足。

## 最终结论

Agent Runtime Trigger Module 现在应当被视为：

- 对当前里程碑来说已经功能完成；
- 在 Admin 与 Console 两侧都具备运行时可观测性；
- 已经对之前最影响信心的 correctness 问题做了实质性硬化；
- 后续仍可继续做更深层重构，但不需要等这些长期重构完成之后，才把它叫做“完成”。
