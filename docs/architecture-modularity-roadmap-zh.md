# Spear 模块化架构分阶段实施路线

状态：事件机制前置阶段及 P0–P6 已验收。维护入口见[当前模块职责与自动依赖检查](module-owners-zh.md)。P4 保证协作式停机，不保证强制终止不可中断的原生线程。

[English](architecture-modularity-roadmap-en.md) · [目标架构与依据](architecture-modularity-design-zh.md)

## 1. 实施策略

按业务流程直接替换：**明确目标契约 -> 实现最小边界 -> 同批更新调用方与测试 -> 删除旧实现 -> 验证**。不保留兼容门面，不运行双实现，不双读双写，也不编写旧数据迁移器。

每个 PR 解决一个明确职责问题；可以一起调整该用例的类型、接口与数据布局，但不夹带无关重写。所有自有调用方、SDK、前端和样例按配套版本同步更新，不支持旧版本混跑。文档中的目录和组件仅为组织建议，不要求创建全套层次。

**数据策略：** 新版本从隔离的空存储/namespace 启动，不要求读取历史数据或恢复旧浏览器状态；已有的旧数据可留在原环境，不做自动转换、复制或删除。格式不变就直接复用实现，不为“不兼容”刻意换格式。必须验证新版写入后能在新版重启时恢复。

**回退策略：** 只要求能够退回上一份代码和与其匹配的隔离环境，不要求旧程序读取新版写出的数据。格式变更后不能只回退二进制并继续使用新版数据。实际清库、删卷或替换用户环境需另行明确确认，不是本文的自动操作。

**工作量约束：** P0 只准备首个用例需要的事实和测试；P6 随功能批次完成，不建设独立架构治理平台。函数和具体类型够用时不加 trait；简单领域不拆多层；没有实际编排的 Manager 直接删除。阶段可以按改动规模合并，不为阶段编号增加交付手续。

| 阶段 | 主要收益 | 依赖 | 建议拆分 |
| --- | --- | --- | --- |
| P0 基线与契约 | 明确首个用例、保护关键行为 | 无 | 一个轻量准备批次，可与 P1.1 合并 |
| P1 Task 纵向试点 | 证明新边界确实减少耦合 | P0 | 注册、删除、收口各一批 |
| P2 SMS 其余边界 | 整理 Gateway/AI Admin，移除 KV 反向依赖 | P1 的边界模式通过验收 | 按能力拆 3–4 批 |
| P3 执行编排 | 减少大 manager 职责，统一状态修改入口 | P0；建议 P1 后推进 | 状态/收口、实例、调用各一批 |
| P4 生命周期 | 可控启动、失败清理、退出 | 涉及模块的 P1–P3 完成 | 先 owner 与退出；按实际恢复需求补就绪条件 |
| P5 前端模块化 | 中立共享包、易读页面与连接逻辑 | P0；不依赖后端阶段完成 | 共享包、Task 页面、Console 各一批 |
| P6 约束与收敛 | 防止复杂度重新增长 | 从 P0 开始，逐阶段收紧 | 随迁移逐步启用，最后清理 |

PR 数是拆分建议，不是工期承诺。P5 可独立推进；P3 可在 Task 试点稳定后与 P2 分支推进，但共享文件改动必须错开。任何阶段失败都先停在最近可验收边界，不靠连续叠加修补继续前进。

## 2. P0：建立事实基线与保护网

**输入位置**：[SMS service](../src/sms/service.rs)、[Task RPC](../src/sms/task_rpc.rs)、[execution manager](../src/spearlet/execution/manager.rs)、[Makefile](../Makefile)、既有测试及专题契约。

**工作项：**

1. 确认本次获批改动范围，区分工作区已有修改与新改动，不回退或混入无关历史工作。
2. 先记录 Task 注册及相关 Project/Objects 协调的步骤与失败分支，区分业务不变量与可替换的旧实现细节；其他流程在对应阶段核对。
3. 只为本批涉及模块记录职责、依赖、权威状态及任务 owner，不先制作全仓清单或复杂度仪表盘。文件大小只是定位线索。
4. 运行当前功能对应测试，记录命令、feature、环境、失败及原因。已有失败保留为基线，不能标为已通过。
5. 只补关键缺口：失败补偿、重复完成、删除与注册并发、同一实例共享、启动失败不开放服务。优先现有测试夹具，禁止用任意 sleep 固定调度。

**交付：** 首个用例的简短职责说明、目标契约和真实测试基线；必要例外就地记录，不额外建设管理系统。

**退出条件：** 能说清首个 Task 用例的写入顺序、回滚方式和共享锁；测试能识别核心契约被破坏。

**回退：** 本阶段不改业务实现；测试与记录保留。阻塞的环境验收独立列出，不以 Memory 测试替代 RocksDB 验收。

## 3. P1：Task 纵向试点

**目标：** 让 Task RPC 变成协议适配，业务用例可以独立运行，不需要启动整个 SMS。

**位置：** [task_rpc.rs](../src/sms/task_rpc.rs)、[task_domain.rs](../src/sms/tasks/domain.rs)、[task_repository.rs](../src/sms/task_repository.rs)、[task_semantics.rs](../src/sms/task_semantics.rs)、[project_rpc.rs](../src/sms/project_rpc.rs)。逐步形成 `sms/tasks`，不先搬整个 `sms` 目录。

### P1.1 注册用例

**已完成批次：** [注册契约与测试](task-registration-use-case-zh.md)。创建规则、Project 校验、consumer 保护、快照写入及投影补偿由私有 `RegistrationWrites` 负责。`RegisterTask` 随后调用具体的 `TaskPlacement`，与周期对账共享实现。规划器依赖显式协作者，不再接收整个 SMS 服务。注册 RPC 只转换参数、调用用例和映射响应；`service/task_application.rs` 只装配已有句柄。P1.1 在删除批次开始之前已通过定向回归及完整 `make test`。积累历史差异的资源验证仍不完整，见注册专题文档。

