# AI 异步调用与实时会话重构提案

状态：AI 类型命名、worker 归属的实例清理与共享实时预检已实现；未知 realtime transport 现在会 fail closed，不再静默选择 stub；guest 回调 ABI 仍同步。日期：2026-12-15。

英文版：[English](./ai-async-invocation-proposal-en.md)。

## 实施状态

业务能力、交互形态、异步执行与任务调度相互正交。ASR/RTASR/cchat 仍属于 guest host API；
AiEngine 路由并提供异步操作，由宿主运行时决定直接 await 还是调度执行。AiEngine 不自行 spawn。

| 领域 | 已实现边界 |
|---|---|
| Adapter / engine | `AiRequest` / `AiResponse` 表达统一引擎契约，不保留别名，JSON 字段不变；单一异步 `invoke`、异步 `prepare_streaming`；规范错误保留所属 operation |
| Router filter | 异步 oneshot 等待；取消和超时移除 correlation 注册 |
| 任务生命周期 | [HostTaskScope](../src/spearlet/execution/runtime/task_scope.rs) 接收注入的 runtime handle，关闭准入，处理取消/deadline/panic；shutdown 为每个 scope 保留三秒清理宽限期，随后丢弃剩余后台 future 并等待其析构 |
| 单结果存储 | [ResponseState / ResponsePublisher](../src/spearlet/execution/hostcall/response.rs) 为 ASR 和 chat 共用缓存读取、关闭和就绪发布 |
| 普通 chat | [ChatInvocation](../src/spearlet/execution/host_api/cchat_invocation.rs) 持有发送时快照，负责异步 MCP 发现、路由、模型 I/O 与归档；send 返回 pending FD，后台不持有 host |
| Guest 工具编排 | [ToolLoop](../src/spearlet/execution/host_api/cchat_tool_loop.rs) await 模型/MCP/归档；仅在 ABI 外层等待一次，借用的 guest 保留在调用者线程，不启动后台 VM |
| 借用工作 | `HostTaskScope::run_inline` 跟踪非 Send 借用工作及其清理；后台与直接执行共用 `TaskContext` 的取消/deadline/panic 语义 |
| 异步清理 | `TaskContext::run` 取消借用的工作并保留资源所有者；MCP 清理在被跟踪任务内等待，共用两秒预算，取消/超时/panic 后也执行 |
| ASR | [asr.rs](../src/spearlet/execution/host_api/asr.rs) 调度路由与调用；[asr_response.rs](../src/spearlet/execution/host_api/asr_response.rs) 仅编码 guest 结果；已删除 `asr_execution.rs` |
| 实时驱动 | [RealtimeSession](../src/spearlet/execution/ai/realtime/mod.rs) 管理初始化和两个 I/O future，不创建分离子任务；通过窄接口 `RealtimeIo` 桥接现有有界 FD 队列，不复制缓冲 |
| 实时 transport 选择 | 显式 `stub` 仍保留给测试使用；未知 transport 值现在返回配置错误，而不是静默回退到 stub |
| fallback host runtime | 共享的 fallback host I/O runtime 现在通过 `SpearletConfig.host_runtime_worker_threads` 做进程级配置；第一次成功安装的配置生效，若外部 Tokio runtime 已存在则仍优先复用外部 runtime |
| 就绪状态 | 收到 session acknowledgement 后才 Connected，而非 HTTP upgrade 后；运行时与预检通过 `RealtimeSession::connect` 共享准备、连接、配置与确认 |
| 实时发送等待 | 队列/控制/配置通知替代 WebSocket writer 的 5 ms 轮询；client commit 使用受最小间隔和队列容量约束的最早 interval/silence/bytes 触发时间 |
| 资源归属 | execution scope 登记自身 FD，不按 ASR 种类扫描；清理后关闭准入，直到显式开始新执行；聊天历史和实时会话保留实例生命周期 |
| 终止通知 | 现有注册表通知后台任务，替换每任务 100 ms 轮询；同步响应读取仍保留 100 ms 终止检查 |
| WASM | Wasmi 持有执行锁直到宿主清理结束。WasmEdge 在 VM unwind 外保留 host，停止/错误/panic 后等待清理，再确认 Stop；即使回复通道提前关闭，Stop 也等待保留的 worker 退出。两种 worker 均负责重置运行状态 |

