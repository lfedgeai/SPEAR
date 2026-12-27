# Agent Runtime Trigger Model（总体设计与详细设计）

## 背景

当前 SPEAR 的 `task / instance / execution` 模型更接近传统 FaaS，但目标中的 agent 运行方式并不完全符合 FaaS 假设：

- agent 实例需要长时间存活，而不是仅按请求短暂存在。
- 触发源不止用户调用，还包括 `schedule`、`session`、`webhook`、`system`。
- 当前主要执行入口仍然应当是 `main`。
- `wasm` 实例通常默认应视为非可重入（non-reentrant），同一实例同一时刻最多只能有一个 guest 调用在运行。
- 未来需要保留从其他 spearlet 或内部系统请求同一实例执行“非主函数”的扩展能力。

这意味着现有模型里把 `execution` 同时当作“用户入口”“交互连接”“一次 guest 调用”“运行期观察对象”的做法会越来越别扭。

本设计的目标不是立即推翻现有实现，而是在保持当前 `main` 驱动逻辑可用的前提下，重新整理顶层抽象与内部职责边界。

相关上下文文档：

- [agent-runtime-trigger-status-zh.md](./agent-runtime-trigger-status-zh.md)
- [invocation-execution-model-refactor-en.md](./invocation-execution-model-refactor-en.md)
- [endpoint-gateway-design-en.md](./endpoint-gateway-design-en.md)
- [task-execution-model-en.md](./task-execution-model-en.md)

## 设计目标

- 统一触发模型，明确 `schedule / session / webhook / system` 都是触发源，而不是不同的执行模型。
- 保持当前阶段“每次触发调用主函数 `main`”的语义。
- 明确一次触发对应一个有生命周期的运行单元，并为其定义 timeout 规则。
- 明确实例是长生命周期实体，而一次运行是短到中等生命周期实体。
- 默认遵守 `wasm` 非可重入约束：同一个实例同一时刻最多一个运行。
- Session 触发要支持“断连后保留一段时间”的会话存活策略。
- 为未来“在已经 boot/main 过的实例上调用非主函数”预留扩展接口，而不破坏当前模型。
- 在不大面积重写 runtime 的前提下，给出现实可落地的迁移路径。

## 非目标

- 当前阶段不把 guest 编程模型直接切换成“`main` 永久阻塞内部事件循环”。
- 当前阶段不要求 `wasm` 实例支持并发重入。
- 当前阶段不重做 SMS placement 或 node 级调度算法。
- 当前阶段不要求一次 session 连接长期绑定一个永不结束的 execution。

## 规范化名词

### Agent

控制面上的逻辑定义，当前可继续沿用 `task` 作为存储/兼容名，但产品与文档层建议逐步引入 `agent` 心智模型。

- 绑定 artifact、runtime、资源限制、endpoint、调度策略。
- 描述“应该有多少 replica / instance”。

### Instance

某个 Spearlet 节点上承载 agent 的长生命周期 runtime 实例。

- 对 `wasm` 来说，它是一个长期存活的 VM。
- 默认非可重入。
- 可以跨多个触发重复复用。

### Trigger

一次外部或内部触发请求。

标准触发源：

- `event.source = schedule`
- `event.source = session`
- `event.source = webhook`
- `event.source = system`

### Run

一次由触发产生的、边界清晰的 guest 调用。

- 当前阶段每个 run 默认调用 `main`。
- 每个 run 都有独立 `run_id`、状态、日志、artifact、timeout。
- 当前实现上可继续映射到 `execution`，但设计语义上建议逐步把它从“产品入口对象”降级为“运行观测对象”。

### Session

用户或外部客户端与 agent 的交互连接。

- Session 不是 run。
- Session 可以存在而当前没有 run。
- Session 触发 run，但不等于 run。

## 核心设计结论

### 结论一：统一触发，不统一连接

`schedule / session / webhook / system` 应统一为 Trigger 模型，但 Session 连接本身不应等价于 Run。

建议分层如下：

- 连接层负责维护 session 生命周期。
- 触发层负责把外部刺激变成标准 Trigger。
- 运行层负责把 Trigger 调度到某个空闲 Instance 上，生成一个 Run。