- 提取 `RegisterTask` 的输入转换、创建规则和完整业务流程；纯规则不依赖 tonic。
- 将涉及投影、快照、consumer 保护及补偿的完整操作放入 Tasks 应用服务；锁实现、数据模型和执行顺序可简化，但必须证明互斥、提交与补偿正确。
- 构造函数明确接收 Task 所需协作者，不接收整个 `SmsServiceImpl`、runtime 或全仓 repositories 集合。
- RPC 直接调用新用例并映射业务结果；同批更新受影响调用方，删除原实现和旧类型，不保留两条注册逻辑或兼容转发入口。

**验收：** 缺失 Project、非法输入、持久化失败、consumer 失败、MCP 策略及与 Project 删除并发均符合目标业务契约；不用旧响应结构冻结新实现。用 Memory 或必要的故障注入验证用例，并以真实 RocksDB 验证新版写入与重启恢复。

### P1.2 删除与终态流程

**当前实现：** [生命周期契约与测试](task-lifecycle-use-case-zh.md)。具体 `TaskLifecycle` 负责请求、完成和观测更新，在执行收口前校验删除意图，在写锁内读取当前快照。快照持久删除后才释放 consumer；持久清理标记支持向前重试，不复活已删除 Task。Unregister 使用相同活跃实例检查。RPC 中原有修改和补偿 helper 已移除。定向回归与完整 `make test` 已通过，正式报告已发布；资源验证仍未完整覆盖。

- 按删除所需的实际阶段组织 request-delete、complete-delete 与关联清理；接口可调整，但不能因为取消旧协议兼容而省略在途执行和引用保护所需的步骤。
- 重复请求、节点迟到完成、后台 reconciliation 都经过同一规则与收口入口。
- 准确区分“删除中”与“已删除”的合法结果及其出现条件；原因编码可更新，测试同步调整，不能固定某个线程先执行。

**验收：** 重复操作幂等、两种合法执行顺序、失败补偿后仍有引用保护、终态不可被迟到事件回退。

### P1.3 查询与可见性

**实现及定向回归已完成：** TaskRegistry 命名、持久快照 TaskQueries 和领域私有字段已接入。正式报告发布被生产代码/内联测试混合绑定校验阻塞，工程验收结果和资源缺口见[查询边界](task-query-boundaries-zh.md)。以下为本批范围。

- 将 `TaskProjection` 改名为 `TaskRegistry`，`tasks.projection` 改为 `tasks.registry`，实现从 `src/sms/services/task_service.rs` 移到 `src/sms/tasks/registry.rs`。同步更新调用方、测试、注释和当前文档；删除旧 `TaskService` 类型别名和旧模块入口，不保留兼容别名或转发层。协议生成的同名 service 不属于此次类型清理。
- `TaskRegistry` 仅负责 `task_id -> Task` 内存记录、`endpoint -> task_id` 索引及 endpoint 占用检查。它不是事件 projector，也不是带容量限制和淘汰策略的缓存。持久化仍由 `TaskRepository` 负责，删除与观测编排仍由 `TaskLifecycle` 负责。
- 迁移相关查询入口，区分 snapshot 与派生 read model；复用现有查询辅助函数。
- 隐藏 registry 和仓储写入字段；外部通过具体用例或小型查询接口访问，不暴露可绕过规则的 map、锁或写入句柄。直接切换跨模块调用方，不设过渡门面。
- 标注尚未迁移的入口，不强迫本批清理所有 proto 类型或错误类型。

**本批约束与验收：** 不因重命名改变持久化键、数据格式、协议或业务语义，不引入缓存、事件总线或通用状态框架。保留并验证 endpoint 唯一性、启动恢复、注册失败补偿、删除幂等、迟到更新保护及共享状态/锁协调契约；补齐查询与可见性边界的针对性测试。确认源码不再引用旧类型和模块路径，双语文档同步使用新名称；历史说明可明确标注旧称。资源验证缺口单独记录，不因重命名视为解决。

**退出条件：** 注册与删除 RPC 不再直接改 map/持久化或编排补偿；对应规则只有一个实现；更改一条规则无需修改多个入口。

**回退：** 遵守第 1 节的代码与匹配环境回退策略，不要求旧入口读取新数据。不得通过扩大所有字段可见性解决编译问题，也不得用清库掩盖新版持久化缺陷。

## 4. P2：收敛 SMS 业务与适配边界

### P2.1 KV 错误边界

**实现状态：** 已引入存储自有 `KvError`，移除 storage 对 SMS 的反向依赖，并同步应用调用方、故障夹具和配置测试归属。保留原子提交、数据键与编码，不引入管理层或兼容别名。错误分类、完整文案变化及验证结果见 [KV 错误边界契约](kv-error-boundary-zh.md)。SDK/hostcall 不消费 Rust KV trait，协议未变，因此无需签名调整。

从 [storage/kv.rs](../src/storage/kv.rs) 与 [SMS 错误定义](../src/sms/services.rs) 开始，定义只表达存储失败的错误类型，调整 Memory/RocksDB、factory、serialization 等实际调用点；在应用所属边界转换为领域错误，再映射协议。

这只是依赖方向修正，不增加新的存储管理层。不要将所有 `SmsError` 变体搬到 storage。原来的 NotFound、Conflict、非法参数及底层错误 source 语义逐项对照；任何对外响应变化必须单独标记。将 storage 下依赖 SMS 配置的测试迁到 SMS 配置测试。