CONNECT 现在调度路由与初始化后立即返回。路由或会话失败通过 Error 状态和 epoll 获取；
启动期间重复 CONNECT 不会创建另一条连接。关闭实时 FD 会取消初始化以及读写双方。

宿主构造时确定 runtime：正常执行使用嵌入方 Tokio handle；独立同步嵌入方共享一个 I/O
runtime，不再每任务创建 runtime。任务作用域自身不选择或创建 runtime。

### 默认调用约定

普通 cchat/文件 ASR 共用一条异步执行路径，**默认阻塞读取**：
`send -> response FD -> recv`。显式非阻塞读取使用 `O_NONBLOCK`/`EAGAIN` 与 epoll。
本阶段不改变现有 C/Rust 同步 samples 或 AUTO_TOOL_CALL ABI。
后续 SDK 迁移也应保留默认同步用法；非阻塞 guest 工具编排属于独立接口变更，
不是所有 samples 都必须采用的方式。

### 剩余工作与明确边界

- 仅 AUTO_TOOL_CALL 仍在同步 host 边界等待，现在只对异步循环整体等待一次，
  不再对每次 I/O 分别等待。普通 `cchat_send` 已非阻塞。
  指定 `timeout_ms` 时，预算覆盖整次调用，包括所有工具轮次的模型/MCP/归档。
  有界 MCP 清理最多额外等待两秒。guest 回调签名未改变；
  future deadline 不能强制中断正在执行的同步回调。
- 工具轮次在执行任何工具前检查剩余调用预算。assistant 调用消息及全部工具结果
  在完整轮次结束后一次提交；中断或超预算轮次不留下不完整协议历史。
  已经执行的副作用不会回滚，也不会隐式重试。MCP 输出截断保留合法 UTF-8 边界。
- 普通并发发送各自使用独立的不可变快照和响应 FD；后续写入或关闭 chat session 不改变已接收工作。
  关闭响应 FD 则取消对应工作。MCP 收到响应头后立即保存 session ID，初始化中断时仍可清理。
  远端清理是 best-effort，不承诺停止厂商侧工作。
- 实时会话保持 **instance-scoped**，覆盖下文原提案的 execution-scoped 默认选择。
  Wasmi 每次调用新建 host；WasmEdge 可以跨调用保留会话。
- WebSocket 发送消费者只等待通知或实际 client-commit 截止时间，
  空闲的 manual/server-VAD 会话不再轮询。合成事件 stub 仍保留事件生成循环。
  预检复用完整连接初始化路径，包括 HTTP 准备与非空凭据提取。
  预检保留 15 秒预算、64 KiB 帧/消息限制；运行时保留 20 秒初始化预算。
  预检确认后直接关闭，不发送音频。不引入通用工作流或插件层。
- HostTaskScope 只管理异步工作，不强制中断同步 guest/工具调用，也不取消厂商侧转写任务。
- 取消会丢弃异步 I/O；每个 scope 的三秒清理宽限期结束后，丢弃停滞的后台 runner。
  借用的 inline 工作仍必须在调用线程退出；宽限期不能强制中断同步阻塞代码。
  Stop 在等待 worker 前先发出实例终止信号。
  Wasmi 在每个 fuel 分片检查 execution/instance 终止，包括不再调用 hostcall 的纯计算 guest。
  fuel 默认启用；关闭 fuel 就不再具备这一中断边界。阻塞的同步宿主代码仍不能被强制中断。
  等待方的 Drop 只发信号；worker 等待清理、重置终止/运行状态，然后释放执行排他归属。

### 可跟踪的未完成任务（2026-12-15）

- P4 的 guest/SDK 工具循环迁移仍然是主线剩余项。普通 chat/MCP 的宿主侧异步化已经完成，
  但 `AUTO_TOOL_CALL` 仍在 WASM 边界同步执行 guest 工具回调，尚未切到 guest 驱动循环与新的 SDK 表面。
- runtime websocket 限制仍需与 preflight 对齐。preflight 已经显式启用文档要求的
  64 KiB 帧/消息限制，但运行时 `RealtimeSession` 的正式连接路径还没有传入同样的 websocket 大小限制。
- 协作式中断仍是明确边界。异步 I/O 可以结构化取消，但正在执行的同步 guest 回调或其他同步阻塞宿主代码，
  仍不能在执行中途被强制打断。

### 验证结果