### 结论二：当前阶段保持“Trigger -> main()”

当前阶段为了兼容现有实现与 guest 习惯，建议所有标准触发都走统一入口函数：

- `function_name = main`

即：

- `schedule` 触发运行 `main`
- `session` 首次业务事件触发运行 `main`
- `webhook` 触发运行 `main`
- `system` 触发运行 `main`

这不是最终形态，但它在当前阶段最稳，因为：

- 不要求 guest 暴露一组新的 handler 函数。
- 不要求 runtime 立即支持 boot/dispatch 两段式 ABI。
- 不要求现有 `execution` 上报链路完全改名。

### 结论三：Instance 是长生命周期，Run 是短生命周期

同一个 instance 可以服务多个 trigger，但同一时刻只能服务一个 run。

因此：

- 没有 Trigger 时，允许存在空闲 Instance、没有 Run。
- Session 建立后，允许存在 Session、没有 Run。
- Run 完成后，允许 Instance 继续存活并等待下一次 Trigger。

### 结论四：默认只选择“当前没有进行中 run”的实例

调度一个新 Trigger 时，候选实例必须满足：

- instance 处于 `Running/Ready` 可路由状态。
- 当前没有进行中的 run。
- 没有被标记为 draining / stopping / unhealthy。

也就是说，当前设计下“找 instance 的时候应该是没有正在有 execution 的 instance”是正确的，并应提升为调度规则，而不是仅仅碰巧如此。

### 结论五：为未来非主函数调用预留扩展口

当前 Trigger 默认调用 `main`，但数据模型和 API 要预留：

- 指定 `target_function = main | <custom>`
- 标识来源 `call_kind = trigger_main | remote_function`

这样未来可以支持：

- 其他 spearlet 直接请求某个 agent 在已有实例上执行非主函数。
- 内部系统在同一实例上发起控制函数、管理函数、工具函数调用。

但这类调用在调度规则上仍然必须遵守实例非可重入约束。

## 总体架构

建议把现有架构整理成五层。

### 1. Agent Definition Layer

职责：

- 保存 agent/task 定义。
- 维护 desired replicas、artifact、resource、endpoint。

当前主要对应：

- SMS Task Service
- placement / assignment

### 2. Instance Lifecycle Layer

职责：

- 创建、启动、心跳、健康检查、停止、清理 instance。
- 维护 instance 空闲/忙碌状态。

当前主要对应：

- `TaskExecutionManager`
- runtime `create_instance/start_instance/stop_instance`
- SMS instance registry

### 3. Trigger Ingress Layer

职责：

- 接收 `schedule / session / webhook / system` 触发。
- 统一生成标准 TriggerRecord。
- 负责 source-specific 元数据封装，但不直接决定具体实例。

建议新增或明确的入口：

- `TriggerService.SubmitTrigger`
- `SessionService.OpenSession / CloseSession / SubmitSessionInput`
- `WebhookGateway`
- `SchedulerTriggerLoop`
- `SystemTriggerPublisher`

### 4. Run Dispatch Layer

职责：

- 为 Trigger 选择一个空闲 Instance。
- 构造 RunRecord。
- 决定目标函数，当前默认是 `main`。
- 应用 timeout、取消、重试和日志归档策略。

当前主要对应：

- `Invocation::submit`
- scheduler `select_instance`
- execution begin/final reporting

### 5. Session Attachment Layer

职责：

- 维护浏览器/客户端连接。
- 把 session 输入转成 trigger。
- 把 run 输出回流到 session。
- 在 session 断连后应用保活超时。

当前已确定移除 “by execution attach”，统一只保留 “by session / endpoint attach”。

## 详细设计

## 一、状态机设计

### Instance 状态机

建议显式区分“实例是否存在”和“实例是否可接受新 run”：

```text
Cold
-> Starting
-> Ready
-> Busy
-> Ready
-> Draining
-> Stopped

Any -> Error
```

语义：

- `Cold`: 尚未创建或尚未注册。
- `Starting`: runtime 已在创建或启动中。
- `Ready`: 可接收新 Trigger。
- `Busy`: 当前已有进行中的 Run。
- `Draining`: 不再接收新 Run，等待当前工作结束或被清理。
- `Stopped`: 终态。
- `Error`: 错误终态或待回收状态。