**验收：** 两类 KV 契约、配置错误、原子批次和分页测试通过；HTTP/gRPC 按新错误契约映射；storage 中不再存在应用依赖。同步修改调用方、SDK 和样例，不保留旧错误类型、旧响应转换器或兼容别名。

### P2.2 Gateway 用例

**实现进展：** 准入、触发提交、单连接绑定已拆入 Gateway 应用模块；HTTP 状态转换、升级与 SSF 帧收发保留在适配器。见[当前实现契约](endpoint-gateway-design-zh.md#1-背景与目标)。这里的断连清理指释放本地会话及 hub，不承诺撤销已提交的远端执行。

**验证结果：** 完整 `make test` 通过：WasmEdge/Wasmi 分别通过 1092/1096 条库测试，两个引擎的集成测试通过，Admin/Console 分别通过 242/52 条。独立定向回归通过 400 条 Rust、130 条前端测试。触发 `bad84ce6-7e6b-46a3-bf46-fe970feaa7bd` 的正式报告因继承的 `task_repository.rs` 同时含生产代码和内联测试而被 `INPUT_UNBOUND` 阻塞，未发布。13 个资源扫描位置中只实测了绑定预留和候选排序两个局部操作，不据此推断整体内存上限。

从 [endpoint_gateway.rs](../src/sms/handlers/endpoint_gateway.rs) 提取准入、trigger 提交、session binding 到 gateway 内的应用模块；保留 HTTP upgrade 和 frame I/O 于 handler。

**验收：** 无可用节点、冷启动等待、执行可见性超时、断连、取消和重复绑定均覆盖；一条连接不能误绑定另一 execution；超时与 frame/stream 上限仍有效。测试通过 client 边界注入可控响应，不必启动整个集群。

### P2.3 AI Admin 与其他领域

[HTTP 适配器](../src/sms/web_admin/ai_backend_admin.rs)分别使用[请求 DTO](../src/sms/web_admin/ai_backend_admin/requests.rs)、[写入映射](../src/sms/web_admin/ai_backend_admin/mapping.rs)和[预检编排](../src/sms/web_admin/ai_backend_admin/preflight.rs)。创建和更新仍通过控制面 RPC，与直接 RPC 调用共用领域校验。预检只提供探测结果，不写存储、不查询凭证。一次请求只为所选节点准备一份本地或远端探测请求；远端探测传递凭证引用，而非解密后的凭证。

目标节点先去除首尾空白、排序、去重；严格抽样最多取三个，按顺序探测。严格模式在首个否定结果处返回，保留该节点及之前的结果；尽力模式保留否定结果并返回警告。节点解析、传输或响应身份不匹配等错误仍终止请求并返回之前的结果。

从 [ai_backend_admin.rs](../src/sms/web_admin/ai_backend_admin.rs) 分开请求 DTO、映射及预检编排，复用现有 AI Backend services。Credentials、MCP、Mailbox 按实际变更频率逐个整理，不要求全做。不要把凭证的快照、加密、Watch 状态硬改成纯 Repository。

**验收：** local/remote 配置映射、预检策略、节点结果聚合、凭证引用及错误映射符合新契约；敏感信息继续脱敏；直接 RPC 不能绕过权威领域规则。不保留旧配置格式解析分支。

**退出条件：** 已迁移 handler 不直接操作领域持久化；BFF 用例和权威领域规则位置明确；KV 依赖单向。

**回退：** 每个适配器迁移可独立回退；错误类型批次应连同转换调用点一起回退，禁止持久保留两个并行错误契约。

## 5. P3：拆解 Spearlet 执行管理器

**位置：** [manager.rs](../src/spearlet/execution/manager.rs)、[manager tests](../src/spearlet/execution/manager/tests.rs) 及现有 runtime、scheduler、materializer、finalize、reporter 模块。

### P3.1 先约束状态写入，再拆文件

[本地执行状态](../src/spearlet/execution/manager/state.rs)负责接纳 execution ID、响应状态转换、实例绑定、分页和过期。记录仍在时重复提交同一 ID 会被拒绝；克隆的 manager 共用自动编号。取消立即可查，但不表示原生代码已经退出。记录须等调用工作线程返回、运行时完成后才能按原 TTL 回收。最后一个成员的解绑和空集合删除在同一实例的映射项内完成。

[异步完成入口](../src/spearlet/execution/manager/completion.rs)在调用运行时之前登记。运行时通知先到时只暂存第一个；`Running` 先返回时则登记上下文。两者齐备才能认领并执行清理、日志封口和结果上报，未知 ID 或重复通知不能再次触发收尾。异步上下文持有并发许可直到本地收尾完成；这不是 SMS 网络投递恰好一次的保证。实例策略、进程关闭和 SDK 不属于这一改动。

`PendingCompletions` 只保存尚未配对的执行：初始为 `Awaiting::Both`；`register_context` 先到则转为 `Awaiting::Event(ctx)`，`record_completion` 先到则转为 `Awaiting::Context(ev)`。后到的一方取走双方并删除表项，再在锁外调用 `finish_async_execution`。见[两种到达顺序](./diagrams/completion-inbox-sequence-zh.svg)。

两种顺序的收尾步骤相同：确定执行终态、关闭流并解除实例绑定、记录实例指标、刷出日志并封口归档、向 SMS 上报终态、清除 WASM 日志缓冲，最后在本地记录最终响应。

[派发入口](../src/spearlet/execution/manager/dispatch.rs)按运行时返回值选择[结果处理路径](../src/spearlet/execution/manager/outcome.rs)：`Err` 在本地收尾并返回原错误；`Running` 移交并发许可并返回运行中响应；其余状态当场结算并返回最终响应。立即返回的响应保留运行时元数据，仅向 SMS 上报时补充耗时与错误信息。

在最终日志 I/O 前，同一条执行记录决定取消与收尾的先后。先取消则保留原因；先进入收尾则迟到的取消不改变结果。运行时日志刷出、追加完成行并尝试封口后，才发起 SMS 终态上报。返回 `Running` 不增加完成计数；正常结束、运行时错误和异步完成分别在取得终态时统计一次。

`Running` 返回值确认运行时已接手，并非执行状态的实时快照；早到的完成可能已可查询。实例从调度器摘除后，异步上下文仍持有原实例以便刷日志和清理执行标记，不会重新注册实例。

**验收：** 成功、失败、取消、runtime fatal、重复完成和 Task 删除的交错执行；资源释放一次、permit 无泄漏、日志归档与收口次序正确、终态不回退。多路径事件只产生目标契约允许的副作用，不凭空承诺网络 exactly-once。

**本批验证：** 定向报告 412 项通过（5 项新增或修改）。完整 `make test` 独立复跑通过：WasmEdge / Wasmi 库测试分别为 1097 / 1101 项，两组集成测试及 Admin 242 项、Console 52 项通过。先前一次全量运行的 RocksDB 资源测试测得 RSS 增长 60,440,576 字节，超过 56 MiB；未调整阈值，波动根因未确定。本批冻结范围的分配扫描无候选，不代表全仓内存已验证。

### P3.2 实例协调

[副本对账](../src/spearlet/execution/manager/replicas.rs)的 `ReplicaController` 持有目标数和按 Task 的锁。只有分配操作更新目标；后台补足在锁内读取当前目标，不会把过期目标写回。重复分配不重建已有副本；仅在缩容时复制实例列表用于选择摘除顺序。直接创建、对账、Task 删除和空闲 Task 移除共用同一把 Task 锁，无需新的实例注册表。

[实例启动](../src/spearlet/execution/manager/instance_start.rs)复用现有物化器、runtime 和 scheduler。接纳后的创建或调整由持锁工作任务执行，调用方不再等待不会中断已开始的登记。原生启动失败或登记被拒绝时，尝试停止并清理句柄，不把失败实例留在 Task、manager 或 scheduler 中。创建时限仍作用于 `runtime.create_instance`，不新增重试策略或远端原子性保证。

[实例摘除入口](../src/spearlet/execution/manager/instance_controller.rs)用于缩容、显式删除、异常退出、健康检查淘汰、空闲回收及管理器关闭。空闲扫描只选候选；摘除时在执行接纳使用的同一把实例锁下复查空闲时长和活跃执行。健康淘汰在原生停止成功但没有回调时补发失败终态。一次停止成功后，并发调用不能再次停止同一实例。停止失败则保留注册并停止接纳新执行，健康检查循环按原始原因重试，迟到的生命周期事件不能重新开放实例。不增加第二套注册表或进程级大锁。

**验收：** 重复分配不超额创建、并发 reconciliation、实例启动失败回收、销毁与执行并发、重复/迟到 lifecycle 事件处理。

**摘除批次验证：** 定向报告 414 项通过，其中加强了两个 manager 测试。完整 `make test` 通过双 Rust 引擎（WasmEdge 1097 项、Wasmi 1101 项库测试及集成测试）、Admin 242 项和 Console 52 项。本批未修改副本目标或启动物化。

**对账与启动批次验证：** 定向报告 416 项全部通过，4 项测试加强了并发容量、旧目标、空快照和注册失败的断言。双引擎 `make test` 通过，包括 WasmEdge 1097 项、Wasmi 1101 项库测试、两组集成测试、Admin 242 项和 Console 52 项。

### P3.3 调用流程与直接入口

**验证：** 已发布的定向报告记录了 419 条通过（新增 2 条、加强 1 条）。全量 `make test` 独立复跑通过：WasmEdge 1099 条、Wasmi 1103 条库测试，以及双引擎集成测试、Admin 242 条、Console 52 条。首次全量运行中，Wasmi 的 RocksDB 驻留 RSS 差值为 60,506,112 字节，超过原有 56 MiB 门槛；未修改门槛，复跑实测 39,059,456 字节。波动原因尚未确定。准入测试验证原始正文缓冲区的移交，不衡量整个进程的分配量。

**实施：** RPC 与本地调用方直接使用可克隆的 [Invocation](../src/spearlet/execution/manager/invocation.rs) 提交请求。RPC 保留 UUID 规范化；本地调用缺省 ID 时使用共享的 `req-N` 序列。准入先登记 pending 记录，再将请求正文移入队列；重复 ID 不入队，发送端发现队列关闭则将记录置为失败。[执行分发](../src/spearlet/execution/manager/dispatch.rs) 在取得许可后重查取消状态，选择已有实例，并向待配对表登记异步上下文。`Running` 表示交接成功，不代表执行完成。manager 仍负责装配工作任务，生命周期所有权与停机留给 P4。本批未改变通信协议或 guest ABI。

提取 `Invocation` 准入及执行步骤，调用方直接使用新入口。manager 若不再承担真实编排就删除；若仍有必要，只保留实际职责，不做旧 API 转发。组件只获得所需协作者；两引擎特有操作留在 adapter，共同语义在共享 Host ABI。

**验收：** sync/async 调用、超时/取消、执行状态查询、双引擎 Host ABI、日志与汇报符合目标契约；若接口或 ABI 改动，同批更新 SDK 和重编译样例，不兼容旧二进制。

**退出条件：** manager 不再实现多个状态机和后台循环细节；状态修改可定位到唯一责任模块；新增实例策略不需要修改归档或 HTTP 代码。

**回退：** 代码、调用方及匹配环境一起回退，不通过兼容层维持两种执行路径。队列容量、调度策略和重试策略没有本批明确需要时不改。

## 6. P4：显式生命周期

**SMS 周期维护：** 构造 `SmsServiceImpl` 只恢复服务，不再启动周期任务。Task 依赖校验复用本次加载的记录，返回前完成校验尝试；派生状态写入失败仍记录告警。SMS 主入口完成 MCP 引导后启动一个不可克隆的 [SmsMaintenance](../src/sms/maintenance.rs)，分别运行控制面清理、副本分配对账与 ProjectFS 回收。只有实际心跳才恢复节点在线状态，不再由第二条扫描循环根据时间推断上线。

正常停机期间不开始新一轮维护，已开始的一轮可完成；主入口在与监听服务共享的五秒期限内等待三个任务退出，超时报错，不视为成功排空。本批未改变传输层的退出顺序，也未实现后台异常的即时进程级监督。

**SMS 维护验证：** 421 条定向用例通过，覆盖清理被锁阻塞时停机必须等待，以及通过 gRPC 验证构造、显式启动、停机后不再清理。全量 `make test` 通过双引擎集成测试、WasmEdge 1100 条及 Wasmi 1104 条库测试、Admin 242 条、Console 52 条。已有 RocksDB 驻留 RSS 增长测试在两个后端都按原 56 MiB 门槛通过。

**Spearlet 执行 worker：** [ExecutionWorkers](../src/spearlet/execution/manager/workers.rs) 由进程显式启动一次；克隆服务不会创建调度、观测或维护任务。停机先拒绝新调用，令尚未取得许可的请求返回取消，再等待已分发的调用与当前维护轮次。摘除原生实例期间继续处理生命周期与异步完成事件；先排空生命周期队列，再排空完成队列。正常退出才表示这些 worker 全部结束。进程为执行任务与监听器共享五秒期限；超时返回错误，不保证阻塞中的原生调用已退出。注册心跳、控制器退出确认与监听器分层排空留给后续批次。

**执行 worker 验证：** 定向报告 424 条通过（6 条新增或加强）。完整 `make test` 通过 WasmEdge 1101 条、Wasmi 1105 条库测试，两套集成测试，以及 Admin 242 条、Console 52 条。RocksDB 驻留 RSS 增量分别为 58,589,184 和 35,651,584 字节，均低于原有的 56 MiB 门槛；前者仅余 128 KiB，不代表历史波动已解决。

**Spearlet 控制器：** 进程消费已装配的控制器组，持有唯一的 [RunningControllers](../src/spearlet/controller.rs)。自动注册开启时，心跳与对账使用同一组任务；配置了 SMS 连接但关闭自动注册时，仍可对账，不发送心跳。任一控制器提前返回或 panic 都触发主进程停机；没有控制器时仅等待外部停机信号。停机先通知全组，等待当前 Task 对账以及本地模型清理，之后才能确认退出。控制器、执行 worker 和监听器共享五秒期限，超时不算排空成功。MCP hostcall 仅读取共享快照，不启动或停止同步。下一批明确外部 HTTP 与内部 gRPC 的停机顺序。

**控制器验证：** 已发布的定向报告 429 条通过，6 条新增或修改。独立全量 `make test` 通过 WasmEdge 1103 条、Wasmi 1107 条库测试，两套集成测试，Admin 242 条、Console 52 条。大小数据集的 RocksDB 驻留 RSS 差值分别为 36,159,488 和 24,887,296 字节，均低于原有 56 MiB 门槛。

**传输监听器：** 两个进程都由 [ProcessListeners](../src/network/listeners.rs) 持有监听任务。正常停机先排空 HTTP Gateway 和已启用的 Web Admin，使在途请求仍可新建内部 RPC；再排空 gRPC，最后才停止 SMS 周期维护或 Spearlet 控制器与执行 worker。各阶段共用一个五秒期限。监听器提前退出会触发进程停机；超时不算排空成功。本批不保证已升级的 WebSocket 会话结束，也不把监听任务已启动当作服务就绪。

**传输验证：** 正式报告记录 432 条定向用例全部通过。三条新增的[传输测试](../tests/transport_drain_tests.rs)分别验证已接纳的 HTTP 请求在排空期间发起新 RPC、Gateway 与 Admin 及 gRPC 共用期限、端口绑定失败后其余监听器仍完成停机。独立 `make test` 通过两套集成测试、WasmEdge 1103 条和 Wasmi 1107 条库测试，以及 Admin 242 条、Console 52 条。RocksDB 驻留 RSS 差值分别为 32,194,560 和 41,254,912 字节，均低于原有的 56 MiB 门槛。

**监听器启动：** SMS 和 Spearlet 先用 [BoundListeners](../src/network/bound_listeners.rs) 绑定 gRPC、HTTP 及启用的 Admin 端口，全部成功后才启动对应的服务循环、周期维护或执行 worker。后续绑定失败时，先前取得的套接字自动释放；不会先处理请求再因另一个端口冲突而停机。服务直接接管原套接字，不重新绑定；网关连接实际分配的 gRPC 端口。绑定完成只说明端口已取得，不等于控制面已就绪。

**启动验证：** 定向报告 435 条全部通过，7 条新增或修改。真实套接字测试覆盖 HTTP 与 Admin 绑定冲突、失败后的立即重试，以及使用预绑定 SMS gRPC 服务的在途请求。独立 `make test` 通过 WasmEdge 1103 条、Wasmi 1107 条库测试、两套集成测试、Admin 242 条和 Console 52 条；两次 RocksDB RSS 增量都低于既有 56 MiB 阈值。

**SMS 必需恢复：** [服务构造器](../src/sms/service.rs)返回 `Result`。打开 KV、初始化凭证和文件存储、恢复持久化 MCP 注册表、Task 归属与登记表，以及恢复文件消费者保护，均须在绑定端口前成功。读不出已有 MCP 记录不能按空注册表继续。失败时保留具体阶段及底层错误，不重置数据库或回退到内存。派生运行态刷新、孤儿实例清理和过期执行对账仍是尽力执行，不作为就绪前提。

**恢复验证：** [子进程测试](../tests/sms_recovery_tests.rs)分别写入损坏的 Task 和 MCP 记录，并故意占用 gRPC 端口。真实 SMS 返回仓储解码错误和退出码 1，而非端口冲突或 panic；重开 RocksDB 后，损坏记录和无关键的原始字节均未改变。另测索引 KV 被锁时，先打开的元数据 KV 会释放。定向报告 438 条通过；独立 `make test` 通过 WasmEdge 1104 条、Wasmi 1108 条库测试、两套集成测试、Admin 242 条和 Console 52 条，两次 RocksDB RSS 检查均通过原有阈值。

**网关就绪：** SMS 和 Spearlet 的 HTTP Gateway 提供 `GET /readyz`。探针复用业务请求的本机 gRPC 通道，调用 `grpc.health.v1.Health/Check`；只有一秒内返回进程级 `SERVING` 才响应 HTTP 200。RPC 失败、超时、非服务状态或探针在排空时被撤销，均响应 503；HTTP 监听器退出后则无法连接。它验证本机 HTTP→gRPC 请求路径，不保证远端 SMS 已注册、模型后端可用或 Web Admin 可达。Helm 的就绪探针使用 `/readyz`，存活探针仍使用原来的 `/health`。

**就绪验证：** [真实网关测试](../tests/gateway_readiness_tests.rs)覆盖两个进程的传输组件：gRPC 已绑定但尚不处理请求时，`/health` 返回 200、`/readyz` 返回 503；开始处理 RPC 后，原网关的 `/readyz` 返回 200。另测非服务状态、恢复与排空中的探针。定向报告 450 条全部通过；独立 `make test` 通过 WasmEdge 1106 条、Wasmi 1110 条库测试、两套集成测试、Admin 242 条和 Console 52 条。Helm lint 及两种 Spearlet 工作负载的探针渲染检查通过。

这是有行为风险的独立阶段，不能仅按“代码搬完、测试编译通过”验收。

1. **结构批次：** 提取 SMS/Spearlet 装配入口，直接按目标依赖排序初始化，删除构造器中的隐式 spawn；复用有用的工厂，不引入 repositories 总容器，也不保留旧启动入口。
2. **所有权批次：** 引入唯一 lifecycle owner，保存任务句柄；可克隆服务只提供访问。给每个进程循环定义取消、退出错误和 join；执行级任务由执行 owner 管理。
3. **关闭批次：** 停止新操作，允许在途请求完成，保留 HTTP/Admin 仍需使用的内部 gRPC；写入达到既有完成边界后停止依赖任务，最后释放存储。未 close 的 ProjectFS 句柄放弃，不提交。
4. **启动与恢复批次：** 明确新版自身的重启恢复条件和就绪信号，不实现旧数据转换；启动失败回收已启动组件。先使用明确初始化完成信号，只有确有事件回放依赖时才增加有限高水位/checkpoint 屏障，不预建恢复框架。

**停机验收矩阵**

| 场景 | 可复验的行为与边界 |
|---|---|
| 正常退出、重复关闭 | [真实进程](../tests/process_shutdown_tests.rs)就绪后接收 SIGTERM，正常退出并释放 HTTP 端口。与 SIGINT 共用一次性停机流程；消费型 owner 无法重复 join。Task 写入的重复排空可立即返回。 |
| 部分启动、必需恢复失败 | [端口绑定失败](../tests/transport_drain_tests.rs)释放已绑定端口；[损坏记录](../tests/sms_recovery_tests.rs)在绑定前返回原始错误，不清库。 |
| 后台任务 panic 或早退 | [SMS 维护任务 panic](../src/sms/maintenance/tests.rs)和 [Spearlet 控制器早退](../src/spearlet/controller/tests.rs)能触发监督流程；仍需等待其余任务。 |
| 在途请求、总期限 | [传输测试](../tests/transport_drain_tests.rs)验证 HTTP 排空期间还能建立内部 RPC；跨监听器只使用一次五秒预算，超时不算成功。 |
| 已接纳的持锁写入 | [TaskMutationTracker](../src/sms/tasks/mutation_tracker.rs)覆盖注册、观测、删除请求和收尾。RPC 取消不取消写入；监听器和维护循环退出后关闭写入准入，再等最后一次提交或补偿。[暂停真实提交的测试](../src/sms/tasks/registration/tests/persistence.rs)同时核对持锁、持久化结果和拒绝迟到任务。 |
| Wasm 阻塞、未发布文件 | [双引擎 guest 用例](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts/execution_cancellation.rs)验证停止实例可取消阻塞的 ASR I/O 并等待 worker；[ProjectFS 用例](../src/sms/project_fs/runtime_tests.rs)验证退出不提交未 close 写入。没有推论任意原生代码都可中断。 |

本批定向 453 条全部通过。独立 `make test` 通过 WasmEdge 1107 条、Wasmi 1111 条库测试、两套集成测试、Admin 242 条和 Console 52 条；原 RocksDB RSS 阈值不变。五秒是应用排空期限，不是操作系统进程退出的硬上限：Tokio runtime 析构仍可能等待不可中断的原生调用。已升级的 WebSocket 会话不属于 HTTP 监听器排空保证。

每个关键循环验证实际退出，不只检查取消标记；记录超时后剩余组件。原生阻塞任务不一定能被 Tokio abort 停止，必要时升级为进程退出策略，但该策略须另行确认。

**退出条件：** owner 清单覆盖所有被迁移任务；readiness 不早于必需恢复与监听器就绪；退出无新增写入、无隐式文件提交；启动失败保留原始数据。

**回退：** 按第 1 节回退匹配的代码和环境；不通过吞掉初始化错误或清空新版数据掩盖恢复失败。没有旧数据迁移保护或升级分支需要维护。

## 7. P5：前端共享与页面模块化

### P5.1 中立共享包

两个应用通过 `file:../packages/web-ui` 和明确的导出使用私有包 [@spear/web-ui](../packages/web-ui/package.json)。各自维护锁文件、React 安装、业务文案和构建，不导入对方的源码。

Vitest 复用各应用的 Vite JSX 与模块解析配置。Tailwind 扫描共享源码，CSS 使用包的公开入口。共享包不依赖应用业务 API。主题只持久化到 `SP_THEME`；其他标签页收到变化后更新显示，不回写。

**验收：** 两个应用独立安装/构建/测试可用；按钮原生事件、键盘焦点、暗色主题、四档字号、语言切换、同源偏好同步和窄屏显示正常。新版偏好可持久化，旧 key 不需要导入或兼容。

**浏览器实测：** 两个生产页面同源打开，用 Tab 聚焦主题按钮并按 Enter 可切换主题。另一页面同步应用暗色、四档字号和中文，刷新后保留偏好；最大字号下两页均未超出 390px 视口的文档宽度。

**P5.1 已验收。** 两端独立安装及生产构建通过。`make test` 全量通过：WasmEdge 1,107、Wasmi 1,111 个库测试，集成测试，以及 Admin 244、Console 53 个测试。两个 Dockerfile 均构建至 `web_builder` 阶段（非完整运行镜像测试）。定向报告 `32767d0d-3f6f-4623-b617-421afed85652` 记录 456 个通过用例，其中 25 个为新增或修改。

### P5.2 Task 页面

[TasksPage](../web-admin/src/features/tasks/TasksPage.tsx) 负责路由、列表查询和当前弹窗；[TaskTable](../web-admin/src/features/tasks/TaskTable.tsx) 直接展示查询结果，不复制服务端状态。[创建弹窗](../web-admin/src/features/tasks/create/CreateTaskDialog.tsx) 每次挂载独占一份[草稿](../web-admin/src/features/tasks/create/useTaskDraft.ts)，复用模板请求转换，只在选定模板后读取 MCP 目录。创建成功会使 tasks 查询族（含概况）失效，触发刷新。

**验收：** Project 选择、模板切换、MCP 默认/显式空选择、提交失败保留草稿、删除确认、分页/筛选和 URL 状态。

**验证：** [页面测试](../web-admin/src/features/tasks/TasksPage.test.tsx) 覆盖重试、模板切换、MCP 显式选择、项目过滤、分页和删除确认。无头 Chrome 在 390px 视口加载生产资源并连接隔离的 HTTP 测试服务：返回 503 时保留草稿，重试请求体相同，成功后关闭弹窗。

**P5.2 已验收。** Admin 生产构建、TypeScript 和改动范围内的 lint 通过。独立 `make test` 通过双 Rust 引擎（1,107/1,111 个库测试）、集成测试、Admin（247）和 Console（53）。定向报告 `1a001952-cce8-409d-993a-095c295292a2`：459 个用例通过，其中 4 个为新增或增强。

### P5.3 Console 连接

[useSpearConnection](../web-console/src/hooks/useSpearConnection.ts) 按会话持有活动客户端，[assistantTurn](../web-console/src/models/assistantTurn.ts) 负责不含 I/O 的消息变换，[streamProtocol](../web-console/src/streamProtocol.ts) 为既有客户端生成 SSF 元数据。已替换的连接不能清除新连接的待回复消息，聊天记录仍只由会话 store 保存。

**验收：** 连接/主动断开/异常断开、切换会话、流式消息归属、迟到分片、关闭弹窗与键盘操作；重构不重挂整个应用。

**验证：** [生命周期测试](../web-console/src/hooks/connectionLifecycle.test.tsx) 覆盖两个会话帧交错、延迟更新、连接替换、发送中途失败与卸载。Chrome 在 390px 视口加载生产资源，验证 Escape 关闭抽屉、打开两个 SSF 流、发送文本、显示回复和记录 1011 关闭原因。测试使用隔离的本机 WebSocket 端点，未连接已部署的 SMS。

**退出条件：** 双应用互不导入源码；shared 不反向依赖应用；页面和 hook 的状态所有权清晰。运行 lint、类型检查、production build 和组件/浏览器回归。

**P5.3 已验收。** 浏览器发送后在回复到达前切到新聊天，新聊天保持空白，回复只出现在原聊天。双端 lint、类型检查及生产构建通过。独立 `make test` 通过 WasmEdge/Wasmi 库测试（1,107/1,111）、集成测试、Admin（247）和 Console（59）。定向报告 `b959ffb6-6801-4c95-8eb8-e8a6ee38d1ee`：468 个用例通过，其中 9 个为新增或修改。

**回退：** shared 包与两个应用的依赖一起回退；页面与连接改动可独立回退。不保证旧版读取新版偏好或会话格式；使用独立测试 profile，不能自动清空用户浏览器数据。

## 8. P6：约束、文档与遗留清理

从 P0 建清单，在每个阶段结束时收紧，不等最后才开始。

- 通过 Rust 可见性保护已迁移模块；增加定向依赖检查，禁止 storage 依赖应用、shared UI 依赖任一 app、已迁移领域规则依赖传输。
- 对既有例外逐条记录所有者/范围/移除阶段。新增违例阻断，历史体积问题提示，不用降低 lint 或跳过测试消除告警。
- 每个迁移模块更新双语入口说明与测试入口；总览区分 Current、Proposed、Historical，旧路线图显式注明被替代关系。
- 在每个功能批次内删除旧入口、重复 mapper、闲置 import 和无调用路径；P6 仅复查遗漏，不将兼容门面留到最后再清理。
- 只有在真实独立复用、编译成本或依赖隔离收益出现后才拆 crate；SDK、协议和 host ABI 的契约边界优先于物理目录统一。

**退出条件：** 已迁移边界无未解释的反向依赖；业务写入入口与任务 owner 可查；文档没有把计划当实现；常见扩展有明确落点。

**验收记录：** [当前模块职责](module-owners-zh.md)列出写入入口、后台任务、传输适配器及对应测试。现有 `make test` 已自动收集 Rust 与前端边界检查。它们检查已迁移模块的直接源码依赖，不展开 Rust 宏，也不证明全仓传递依赖无环。

- `make test NOCAPTURE=1` 通过：启用 RocksDB 的 WasmEdge、Wasmi 库测试分别通过 1107、1111 项，对应集成测试阶段完成。8 MiB 与 64 MiB 数据集之间的驻留内存增量分别为 34.0、30.5 MiB，均低于原有 56 MiB 上限。
- 最终版 Rust 检查另用 `--locked` 在两种引擎加 RocksDB 的配置下复验，各通过 2 项，覆盖内联模块的相对路径和生成的 gRPC 客户端导入。
- Admin 通过 250 项（含 3 项边界测试），Console 通过 60 项（含 1 项边界测试）；两端分别通过 `tsc -b` 和 lint。此批未修改业务协议，也未验证需要外部配置的在线模型服务。

**回退：** 可以撤回不准确的检查规则并修正，不能因此扩大生产依赖例外或删除有效测试。尚未实现的模块不提前加入空目录。

## 9. 测试与正确性闸门

| 改动类型 | 每批最小验证 | 阶段合入验证 |
| --- | --- | --- |
| 纯规则/应用用例 | 规则、失败分支、补偿、幂等、相关适配器契约 | 相关 SMS 或执行集成测试 |
| 存储错误/仓储 | Memory 与真实 RocksDB 契约、错误映射、恢复与分页 | 相关持久化/资源测试 |
| 执行/Host ABI | 正常完成、取消、终态交错、句柄释放 | Wasmi 和 WasmEdge 分别测试 |
| 生命周期 | 部分启动失败、取消/join、排空、关闭超时 | 进程级启动/退出及实际引擎测试 |
| 前端 | 组件、hook、语言/主题/字号、数据请求契约 | 两应用 build/lint，浏览器可访问性与窄屏回归 |

仓库已有的命令入口：

```bash
# Default matrix: both engines and web tests / 默认矩阵：双引擎及前端测试
make test
# Per-engine acceptance / 分引擎验收
make test-wasmi RUN_WEB_TESTS=0
make test-wasmedge RUN_WEB_TESTS=0
# Frontend acceptance / 前端验收
make test-web
make web-admin-build web-console-build
make web-admin-lint web-console-lint
```

`make test` 仅在未设置额外 `FEATURES` 时默认跑双引擎；有 `FEATURES` 时按 Makefile 选择一个 backend。不能以单次成功声称全部 feature 组合通过，也不以 `--all-features` 替代受支持引擎矩阵。

涉及 RustFS 的变更按 [ProjectFS 验证](project-filesystem-validation-zh.md) 和 [存储说明](storage-backend-cleanup-zh.md) 启用 `sms-rustfs` 及真实服务验收。没有相关环境时写明阻塞，不将未运行记成通过；不对用户数据执行清库或删卷。

每个 PR 验证目标接口、序列化往返、新版重启恢复、互斥与提交顺序、权限、资源上限，以及所有受影响调用方的一致性。不增加旧格式读取、跨版本混跑、旧数据迁移或带数据降级测试。测试失效时按原验证目标更新，不删除有效断言或跳过用例；故障调度使用 barrier/通知或受控 fake。覆盖率不能替代并发与恢复契约。

## 10. 首批行动与完成标准

**先完成事件机制收敛，再推进 P0 + P1.1，不一次迁移整仓。**

前置阶段按职责分批：

1. Assignment：已实现[权威状态查询、即时 RPC 提示与独立周期对账](assignment-reconciliation-zh.md)，移除分配事件发布与订阅。
2. Task：已实现[生命周期轮询与完整删除补偿](task-events-subscriber-zh.md)，移除 Spearlet 订阅器和游标。不能把副本为零当作删除完成；未新增配置热替换，SMS 公共 Task 事件发布也已删除。
3. Instance/Execution：已将记录、历史索引和实例视图纳入显式原子提交，移除后台 projector；见[提交契约](instance-execution-index-commits-zh.md)。
4. 清理已实现：确认无生产订阅者后，删除公共 stream、事件发布、协议 DTO 及总线；保留可靠记录与专用 watch，见[公共事件传输退役](event-transport-retirement-zh.md)。

之后 Task 注册试点的三项可审查交付：

1. 写出 Task 注册步骤与失败矩阵，建立相关测试基线。
2. 直接实现注册用例并更新 RPC 及相关调用方；必要时调整模型与持久化布局，删除旧入口，验证提交与并发正确性。
3. 收紧该用例的状态访问，更新模块说明，证明无需完整 SMS 启动也可测试。

每批 PR 简要说明：目标职责与不变量、状态 owner、必要的破坏性变化及同步更新的调用方、实际测试、旧代码清理和运行环境要求。不要求额外兼容性清单或独立 ADR；只有影响范围不清的决策才补专项说明。

如果试点只是把函数搬到新文件，却仍需要整个 `SmsServiceImpl` 或公开所有内部字段，视为**未达到架构目标**，先调整边界再推广。架构改进的完成标志是理解和修改范围收敛，而不是目录树更深。