- 默认 Wasmi 与 `--no-default-features --features wasmedge` 的全部库/测试目标均编译通过。
- 上一轮重构验证中，43 项定向集成契约全部通过：普通异步 chat 3、工具循环 4、异步生命周期 7、
  backend 身份 6、响应身份 2、文件 ASR 协议 8、文件 ASR FD 6、
  Qwen HTTP 流程 6、router-filter 协议 1。
- 最新串行全库回归：Wasmi 860 项、WasmEdge 848 项通过，无失败或忽略项。
  此前 task 删除测试失败来自过时的测试前提：没有活跃实例时，eager 删除已移除任务。
  修复保留删除状态保护断言，增加迟到上报检查，不改变业务行为。
  详见[验证报告](task-deletion-validation-zh.md)。
- 本轮新增 9 项契约覆盖正常/停滞清理、共享预检准备与凭据校验、
  确认超时/socket 关闭、真实 guest 的 pending ASR 停止、
  WasmEdge 会话跨两次调用、显式 Stop、直接释放实例，以及 worker 错误/panic 清理。
  生命周期通知仅持有实例弱引用，避免 worker 经实例间接持有自己的请求发送端。
- 既有真实 guest 文件 ASR/工具回调、Wasmi 等待方丢弃/超时、
  通知驱动实时队列、MCP 取消、inline 工具预算/历史、响应缓存和协议身份契约均保留并通过。
- 旧类型名扫描无残留；更新文档的相对链接与 backend/docs/tests/proto 变更范围的空白校验通过。
- Docker 可用，`docker compose -f deploy/docker/compose.local.yaml config --quiet` 通过。
  用户释放磁盘后，可用空间约为 87 GiB。两个隔离 Wasmi 镜像均构建并启动成功，
  RustFS、凭据重启持久化、eager 删除和浏览器模板检查通过。
  部署暴露并修复运行时 hosting 投影丢失；SMS 已重建，
  5 类 backend、真实预检及未修改的同步 chat guest 均验收通过。
  修复通过 Wasmi 860 项、WasmEdge 848 项和控制面集成测试 20 项。
  当前验收边界见[部署记录](ai-deployment-validation-zh.md)，现有服务未受影响。
- 真实文件 ASR 验收通过：OpenAI（`gpt-4o-mini-transcribe`）和 Qwen
  （`qwen-audio-3.0-asr-flash-filetrans`）均经 host API 返回非空最终转写，
  包括 Qwen 临时上传、提交、轮询和结果下载。两项测试均实际执行、未跳过，
  证明真实厂商链路，不代表新 Docker 部署通过。
  真实 chat/realtime 验收也通过、未跳过：OpenAI chat 返回 `pong`，
  OpenAI realtime 返回非空转写，Qwen realtime 返回夹具转写与 `session.finished`。
  共 5 项真实测试全部通过。OpenAI realtime 测试接受非空累计 delta 或完整转写，
  不单独要求最终完成事件。真实测试结果不能替代容器内 guest 验收。

真实验收命令（凭据单独导出，不存入文档）：

```bash
SPEAR_RUN_LIVE_TESTS=1 FILE_ASR_OPENAI_MODEL=gpt-4o-mini-transcribe \
  cargo test --no-default-features --features wasmi --test file_asr_live_tests -- --nocapture
SPEAR_RUN_LIVE_TESTS=1 SPEAR_TEST_CONFIG="$LIVE_CONFIG" \
  cargo test --no-default-features --features wasmi \
  --test openai_live_chat_tests --test openai_realtime_asr_live_tests \
  --test qwen_realtime_asr_live_tests -- --nocapture
```

`LIVE_CONFIG` 是隔离的 TOML 配置，显式配置 `chat_http`、
`rt_asr_openai_ws` 和 `rt_asr_qwen_ws` backend。OpenAI 使用其 `/v1` base URL，
Qwen realtime 使用 DashScope base URL；凭据通过 `env` 条目引用
`OPENAI_API_KEY` 和 `DASHSCOPE_API_KEY`，未修改日常使用的配置。

以下基线与迁移讨论保留原提案记录；与刻意保留的现有行为冲突时，以本实施状态为准。

## 1. 结论

`spawn_asr_execution` 混合了通用任务生命周期、单结果响应发布和 ASR 输出语义，应该拆分，而不是只改一个更通用的名字。