### Run 状态机

```text
Accepted
-> WaitingForInstance
-> Starting
-> Running
-> Completed | Failed | Cancelled | Timeout
```

说明：

- `Accepted`: Trigger 已被系统接收。
- `WaitingForInstance`: 正在等待空闲实例。
- `Starting`: 已选中实例，正在开始一次 guest 调用。
- `Running`: guest 已进入 `main`。
- 终态：`Completed / Failed / Cancelled / Timeout`。

### Session 状态机

```text
Opening
-> Active
-> DisconnectGrace
-> Closed
```

说明：

- `Active`: 用户已连接。
- `DisconnectGrace`: 用户断连后保留一段时间，允许重连。
- `Closed`: 超过 grace 时间或被显式关闭。

## 二、Timeout 设计

### 通用规则

每个 Run 都有 `timeout_ms`。

当前默认策略：

- `schedule`: `timeout_ms = 0`
- `webhook`: `timeout_ms = 0`
- `system`: `timeout_ms = 0`
- `session`: `timeout_ms = disconnect_grace_ms`

解释：

- `0` 代表当前阶段“不主动按时限终止”。
- Session 的 timeout 不应按传统函数调用时长理解，而应与连接断开后的 grace 生命周期绑定。

### Session 特殊规则

建议新增两个字段：

- `session_disconnect_grace_ms`
- `session_idle_timeout_ms`

当前最小落地版本可只实现：

- 用户断连后进入 `DisconnectGrace`
- 若在 `grace_ms` 内未重连，则关闭 session，并对关联中的 run 发送终止请求，使 run 与连接一起结束

备注：

- 当前决策为：Session 断连 grace 到期后，run 和连接都断掉。
- 后续如需支持“断连但保活 run”的 agent 类型，应作为显式策略扩展，而不是当前默认行为。

## 三、Trigger 到 Run 的调度规则

### TriggerRecord

建议新增规范化 TriggerRecord：

- `trigger_id`
- `agent_id`
- `source`
- `session_id?`
- `payload_ref?`
- `headers`
- `metadata`
- `created_at_ms`
- `requested_timeout_ms`
- `target_function = main`
- `call_kind = trigger_main`

### 调度算法

当前阶段的调度规则建议如下：

1. 找到 agent 对应的 healthy instances。
2. 过滤掉所有 `Busy / Draining / Starting / Error` 实例。
3. 只保留当前没有进行中 run 的实例。
4. 若存在 Ready 实例，则选择一个。
5. 若不存在 Ready 实例，则当前阶段直接返回失败。
6. 创建 RunRecord，并以 `function_name = main` 进入当前 execution/invocation 路径。

当前决策补充：

- 当所有实例 Busy 时，Trigger 失败。
- 自动扩缩容作为未来能力预留，不纳入当前阶段默认行为。

### 为什么不能直接复用当前 running execution

对当前模型来说，`session` 不应默认 attach 到“某条现存 execution”。

原因：

- 现存 execution 只是一次历史或正在运行的 guest 调用。
- 用户连接是会话语义，不应该强依赖 execution 是否已存在。
- 当前阶段所有 Trigger 都应当独立产出一个 Run。

因此当前方案不再保留 `by execution` attach 路径：

- 用户连接统一走 session / endpoint
- execution 只作为运行记录与观测对象存在
- 调试与运维改为查看 execution 详情，而不是直接 attach

## 四、函数入口设计

### 当前阶段

统一入口：

- `main`

运行规则：

- 每次 Trigger 触发都调用 `main`
- 传入标准化 Trigger 上下文

建议统一输入信封：

- `trigger_id`
- `source`
- `session_id`
- `metadata`
- `payload`
- `deadline_ms`

### 未来扩展

为未来非主函数调用预留：

- `target_function`
- `call_kind`

建议规范：

- 当前标准 Trigger 只能使用 `target_function = main`
- 未来远程函数调用可使用 `target_function = <custom>`
- `call_kind = remote_function` 时跳过 Trigger source 限制，但仍遵守实例 Busy 约束
- `call_kind = remote_function` 的前提是目标实例已经至少成功完成过一次 `main`

## 五、对当前架构的改进点

下面按模块列出建议修改点。

### A. SMS / 控制面

#### 需要改进

- 当前控制面仍把很多用户入口语义压在 `execution` 上。
- Endpoint 连接路径仍偏向“找或创建 execution”，而不是“接收 Trigger 并等待 Run 分派”。

#### 建议

- 新增 Trigger 一等模型，而不是仅把 execution 当触发对象。
- 新增 Session 一等模型，用于连接生命周期与断连 grace 管理。
- `execution` 继续保留，但在 API 与 UI 语义上弱化为 Run 观测对象。

#### 最小新增能力

- `TriggerRegistry` 或 `TriggerStore`
- `SessionStore`
- `RunStore` 与现有 `execution index` 并存或映射

### B. Spearlet Manager

#### 需要改进

- 当前 `Invocation::submit()` 更像“立即发起一次函数调用”，缺少标准 Trigger 入队层。
- 当前缺少显式 `instance busy` / `instance ready` 的统一调度状态。

#### 建议

- 引入 `SubmitTrigger` 到 `RunDispatch` 的显式阶段。
- 在 manager 内部维护：
  - instance 可接新 run 状态
  - run 与 instance 绑定关系
  - session-trigger 特殊 timeout 语义

#### 最小改造

- 现有 `ExecutionWorkItem` 前再加一层 `TriggerWorkItem`
- `TriggerWorkItem -> RunWorkItem(function=main)`
- 调度时严格过滤 `current_execution_id` 非空的实例

### C. Runtime / Wasm 层

#### 需要改进

- 当前运行路径默认是一次 invocation 直接调指定函数，但还没有“标准 Trigger envelope”。
- timeout 与 session 断连的宿主语义没有明确定义。

#### 建议

- 保持 runtime 仍执行函数调用，但统一把 Trigger 上下文编码为宿主传入上下文。
- 明确 runtime cancellation point 与 timeout 检查点。
- 对 `timeout_ms = 0` 明确定义为“不由宿主主动超时取消”。

#### 未来预留

- 允许 `target_function != main`
- 允许 guest 读取 `call_kind`
- 允许 guest 区分 `schedule/session/webhook/system`

### D. Endpoint / Console / Session 网关

#### 需要改进

- 当前 endpoint gateway 的主语义还是“复用或启动 execution stream”。
- 用户连接与 execution 生命周期耦合过紧。

#### 建议

- 引入 `session_id` 为主语义。
- 用户连接只创建/恢复 Session，不必立即依赖 execution 已存在。
- 当用户发送首个业务输入时，才提交一个 `source=session` 的 Trigger。
- session 类型 run 的 timeout 绑定到 disconnect grace。

#### 最小迁移方式

- 保留现有 execution stream 通道作为内部实现。
- 在外部 API/UI 上改成：
  - connect endpoint -> create/open session
  - send message -> submit session trigger -> create run(execution)

补充决策：

- Session 断连 grace 到期时，同时关闭 session 并终止其关联 run。

### E. 观测与存储

#### 需要改进

- 当前日志、artifact、状态查询几乎都围绕 execution。
- 缺少 Trigger 与 Session 的历史。

#### 建议

- 增加 Trigger 历史查询。
- 增加 Session 生命周期查询。
- 保留 Run/Execution 的日志与 artifact 查询。

建议关系：

- Session -> many Triggers
- Trigger -> one Run
- Run -> logs / artifacts / captures

## 六、建议的数据模型

### SessionRecord

- `session_id`
- `agent_id`
- `status`
- `connected_client_count`
- `opened_at_ms`
- `last_client_disconnect_at_ms`
- `disconnect_grace_ms`
- `closed_at_ms`
- `metadata`

### TriggerRecord

- `trigger_id`
- `agent_id`
- `source`
- `session_id?`
- `target_function`
- `call_kind`
- `payload_ref`
- `headers`
- `metadata`
- `requested_timeout_ms`
- `status`
- `created_at_ms`

### RunRecord

- `run_id`
- `trigger_id`
- `agent_id`
- `instance_id`
- `target_function`
- `status`
- `started_at_ms`
- `completed_at_ms`
- `timeout_ms`
- `cancel_reason`
- `metadata`