`spawn_rtasr_websocket_tasks` 不应继续作为 `DefaultHostApi` 的大型实现方法。host API 应只负责 guest 参数、FD 操作和调用编排；连接、协议初始化、双向收发与退出应交给独立实时会话驱动。

两条路径共享运行时调度、取消、deadline 和资源归属，但不能合并成一种响应模型：

| 形态 | 当前用途 | 结果语义 |
|---|---|---|
| 单结果调用 | 文件 ASR、普通 chat 请求 | 一个最终结果，缓存后可重复读取 |
| 双向会话 | 实时 ASR | 持续输入、多条可消费事件、背压、连接状态 |
| 多轮编排 | cchat 自动工具调用 | 多次模型调用与工具执行，最后生成结果 |

保持开放的 `provider_name` 和显式 `api_profile`，不引入厂商分支、通用任务平台、协议脚本语言或兼容别名。

## 2. 原始基线依据

以下为本次静态读取的工作区状态，不是测试通过声明。

| 位置 | 实际职责与改进点 |
|---|---|
| 原 `host_api/asr_execution.rs` | 曾同时调度 Future、每 100ms 检查终止、处理超时、拼 JSON、更新 FD 和通知 epoll |
| [ai/mod.rs](../src/spearlet/execution/ai/mod.rs) | `prepare_async` 返回 Future；`invoke_streaming` 实际只路由并返回 plan，没有建立连接 |
| [BackendAdapter](../src/spearlet/execution/ai/backends/mod.rs) | trait 仍有同步 `invoke` 和 `invoke_async`；默认异步错误调用 ASR helper，通用边界混入了 SpeechToText 语义 |
| [router/mod.rs](../src/spearlet/execution/ai/router/mod.rs)、[filter_inflight.rs](../src/spearlet/execution/ai/router/filter_inflight.rs) | `prepare_async` 中的同步路由可能调用外部 filter，并通过 `recv_timeout` 等待；当前 send 并非在所有配置下都不等待网络 |
| [rtasr/websocket.rs](../src/spearlet/execution/host_api/rtasr/websocket.rs) | 直接操作 FD 表，处理准备请求、连接、音频编码、队列、状态、reader/writer 子任务 |
| [rtasr.rs](../src/spearlet/execution/host_api/rtasr.rs) | `CONNECT` 在握手后才标记 `tasks_spawned`，连接过程中缺少单次启动门闩；`close` 设置状态并关闭 FD，没有显式取消 socket 任务 |
| [realtime_preflight.rs](../src/spearlet/ai/realtime_preflight.rs) | 等待 session acknowledgement；运行时却在 WebSocket 握手后、发送初始化事件前就标记 Connected |
| [core.rs](../src/spearlet/execution/host_api/core.rs)、[fd_table.rs](../src/spearlet/execution/hostcall/fd_table.rs) | `finish()` 按 ASR 类型清理，尚非通用的按执行归属清理；FD close 中没有实时 ASR 取消动作 |
| [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)、[shared_host_abi.rs](../src/spearlet/execution/runtime/wasm/shared_host_abi.rs) | host 调用仍同步等待；自动工具调用借用当前 guest runtime，不能直接放进 `'static` 后台任务 |

### 2.1 实时路径的具体生命周期问题

当前 reader/writer 分别 `tokio::spawn`，父任务通过 `select!` 等待其中之一。落选的 `JoinHandle` 被丢弃并不取消对应任务。

writer 把“暂时没有数据”和“FD 已关闭/不存在”都解释成 `None`，随后继续 5ms sleep 循环；reader 则可能继续等待远端消息。它们持有强 `Arc<FdTable>`，所以仅依赖最后一次 FD 表析构不能保证收尾。

这说明“已用了 async”不等于“任务生命周期已受管理”。这是提案优先解决的工程问题，不只是文件位置问题。

### 2.2 工作区基线注意事项

部分 adapter 已出现返回 `InvocationFuture` 的 `invoke`，但 trait/engine 尚未完全对齐；cchat 已引用尚不存在的 `hostcall::response::ResponseState`，并出现尚未注册的 `cchat_capture` 模块引用。`asr_response.rs` 与已注册的 `asr_execution.rs` 还存在重复实现。

这些是已有的重构中间态，本提案不覆盖或修复它们。实施第一步必须核对、吸收已有工作，收敛成可编译基线；不能据此宣称异步统一已经完成。

## 3. 设计原则

采用以下成熟实践，而不是照搬大型框架：