兼容关系：

- 当前阶段 `run_id` 可直接映射到 `execution_id`
- `RunRecord` 可在现有 execution store 上演化出来

## 七、API 设计建议

### 对外 API

#### Session API

- `POST /agent-sessions`
- `GET /agent-sessions/{session_id}`
- `DELETE /agent-sessions/{session_id}`
- `POST /agent-sessions/{session_id}/inputs`

语义：

- 建立/关闭会话
- 发送 session 输入，触发一个 `source=session` 的 Trigger

#### Trigger API

- `POST /agents/{agent_id}/triggers`
- `GET /triggers/{trigger_id}`

请求体：

- `source`
- `payload`
- `session_id?`
- `timeout_ms?`
- `metadata`

#### Run API

- `GET /runs/{run_id}`
- `GET /runs/{run_id}/logs`
- `GET /runs/{run_id}/artifacts`

### 内部 API

建议新增内部 gRPC 语义：

- `SubmitTrigger`
- `CancelRun`
- `OpenSession`
- `CloseSession`
- `DispatchFunction`（未来扩展）

当前阶段 `SubmitTrigger` 最终仍可复用现有 invoke 路径，只是明确在参数中加入：

- `source`
- `target_function`
- `call_kind`
- `session_id`
- `timeout_ms`

## 八、迁移方案

### Phase 1：语义整理，不大改执行链

- 增加 Trigger 与 Session 文档和协议字段。
- 外部入口开始区分 Session 和 Run。
- 内部仍复用现有 `execution` 作为 Run 载体。
- 所有 Trigger 统一映射为 `function_name = main`。

### Phase 2：控制面显式存 Trigger / Session

- 落 SessionStore 与 TriggerStore。
- UI 从“execution 为入口”切到“session/trigger 为入口”。
- Endpoint gateway 从“复用 execution”改成“创建 session，提交 trigger”。

当前 Phase B 第一批切口已经落地：

- SMS `endpoint_gateway` 现在会为每条用户 WebSocket 连接显式创建 `session` 记录，并在连接关闭时将其标记为 closed。
- 每次 gateway 真正提交一次 `main` 调用时，都会显式创建一条 `trigger` 记录，并在成功绑定 execution 或失败时刷新 trigger 状态。
- 同一个 gateway session 当前只允许绑定一个 execution：session 建立后就会立即创建并连上这一个 execution，后续所有 stream 都复用它，不会在同一 session 内继续挑选或新建第二个 execution。
- connect admission 现在显式区分几类失败：`NO_IDLE_INSTANCE` 表示 task 已无空闲 instance，`NO_READY_NODE` 表示虽然观测到 idle instance 但背后没有可达 ready node，索引/节点查询失败则分别返回独立的 gateway 错误码。
- `SessionStore / TriggerStore` 现在会记录结构化 `failure_class`；例如 session 建立阶段的 `1013 upstream unavailable`、trigger submit 失败、以及 session 关闭原因，都会落到同一套 failure class 语义，而不是只留下裸 message。
- SMS 现在提供最小只读查询面：`/api/v1/tasks/{task_id}/gateway-sessions` 与 `/api/v1/tasks/{task_id}/gateway-triggers` 可以直接返回结构化 session/trigger 快照，并支持按状态、endpoint 或 session_id 做轻量过滤；同时响应现在也会显式返回 `has_more + next_page_token`，避免大结果集在 handler 上限处被静默截断。
- 这些 gateway runtime 列表接口现在还会显式返回 retention 元数据：`retention_limited`、`evicted_before_created_at_ms` 与 `retention_limit`。这样一来，当有界的内存热读模型已经淘汰较老记录时，调用方可以明确看见“这是热视图，不是完整历史”。
- SMS 还提供 `GET /api/v1/tasks/{task_id}/gateway-sessions/{session_id}` 聚合视图，用一次查询同时返回 session 自身快照与其关联 trigger 列表，减少 Console/Admin 侧的二次拼装成本；其中关联 trigger 列表现在也遵循同样的显式游标分页协议和 retention 元数据，而不是悄悄丢掉首页之后的记录。
- 实例 execution 历史列表现在也遵循同样的原则：针对有界 per-instance 热索引的 `ListInstanceExecutions` 会显式返回 `retention_limited`、`evicted_before_started_at_ms` 与 `retention_limit`，让调用方知道“recent executions” 视图是否已经把更老的历史裁掉了。
- 当前 `trigger` 记录已经收敛为“可选绑定 `session_id`”：`source=session` 的 trigger 会显式关联 session，而 `schedule / webhook / system` trigger 不再需要伪造 session 才能入模。
- SMS 现在已经接通最小的显式 `system trigger` 入口：`POST /api/v1/tasks/{task_id}/gateway-triggers/system` 会提交一次 `main`，复用与 session trigger 相同的 idle-instance-first admission、统一失败分类与 trigger 读模型。
- SMS 也已经接通最小的显式 `schedule trigger` 入口：`POST /api/v1/tasks/{task_id}/gateway-triggers/schedule` 复用同一套 detached trigger 提交流程，因此 `system / schedule` 现在都能在没有 session 的情况下进入统一 trigger 模型。
- SMS 现在还接通了最小的显式 `webhook trigger` 入口：`POST /api/v1/tasks/{task_id}/gateway-triggers/webhook` 同样复用这一套 detached trigger 提交流程，因此 `system / schedule / webhook` 都已经能在没有 session 的情况下进入统一 trigger 模型。
- `endpoint_gateway` 的 session 路径也已经直接复用同一个 `submit_gateway_trigger_for_task(...)` 提交入口；`session / system / schedule / webhook` 现在共享同一套 trigger submit 主流程，session 侧不再保留额外的包装提交函数。
- 到这里，Phase B 的第一批 trigger source surface 已经闭环：`session / system / schedule / webhook` 都有了真实入口，并且统一收敛到同一个 trigger submit 主路径。
- Phase 3 的第一刀也已开始落地：显式 detached trigger 入口现在允许通过 JSON body 传入可选 `target_function`，这样 `system / schedule / webhook` 已经不再被硬编码为只能调用默认入口；如果不传，仍保持当前默认入口语义不变。
- 同时，trigger 记录与相关 API/读模型现在开始显式暴露 `call_kind`：默认入口调用记为 `default_entry`，显式非默认函数调用记为 `remote_function`。这让后续继续扩展非 `main` 调用时，不必只从裸 `function_name` 反推语义。
- 当前策略也已明确收紧到代码里：`session` trigger 仍只允许 `default_entry`，显式 `remote_function` 目前只开放给 detached trigger（`system / schedule / webhook`）。这样可以先把 Phase 3 的非主函数能力落在较清晰、无 session 绑定的入口上，避免过早把 session 协议复杂化。
- 另外，`remote_function` 的执行前提语义现在仍然会显式暴露：相关提交响应、读模型与 invoke metadata 会标出 `requires_bootstrapped_instance = true`，表示这类调用逻辑上要求目标实例已经成功完成过一次默认入口/boot。
- 这条 admission 现在已经不再通过 execution history 临时反推，而是直接读取 bounded 的 task active-instance 索引里实例自身的 `bootstrapped` 状态；也就是说，主路径不再依赖可被清理/截断的 history 读模型。
- `Instance / InstanceSummary` 现在显式携带 `bootstrapped` 字段：默认入口成功完成后由实例主状态更新并持续上报，`remote_function` 只依赖这个主状态位做 admission，而不再扫描历史记录。
- 当前这批 `SessionStore / TriggerStore` 仍然保留为内存态 gateway 控制面对象，但已经增加任务级与全局级容量上界，优先淘汰终态记录，避免辅助读模型无限增长并挤压主路径内存。
- 这些上界现在也不再只是模块内写死常量：运行时会从 `gateway_read_model.session_trigger_store` 读取显式容量配置，并在加载配置时自动规范化，保证每个上界至少为 `1`，且全局上界不会小于对应的任务级上界；环境变量覆盖键为 `SMS_GATEWAY_READ_MODEL_MAX_SESSIONS_PER_TASK`、`SMS_GATEWAY_READ_MODEL_MAX_TRIGGERS_PER_TASK`、`SMS_GATEWAY_READ_MODEL_MAX_SESSIONS_TOTAL`、`SMS_GATEWAY_READ_MODEL_MAX_TRIGGERS_TOTAL`。
- 同时，task active-instance 投影不再对活跃实例集合做静默截断；而 task 维度的实例分页扫描也不再依赖固定页数上限，改为持续翻页直到 `next_page_token` 为空，并对“不前进的分页 token”显式报错，避免主路径把部分结果误当成全量结果。
- index projector 现在也不再在投影失败或 live subscription lagged 时静默推进 checkpoint；失败后会保留旧 checkpoint 并重新 replay，避免主路径继续依赖已经出现缺口的派生索引。
- 对更底层的辅助结构也继续做了同样的 bounded hardening：`UnifiedEventBus` 不再为“无人订阅”的 stream 自动常驻 live sender，内存态 `seq` counter cache 也改成有界并可按空闲时间淘汰；这样事件总线仍然以 KV 为权威来源，但不会因为资源 ID 持续扩散而把进程内辅助状态无限做大。
- 默认的 `index_kv` 选择也做了同样的收口：当 SMS 没有显式配置 `index_kv` 时，运行时会优先继承主数据库已支持的持久化 KV backend，并派生独立的 `events_kv` 路径，而不是直接回落到 `memory`；这样 execution/instance 索引的权威记录默认不会继续挤占进程内存。
- 环境变量覆盖也沿着同一方向收紧了：当只设置 `SMS_INDEX_KV_PATH` 时，SMS 现在会优先继承主数据库的持久化 backend；如果主数据库本身仍是 `memory`，则直接拒绝该配置，而不再悄悄构造一个误导性的 `memory + path` index KV 配置。
- 运行时 store 选择现在进一步收紧：显式配置了不受支持的 `index_kv` backend、默认 `index_kv/metadata_kv` 继承到不受支持的数据库 backend、以及 `metadata_kv` 创建失败等路径，都不再静默降级到进程内存；除非运维方明确选择了 `memory`，否则 SMS 会直接 fail fast。
- Task 定义本身现在也沿着同一方向做了硬化：SMS 会把权威 `Task` 快照写入独立的 KV 仓储，并在启动时先把这些快照恢复回 `TaskService`，然后才执行 orphan cleanup 与 stale-running reconciliation。这样一来，task/endpoint 占用关系不会因为 SMS 控制面进程重启就整块丢失。
- Task 的写路径现在也统一遵循同一条 write-through 规则：注册、更新、标记删除、完成删除、注销都会同时更新内存中的 `TaskService` 视图和持久化 task snapshot 仓储；如果 durable write 失败，则会回滚内存修改。这样可以避免 task 主路径出现“内存里看起来成功、持久层仍是旧值”的状态分叉。
- 同样的 repo-first 规则现在也扩展到了控制面读路径：`get_task`、`list_tasks`、`resolve_endpoint` 已经改为读取持久化 task snapshot；stale-running reconciliation、orphan instance cleanup、task mailbox 校验，以及全量 task assignment reconcile 也都不再把内存 cache 当成唯一权威。
- Web Admin 现在也直接接住了这批新读模型：Task Detail 页面新增了 `Gateway sessions` + `Recent triggers` 运行时面板和按 session 聚合的详情检查视图；Instance Detail 页面则会显式提示 `recent executions` 只是一个有界热视图，并把新的 retention 元数据展示出来，而不再暗示这是完整历史。
- SPEAR Console 现在也更一致地遵循 endpoint/session-first 模型：右侧 Inspector 会展示最近的 gateway session、trigger 活动、retention 提示，并提供跳转到 Admin 完整 runtime inspector 的入口；聊天空态里残留的 execution-first 连接文案也已经移除。