1. 结构化任务生命周期：启动、取消、等待退出必须有明确 owner。丢弃 handle 不是取消。
2. 同步 ABI 与异步 I/O 分离：hostcall 可以同步返回 FD，网络工作在共享 runtime 上异步运行。
3. 单一网络连接 owner：实时 session 负责 socket，不让 host API 和多个 detached task 分散拥有它。
4. 有界队列与显式背压：限制字节数，而不只限制消息条数。
5. 状态先提交、再通知：readiness 是状态的投影，通知不是结果本身。
6. 一个逻辑预算：从提交开始计算绝对 deadline，路由、排队、网络与工具步骤不得各自重新获得完整预算。
7. 先复用已有机制：扩展现有 termination registry 和 FD 表，不另建独立生命周期注册中心。

依据为 Tokio 官方《Graceful Shutdown》和 `tokio::task::JoinHandle` 文档：关闭需要“通知并等待”，JoinHandle drop 会 detach，已启动的 `spawn_blocking` 任务不能靠 abort 中止。本次已核对上述官方文档；具体模块划分是结合此仓库作出的设计选择。

## 4. 推荐职责划分

```text
WASM ABI / DefaultHostApi
  参数、guest memory、FD 分配与状态转换
       |
       +-- 单结果响应桥接 ---- 受管理任务 ---- AiEngine ---- adapter.invoke
       |
       +-- 实时会话 FD 桥接 -- 受管理任务 ---- RealtimeSession
                                                    |
                                              adapter session plan
                                              WebSocket + codec

共享：runtime handle、owner scope、取消与 deadline
不共享：最终结果缓存与实时事件队列的业务语义
```

建议的模块位置如下，名称为目标态，非已实现 API：

| 模块 | 职责 |
|---|---|
| `execution/runtime/task_scope.rs` | 小型 `HostTaskScope`：注入的 Tokio handle、取消信号、任务跟踪与关闭状态 |
| `execution/hostcall/response.rs` | `ResponseState` 与单结果发布：pending/ready/closed、字节与可选 metrics、阻塞唤醒、取消 |
| `execution/host_api/asr_response.rs` | ASR canonical response 到 guest JSON 的转换；不再包含通用任务启动器 |
| `execution/host_api/rtasr.rs` | guest 控制命令、FD 读写、状态查询、连接启动编排 |
| `execution/ai/realtime/session.rs` | 独立会话驱动、连接与退出状态机 |
| `execution/ai/realtime/protocol.rs` | 当前两种实时 profile 共用的音频 append/commit/clear 编码与会话事件识别 |
| `execution/ai/streaming.rs` | 保留 plan 类型；只增加实际需要的确认条件，不发展成工作流 DSL |

先用具体结构体、函数和既有 enum，不为每一层创建 trait。ai 实时模块不依赖 `DefaultHostApi`、guest memory、FD 数字或 epoll。

实时模块提供具体 `SessionHandle` 和共享有界队列/状态。host FD 持有 handle，把其状态映射为 poll mask；驱动通过一个窄的变更通知钩子唤醒 host，钩子仅持有 FD 表弱引用。不得同时保留两套音频/事件缓冲。

## 5. 单结果调用如何统一

### 5.1 收敛 adapter 与 engine

- `BackendAdapter` 最终只保留一个返回 `InvocationFuture` 的 `invoke`，删除同步/异步双入口。
- `streaming_plan` 独立保留，它描述双向会话，不是假装返回一个最终转写结果。
- 不支持某种调用时返回携带 `req.operation` 的 canonical error，不使用 ASR 专属默认错误。
- `AiEngine::invoke` 负责异步路由和一次执行；`prepare_streaming` 负责异步路由与构造会话 plan，替换误导性的 `invoke_streaming` 名称。
- 路由共享校验、默认模型与选择逻辑。一次文件转写/实时会话只选择一次 backend；cchat 多轮调用保留既有 continuation/pinning 策略，不强制所有轮次无条件固定同一个 backend。
- 外部 filter 的 waiter 改用异步 oneshot，取消/超时要删除 correlation，保留现有 fail-open/fail-closed 与选择策略。
- 提交时取得 engine/registry 快照并随任务持有，在后台执行可能等待的路由。这样避免 send 阻塞，也不会在提交后因 registry 热更新重新选择不同版本配置。