### Phase 3：扩展非主函数调用

- 增加 `target_function` 非 `main` 的调用路径。
- 引入 `call_kind = remote_function`。
- 支持跨 spearlet 的非主函数请求，但仍遵守实例 Busy 约束。

### Phase 4：决定是否引入 boot/dispatch 二段式 guest 模型

如果后续发现“每次 Trigger 都重新跑 `main`”已不够用，再进入下一阶段：

- `main` 只负责 boot
- Trigger 改调用 `dispatch_*` 或 `handle_event`

该阶段不应在当前先行强推。

## 九、推荐的当前落地方案

结合当前约束，推荐你现在采用以下规则：

1. 统一 Trigger source：`schedule / session / webhook / system`
2. 每次 Trigger 当前都调用 `main`
3. 每次 Trigger 都生成一个 Run
4. Run 当前继续映射到 execution
5. 调度新 Trigger 时，只选择当前没有进行中 execution 的 instance
6. 所有非 session Trigger 默认 `timeout_ms = 0`
7. session Trigger 的 timeout 绑定为“用户断连后的 grace 时间”
8. Session 连接和 Run 分离
9. 彻底移除 `by execution` 连接入口
10. 预留 `target_function` 与 `call_kind` 扩展字段，为未来非主函数调用做准备
11. 当所有实例 Busy 时，Trigger 直接失败，不在当前阶段自动扩容
12. 未来非主函数调用必须要求目标实例已经成功完成过一次 `main`