`prepare_async` 不再承担“同步执行可能等待的路由、再包装 Future”的职责。不要仅把原阻塞路由搬进 Tokio async 块。

### 5.2 拆解 `spawn_asr_execution`

通用部分变成 `HostTaskScope::spawn` 加单结果响应发布函数；ASR 专属部分仅负责构建请求、序列化 `_backend`/`error` 和文案。

```text
asr_send:
  校验并移交输入 -> 建立 pending response FD
  -> 注册 owner 与后台 Future -> 返回 FD

后台:
  异步路由 -> adapter.invoke -> ASR 响应映射 -> complete_once
```

通用层不认识音频格式、Qwen task_id、chat choices 或 ASR 错误消息。`ResponseState` 存储最终字节和可选 metrics；不同 FdKind 可以复用同一内部结构而不合并公开 API。

必要约束：

- 完成只能发布一次；close 与 complete 竞争时不能复活关闭的 FD。
- pending recv：默认等待，`O_NONBLOCK` 返回 EAGAIN；成功后缓存可重复读取，读不触发重试。
- 完成设置 IN；失败结果设置 IN|ERR；关闭设置 HUP。完成先于 epoll 注册也必须被 level-triggered 检测到。
- 后台不能强持有整个 host/FD 表，不在 `.await` 期间持有普通锁。
- 沿用 FD entry -> response state 的固定锁顺序；不要持结果锁再反向读取 execution scope。
- 调度失败必须回收刚分配的 FD 并返回明确错误；任务 panic 必须由管理层观察，转换为终态，不能永久 pending。
- 暂不做自动重试，特别是上游可能已接受付费请求的情况。

## 6. 实时 ASR 如何改进

### 6.1 不应留在 DefaultHostApi 的内容

把 `spawn_rtasr_websocket_tasks` 的主体变成 `RealtimeSession::run`。host 中可以保留很短的 `start` 调用，但不再保存完整网络循环，也不能只是把同一个 `impl DefaultHostApi` 移到另一个文件。

会话驱动负责连接、发送初始化配置、等待确认、读写循环和连接关闭；adapter 继续负责 URL、鉴权、profile 特有配置。协议编码属于 realtime protocol 模块，不属于通用任务执行器。

### 6.2 单父任务拥有读写 Future

一个受管理的父任务持有 socket，拆分出的 reader/writer 是父任务内部 Future，而不是脱离父任务的两个 spawn。父任务 `select!` 等待读退出、写退出或取消，一方结束就丢弃另一方并结束会话。reader/writer Future 应整体固定并持续 poll，不要在每次事件后重建可能已有部分进度的 send Future。

若确实需要独立 spawn，则必须保存两个 handle，取消另一方并等待退出；当前规模下不优先采用这个更复杂的方案。

- generic FD close 与 `rtasr_close` 走同一取消路径。
- 取消覆盖准备、DNS/connect、配置确认、send/recv 等所有阶段。
- 用显式 Closed/Error 状态区分“无数据”和“已结束”；空队列等待 Notify，autoflush 使用下一个到期点的 timer，去掉 5ms 轮询。
- Notify 必须配合状态重查，避免检查空队列与进入等待之间丢失唤醒。
- 断连必须写入终态，再计算 HUP/ERR，不能仅临时 OR 一个可能被下次 readiness 重算覆盖的标志。

### 6.3 接受确认、协议与背压

- CONNECT 在启动前原子地占用 Connecting 状态，重复 CONNECT 不启动第二个连接。
- Connected 表示初始化配置已获上游认可，不只是 HTTP 101；确认事件类型由 profile plan 描述。
- preflight 与运行时共享连接/初始化/确认函数。preflight 使用独立短时 scope，不发音频，不宣称转写验证。
- 确认前接收到的事件不得静默丢失；把需要暴露的事件放入有界接收队列，确认事件本身按现有 guest 可见契约处理。
- OUT 仍表示本地发送队列有容量，不等于会话已经 Connected；CONNECTING 可有界缓冲，但确认前不能向上游发音频。
- 发送满返回 EAGAIN；第一阶段保留接收溢出时丢最旧事件并累计 `dropped_events` 的现有策略，明确 final 事件也可能被丢弃。若要保障 final，另做显式契约变更。
- 配置 WebSocket 帧/消息上限，使单条超大消息不能绕过队列字节限制。
- 显式 stub 仍可用于测试；未知 transport 返回配置错误，不再静默选择 stub。

当前两个实时 adapter 的 `prepare` 都为空，通用 HttpJsonPlan 模板解释器没有实际生成方。建议在核对全部调用后删除这条未使用的协议分支；未来确实需要临时令牌时，由对应 adapter 明确实现，而非预建通用工作流。guest 提供的 endpoint/secret override 同时核对真实使用者，不能与 backend 凭据解析形成两套隐式优先级；若仅用于测试，改为测试注入。

## 7. 生命周期与运行时边界

### 7.1 归属建议

| 资源 | 推荐 owner | 关闭动作 |
|---|---|---|
| ASR 请求/响应、未来 chat 响应 | 本次 execution | finish 关闭关联 FD，取消 pending 工作 |
| 实时 ASR 会话 | 默认本次 execution | close、finish、termination 都停止会话 |
| ChatSession 历史/配置 | 沿用实例内显式 FD 生命周期 | 显式 close 或实例销毁，不被每次响应完成清理 |
| Tokio runtime | Spearlet/WASM runtime 上层 | 所有 scope 收尾后才关闭 |

实时 ASR 默认 execution-scoped 是本提案明确的行为选择，不是假装保留现状。WasmEdge 目前可能跨函数调用留下实时 FD；若业务确实依赖此能力，应在实施前确认并改为明确的 instance owner，而不是默认复制 ASR 清理规则。暂不增加 guest 可随意切换生命周期的 flag。

### 7.2 小型作用域，而非通用作业平台

扩展 `HostExecutionScope` 登记它拥有的 FD 和受管理任务，替换 `close_asr()` 按类型扫描。注册与关闭状态必须同锁协调，结束中的 scope 拒绝新任务；不必给所有现有 FD 增加泛化 ownership trait。

把 cancellation notification 加入现有 termination registry，保留当前 errno/reason，注册时也检查已存在的 termination；避免每个任务分别 100ms 轮询。保存不可变 execution/instance 标识，不在后台读取下一次调用的可变 scope。

scope drop/guard 只同步发取消和关闭 FD，不在 Drop 中 block_on。异步 runtime 边界等待任务退出；超过有限清理预算时 abort 尚存的 async 任务并观察退出。已完成句柄及时回收，避免随调用数量累积。

生产使用注入的共享 Tokio Handle；无 runtime 的单测显式创建测试 runtime。删除“每次任务缺 runtime 就新建线程/runtime且启动失败无报告”的隐式 fallback。不要因此引入第二个生产 runtime。

WasmEdge 保留每次执行的 guard，改为调用共享 scope 逻辑。Wasmi 虽然每次创建 Store/host，也在执行入口/出口使用相同 scope 语义；不是强行复用名为 WasmEdge 的类型，更不是依赖强引用计数推测是否应清理。

## 8. cchat 的迁移边界

普通 chat、host 侧 MCP 工作可以逐步进入单结果异步执行路径，但需保留日志归档、backend identity、metrics、工具限制和路由 continuation。

guest 自动工具回调不能直接迁移：当前 `host_cchat_send` 的闭包借用 `&mut GuestToolRuntime`，依赖当前 VM 的内存和线程。把整个 `DefaultHostApi` clone 后 spawn 不解决 guest runtime 所有权问题。

推荐目标是 guest/SDK 驱动工具循环：

1. 异步 cchat 返回含 tool_calls 的结果。
2. guest 在自己线程调用本地函数，将 tool 输出写入 session。
3. guest 再次发送，复用已有响应 FD/epoll，不创建第二套后台 VM 回调队列。

这是显式 ABI/SDK 行为变更；移除旧 AUTO_TOOL_CALL/arena 路径时，必须同步迁移 SDK、样例和双引擎测试，保留 max iterations/total calls/output bytes 等预算。可以保留 cchat 同步 guest 编排作为迁移中间态，但不能将其宣称为全链路非阻塞，也不能永久保留两种 adapter 调用方式。

普通 send 不修改共享历史，因此实际实现允许独立快照的并发发送，而未采用原提案的
busy/EALREADY 限制。自动工具编排仍使用同步 guest 边界。
取消响应不删除会话历史，也不隐式重试已经提交的工作。

## 9. 迁移计划

当前进度（下表验收门槛保留完整目标范围）：

- P0/P2：已实现。
- P1：针对协作式 VM/宿主执行已实现，包含实例归属的清理、
  保留 WasmEdge worker 并等待退出，以及后台任务清理宽限期/abort 策略。
  不提供任意同步代码的强制抢占。