当前 Phase A 已经收敛的实现语义：

- SMS `endpoint_gateway` 在握手阶段先检查 task 是否仍有 idle instance；如果全部 busy，则直接失败，不再为新连接复用已有 running execution。
- endpoint gateway 在后续 stream 绑定阶段只会复用当前 gateway session 自己拉起的 upstream execution，不会附着到 task 下其他无关的 running execution。

### 尚未完成的实现任务（2026-12-15）

下面这些项仍然是明确未完成的实现工作，建议直接按 backlog 跟踪：

- `Session / Run` 解耦还没有真正落地。当前 gateway session 仍会较早创建并绑定一个
  upstream execution，而不是先允许一个纯 Session 存在，再由首个业务 Trigger 物化出 Run。
- 仍然没有显式的一等 `RunStore` / `RunRecord` 模型。当前运行时仍以 `execution` 作为
  run 状态的内部载体和查询锚点。
- 完整的 `Session / Run / Trigger` 状态机尚未实现。当前记录结构仍明显比目标模型扁平，
  还没有显式暴露 `DisconnectGrace`、`WaitingForInstance`、`Running`、`Completed` 等状态。
- session disconnect grace 与 session idle timeout 语义尚未实现。当前断连处理仍更接近
  “立即 unregister client + close session”，而不是文档目标中的 grace 管理生命周期。
- 本文讨论的显式内部 API 形态尚未实现。当前还没有独立的一等
  `OpenSession` / `CloseSession` / `SubmitTrigger` / `DispatchFunction` 服务层，
  仍主要复用现有 gateway 与 invoke 路径。
- 对外公共 API 目前仍以 task 作用域的 gateway runtime 读接口为主，而不是本文建议的
  更完整资源模型，例如一等的 `/agent-sessions`、`/runs/{run_id}`、
  `/triggers/{trigger_id}` 等接口形态。

## 十、开放问题

已拍板事项：

- 当前阶段所有 Trigger 统一运行 `main`
- Session 断连 grace 到期后，run 和连接都断掉
- 当所有实例 Busy 时，Trigger 失败；未来再考虑自动扩缩容
- 未来非主函数调用必须要求实例已经完成过一次 `main`

仍待后续讨论的问题：

- `system` source 是否要细分为 `system.lifecycle / system.reconcile / system.recovery`？
- Busy 失败策略未来切到自动扩缩容时，失败与扩容等待的分界条件是什么？

## 结论

当前最稳的演进方向不是把系统继续往 FaaS 方向硬拽，而是：

- 把触发统一建模成 Trigger
- 把连接统一建模成 Session
- 把一次 guest 调用统一建模成 Run
- 把 Instance 保持为长生命周期、默认非可重入的宿主

在这一模型下，当前阶段完全可以保持：

- 所有 Trigger 运行 `main`
- 所有新 Trigger 只分配给空闲实例
- timeout 默认 0，但 Session 类型绑定断连 grace
- `execution` 继续作为内部 Run 载体
- 未来再自然扩展到“同实例执行非主函数”

这样既能兼容现在的实现，又能为下一阶段更成熟的 agent 语义留出清晰演进路径。