- P3：驱动、会话确认、通知驱动队列及预检完整复用初始化均已实现。
- P4：普通 chat/MCP 与 host 侧工具异步编排已实现；guest 驱动循环与 SDK 迁移仍待完成。
- P5：旧执行入口已删除并维护文档；不宣称完成全部部署/live 验收。

| 阶段 | 交付内容 | 验收门槛 |
|---|---|---|
| P0 基线 | 对齐已有重构中间态、确认活跃模块和 RTASR owner | 双引擎编译；不丢弃已有改动；记录真实失败 |
| P1 生命周期 | HostTaskScope、共享 runtime、termination 通知、按 scope 关闭 FD；先修 realtime orphan task | close/terminate/实例销毁后任务数归零；scope 注册关闭竞态可测 |
| P2 单结果 | 统一 adapter async invoke、异步 filter、共享 ResponseState；ASR 首个接入 | send 不等待外部 filter/转写；超时覆盖全过程；错误和缓存契约不变 |
| P3 实时驱动 | 独立 RealtimeSession、共享连接确认、通知驱动队列、协议边界与无效 prepare 清理 | 无重复连接；确认与 preflight 一致；流控及关闭契约通过 |
| P4 Chat | 普通 chat/MCP 异步接入；guest 工具循环与 SDK 明确迁移 | event loop 不被模型等待阻塞；工具预算、历史与归档保持正确 |
| P5 收尾 | 删除旧入口/重复模块，更新双语 API/架构/phase 文档 | 双引擎、SDK、mock 协议、完整回归及明确授权的 live 验证 |

P2 期间尚未迁移的 guest 工具编排，可在同步 WASM 边界等待唯一 async adapter，不在 adapter 内保留同步包装。该桥接是有明确 P4 删除目标的迁移状态，不是兼容产品功能。

## 10. 测试与交付边界

必须覆盖以下行为，而不仅是“返回了正确 JSON”：

- 文件 ASR：send 提前返回、filter 延迟/超时/取消、只选一次 backend、缓存重读不重复付费、close/complete 竞态。
- 响应：完成早于 epoll 注册、EAGAIN/ENOSPC、IN/ERR/HUP、阻塞 reader 关闭唤醒、任务 panic 与调度失败。
- 实时：连接前/握手中/确认中/空闲/发送堵塞时 close；reader 或 writer 任一退出后另一方停止。
- 实时：重复 CONNECT、EOF/Close/Error 终态、autoflush timer、队列背压/溢出、帧大小、preflight/runtime 确认一致。
- 生命周期：WasmEdge 连续执行 A/B 不串任务；Wasmi guest 返回/trap 后没有网络任务残留；实例销毁清理全部 scope。
- Chat：普通请求、多轮 MCP、guest 工具迁移、并发 send 拒绝、取消、metrics/debug capture/backend identity。

以 fake clock、barrier/Notify 和本地 HTTP/WebSocket mock 确认退出，不用长 sleep 或仅观察 FD 关闭来替代任务回收断言。已有测试若更换握手语义，应增加 ACK/rejection 用例，不能删掉其原验证目标。

最初仅交付提案的阶段已成为历史。当前实现和验证记录以前文为准；
部署/live 验收必须单独列出。

## 11. 与现有文档的关系

- [AI runtime 路线图](./ai-runtime-refactor-roadmap-zh.md)：沿用小型 HTTP helper 和协议逻辑独立的原则；本提案补充其后的调用与生命周期治理。
- [Provider 模型设计](./ai-backend-provider-model-design-zh.md)：厂商身份、协议、能力与传输的拆分保持不变。
- [文件 ASR](./api/spear-hostcall/file-asr-zh.md)：实施前仍以现有契约为准；不要把本文目标态当成已发布行为。
- [实时 ASR](./api/spear-hostcall/realtime-asr-epoll-zh.md)：保留 FD/epoll 方向，更新任务管理和连接就绪的具体实现。
- [双引擎设计](./wasm-dual-engine-runtime-design-zh.md)：统一资源语义，不强求 VM/Store 生命周期相同。

实施前只需要确认两项有行为影响的决策：实时 ASR 默认 execution owner，以及 guest 自动工具调用迁移到 guest/SDK。其他部分主要是内部职责与生命周期的收敛。
