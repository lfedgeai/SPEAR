# Spear 模块化架构改进设计

状态：设计取舍记录。前后对比图表达最初的设计方案，不是实时依赖图。已实现的部分以[当前模块职责](module-owners-zh.md)和[路线图](architecture-modularity-roadmap-zh.md)中各阶段的验收记录为准。本文不是全仓缺陷审计，也不是性能测试结论。

[English](architecture-modularity-design-en.md) · [分阶段实施细节](architecture-modularity-roadmap-zh.md)

## 1. 核心结论

**不从“增加存储层”入手，而从“谁负责一件事、谁能修改状态、谁持有运行生命周期”入手。**

建议保持 SMS 与 Spearlet 现有部署边界，在每个进程内部采用模块化单体：按业务能力组织模块，以少量明确的应用服务连接业务流程，以私有实现和有方向的依赖保护边界。共享底层能力，但不共享所有业务状态。

目标不是更多目录、接口或设计模式，而是让开发者能回答：

1. 某项规则只有哪个模块负责？
2. 一个请求经过哪几个步骤，在哪里产生副作用？
3. 某份状态谁写、谁读，失败后如何恢复？
4. 增加一种实现时，修改范围是否局限于相应适配器及装配入口？
5. 一个组件如何启动、如何停止、如何独立测试？

本方案取代先前的 [SMS 依赖组织提案](sms-dependency-lifecycle-design-zh.md) 作为当前架构演进方向。**不要求引入 `StorageResources`、`SmsRepositories` 或统一存储容器。** 沿用清晰的 `metadata_kv` 命名及仍有价值的实现，但不要求保留旧架构或旧数据格式。

**实施前提：不做旧架构、旧接口版本或旧数据兼容。** 受影响的代码、协议调用方、SDK、前端及样例在同一批次同步更新；不保留旧门面、别名、转发层、双读双写、格式迁移器或兼容开关。需要改变 KV key、序列化、路径或浏览器存储格式时，直接采用新方案，不为历史数据增加分支；也不为了“可以不兼容”而无理由改格式。

以新版空数据环境完成首次部署和验收，不要求导入或恢复旧版本数据。**新版自身的持久化、重启恢复、失败补偿、并发正确性与授权仍然必须可靠。** 该前提不是立即删除实际数据的授权；实施时使用隔离的新环境或明确指定的空 namespace，实际删除需单独确认。部署采用配套版本，不承担新旧版本混跑或带数据降级。

### 1.1 架构改进前后对照图

实施顺序调整为先收敛事件机制，再做整体模块化：Assignment 状态对账 → Task 同步与完整删除 → Instance/Execution 索引提交 → 删除无消费者的事件设施。前两批复用即时 RPC 和独立轮询，不引入新的全局事件框架。没有新增 Task 配置热替换；Instance/Execution 已改为[显式原子提交](instance-execution-index-commits-zh.md)，后台 projector 已删除，无消费者的公共事件设施也已删除（见[公共事件传输退役](event-transport-retirement-zh.md)）。下图表达整体目标，不表示全部事件链路已经替换。

![Spear 架构对照：左侧为重构前的结构，右侧为当时提出的目标](diagrams/architecture-modularity-comparison-zh.png)

[打开可缩放 SVG](diagrams/architecture-modularity-comparison-zh.svg) · [打开 PNG](diagrams/architecture-modularity-comparison-zh.png)

图按 SMS、Spearlet、前端三个范围逐行对照，省略进程间网络和非关键模块。实线表示调用、使用或导入关系，不是完整静态依赖图；虚线表示装配与生命周期管理。一个框可以概括多个独立模块，不意味着它们共用一个状态容器或必须增加新类。领域接口的静态依赖方向见第 4 节。

| 对照重点 | 重构前的结构 | 当时的目标 | 实施阶段 |
| --- | --- | --- | --- |
| SMS 用例边界 | RPC 与中央服务同时承担规则、写入和补偿 | 传输只做适配，完整用例拥有编排，领域内部保护状态 | P1、P2 |
| KV 依赖方向 | 通用 KV 依赖 SMS 错误类型 | KV 定义存储错误，应用边界转换 | P2 |
| 执行与生命周期 | manager 集中多个执行职责，构造时启动循环 | 调用、实例、终态分工；独立 owner 管理启动与退出 | P3、P4 |
| 前端共享与页面 | Console 导入 Admin 源码，部分页面职责集中 | 两应用依赖中立共享包，页面按职责拆分 | P5 |

橙色标记重构前发现的耦合，不表示组件必须整体重写；蓝色是保留演进的基础；绿色是当时提出的职责边界。各阶段实际交付了什么、如何验收与回退，见[实施路线](architecture-modularity-roadmap-zh.md)。

## 2. 重构前的观察与证据

以下是结构观察，不代表列出的代码均有运行时错误。行数包含注释及内联测试，仅用于定位阅读成本，不作为拆分依据。

| 观察点 | 当前证据 | 需要解决的问题 |
| --- | --- | --- |
| SMS 中央对象承担多种职责 | [service.rs](../src/sms/service.rs) 约 2,240 行；`new_with_process_shared_state` 打开依赖、恢复状态、启动循环；其他 `impl SmsServiceImpl` 分布于 RPC 文件 | 分文件没有自动形成独立业务边界 |
| Task 业务流程与传输耦合 | [task_rpc.rs](../src/sms/task_rpc.rs) 包含注册默认值、投影修改、快照持久化、消费者保护、补偿和事件发布 | 难以脱离 tonic 入口阅读和验证完整用例 |
| Spearlet 执行编排集中 | [manager.rs](../src/spearlet/execution/manager.rs) 约 2,541 行；包含准入、实例协调、执行收口、归档、统计及多个后台循环 | 一个类型承受过多变化原因，状态修改面过宽 |
| 生命周期和共享句柄混合 | 同一 manager 的 `new` 启动多个任务，`Clone` 不携带关闭 sender；[SMS main](../src/apps/sms/main.rs) 还启动独立清理循环 | “可克隆访问句柄”和“唯一运行所有者”需要明确区分 |
| 网关与 Admin 包含业务编排 | [endpoint_gateway.rs](../src/sms/handlers/endpoint_gateway.rs) 包含准入、节点选择、调用等待、会话绑定与 WebSocket 转发；[ai_backend_admin.rs](../src/sms/web_admin/ai_backend_admin.rs) 同时包含请求模型、映射与跨节点预检 | 不同变化原因混在入口文件；并非所有逻辑都应归入通用 handler |
| 底层依赖方向倒置 | [storage/kv.rs](../src/storage/kv.rs) 导入 `sms::services::error::SmsError` | 通用 KV 的错误契约依赖 SMS；独立复用受限 |
| 前端共享能力归属不清 | [Console i18n](../web-console/src/i18n/index.ts)、[ConsoleButton](../web-console/src/components/ConsoleButton.tsx) 直接导入 `web-admin/src/shared` | 共享能力实际由两个应用消费，目录却归属于一个应用 |
| 页面曾承担多种 UI 职责 | P5.2 前的 Tasks 页面有 901 行，同时包含列表与创建表单 | [TasksPage](../web-admin/src/features/tasks/TasksPage.tsx) 现已将表单和表格展示拆出，见 [P5.2](architecture-modularity-roadmap-zh.md#p52-task-页面) |
| 文档混合历史与现状 | [原架构概述](project-architecture-overview-zh.md) 仍包含 Docker runtime 等历史描述；仓库存在多个专题路线图 | 必须标明当前事实、提案和历史记录，避免按过期架构继续扩展 |

已有可保留的基础：

- [AI Backend](../src/sms/ai_backends/mod.rs) 已有 model、validator、service、repository 分工。
- [ProjectFS](../src/sms/project_fs/mod.rs) 已封装 repository、content、handles、commit；外部使用领域入口。
- [TaskDomainContext](../src/sms/tasks/domain.rs) 已聚合相关协作者，可继续收紧访问，不必推倒重建。
- [共享 Host ABI](../src/spearlet/execution/runtime/wasm/shared_host_abi.rs) 与双引擎适配器已有分离，不应重新实现一套。
- [TaskFilesClient](../src/spearlet/task_files.rs) 已让 MCP 与 Wasm 共用执行身份及文件访问传输。

## 3. 设计原则及取舍

| 原则 | 在本项目中的具体做法 | 避免的过度设计 |
| --- | --- | --- |
| 高内聚、低耦合 | 同一业务能力的规则、用例、存储适配和测试放在一起 | 全仓按 controller/service/repository 大目录横切 |
| 单一职责 | 按变化原因拆分：协议、业务流程、持久化、生命周期 | 按行数拆成多个仍可访问全部字段的 `impl` 文件 |
| 信息隐藏 | 模块只导出业务操作及必要类型；状态默认私有 | 将 `pub(crate)` 当作所有模块间的公共 API |
| 依赖倒置 | 业务规则不依赖 HTTP、tonic 或具体引擎；适配器做转换 | 为每个 struct 新建一个没有用途的 trait |
| 显式依赖 | 构造器接收实际协作者；装配入口负责连接 | `AppContext`、万能 Manager、字符串查找服务 |
| 单一状态权威 | 持久化记录、投影、节点观测分别明确职责 | 为“解耦”复制共享状态或建立双写新路径 |
| 渐进重构 | 一条业务流程一次迁移，入口切换后移除旧逻辑 | 大规模搬目录、改模型、改行为一次完成 |
| 简单优先 | 优先函数、具体类型和标准 Rust 可见性 | 事件框架、通用工作流引擎、插件平台提前引入 |

**模块化单体仅指进程内部组织，不合并 SMS 与 Spearlet，也不拆成更多网络服务。** Rust 主程序先保持现有 crate，待模块边界稳定且有独立复用或构建收益后再评估拆 crate。

**最小设计约束：**

- 简单能力用函数或一个内聚 struct 即可，不为每项 CRUD 创建 command、handler、service、port 四套类型。
- 只有实际存在可替换实现或必要的外部故障测试边界时才引入 trait；具体 Repository 和现有 Memory 后端足够时直接使用。
- 不要求每个领域都有 model/application/policy/repository 全套文件；只按真实职责冲突拆分，不创建空模块。
- 不新增通用生命周期框架、全局事件总线、依赖注入框架或自动数据升级机制；使用现有 Tokio 和显式函数调用。
- 分阶段是为了限制理解与验证范围，不是为了维持旧实现在线；每批完成调用方更新并删除被替代逻辑。

## 4. 目标依赖结构

```text
apps/sms                 apps/spearlet
  | 装配、生命周期         | 装配、生命周期
  v                       v
SMS 传输适配器            Spearlet 传输适配器
  | HTTP / gRPC / WS        | gRPC / HTTP / Host ABI
  v                       v
应用用例                  执行与 AI 应用用例
  |                       |
领域规则、状态所有者、明确的协作者接口
  ^
持久化 / RPC client / 引擎 / 外部 Provider 适配器
  |
storage、协议契约及真正中立的共享类型
```

箭头表示静态依赖方向。适配器实现业务需要的接口；装配入口可以依赖双方并注入实现。简单模块可直接使用具体 Repository，不必为示意图补齐每一层。

### 4.1 边界规则

1. `storage` 不依赖 `sms`、`spearlet`、Axum 或 tonic。KV 定义存储错误；SMS/Spearlet 边界负责转换。存储模块中的应用配置测试迁回配置所属模块。
2. 纯业务规则不接收 `Request`、`Response`、HTTP extractor 或 `GatewayState`。用例接收明确的命令/查询输入，返回业务结果。
3. HTTP/gRPC/Host ABI 负责身份提取、输入解析、协议映射及输出；业务授权和状态变更规则由共享业务入口执行，不能只依赖 UI 校验。
4. 跨业务模块调用对方的窄接口，不修改其内部 map、lock 或 repository；跨模块业务流程由一个明确的应用用例编排。
5. 模块内部先 `mod` 私有，必要时 `pub(super)`，真正跨模块的入口才 `pub(crate)`；不新增通配 re-export。
6. 共享代码不能反向依赖任一应用。共享类型只容纳双方确实需要的契约，不形成 `common` 杂物库。

现有 proto 类型和 `tonic::Status` 渗透不是要求全仓立刻清除的理由。**只在被迁移的业务流程建立边界**，未迁移部分记录为明确例外，禁止继续扩散。

### 4.2 业务能力划分

| 边界 | 负责 | 不负责 |
| --- | --- | --- |
| Projects | 项目身份、树形结构、深度限制、归属协调及删除条件 | 文件内容、Task 执行状态机 |
| Tasks | 注册与变更、删除协议、快照与运行态派生规则 | 引擎执行、HTTP 状态码、文件句柄实现 |
| Objects | 对象内容、元数据、引用保护与安全删除 | ProjectFS 文件树 |
| ProjectFS | 文件树、权限、句柄、close 提交与内容回收 | 全局 Task 生命周期 |
| AI 控制面 | Backend、placement、观测状态、预检用例；Credentials/MCP 保持各自边界 | Spearlet 的实际模型调用循环 |
| Gateway sessions | trigger 准入、调用关联、session/stream 绑定 | Task 权威状态或引擎实例管理 |
| Spearlet execution | 调用、实例、执行终态、收口及汇报 | SMS 的项目管理规则 |
| Spearlet AI / Host API | 规范化请求、工具编排、Provider 与引擎适配 | 在每个 Provider 重写通用编排或权限规则 |

这些是职责边界，不是必须立刻创建的八个服务或八个 crate。

### 4.3 目录演进示意

以下路径为建议，未存在的目录不视为已实现；按实施阶段逐个形成。

```text
src/sms/
  bootstrap.rs             # 进程装配；复用 runtime.rs 中现有工厂
  lifecycle.rs             # 有所有者的进程级后台任务
  tasks/
    mod.rs                 # 少量领域入口
    application.rs         # 注册、变更、删除用例
    policy.rs              # 可独立测试的规则
    repository.rs          # 现有 Task 持久化实现/契约迁入
    rpc.rs                 # tonic 映射；可以后迁移
    tests/
  projects/                # 在实际改动时从 projects.rs 演进
  ai_backends/             # 保留现有结构
  project_fs/              # 保留现有结构
  gateway/                 # 在 gateway.rs 同名子模块下逐步收纳用例

src/spearlet/execution/
  manager.rs               # 仅在有实际编排职责时保留，否则删除
  invocation.rs            # 准入及一次执行流程
  completion.rs            # 执行状态与终态提交
  instance_controller.rs   # 副本协调与实例生命周期
  lifecycle.rs             # 后台循环的启动、停止与等待
  runtime/                 # 保留引擎抽象及适配器
```

使用标准 Rust 模块规则；不新增 `#[path]` 拼接。按职责直接形成目标实现，同批更新调用方并删除旧入口，不增加过渡门面。完成重构的领域不再维护一套平行的 `sms/services` 实现。目录图是可选组织方式，不是待填满的模板。

## 5. 重点业务流程的重构方式

### 5.1 Task：从中央对象方法变成完整用例

首个试点选 Task 注册：

```text
Task RPC -> RegisterTask 输入转换 -> Tasks 应用服务
  -> 创建默认策略与校验
  -> 在统一归属协调范围内验证 Project
  -> 按明确的提交协议更新消费者保护、投影与快照
  -> 失败时补偿，避免暴露半完成状态
  -> 在明确的提交边界发布事件
  -> 业务结果 -> RPC 响应
```

用 [task_rpc.rs](../src/sms/task_rpc.rs) 理解现有不变量，而不是冻结旧步骤。可以简化顺序、类型和数据布局，但必须用失败与并发测试证明新提交协议正确。把整段不变量相关操作作为一个用例重构，而不是搬出几个写操作再让 RPC 拼装。

`TaskDomainContext` 若仍内聚就直接复用，否则替换并更新调用方，不作为兼容容器保留。外部只调用业务方法，不公开获取投影写锁。Project 删除与 Task 注册必须共享同一归属协调；Objects 删除与引用变更必须共享同一引用保护协调。可以改变锁的实现与归属，但不能复制锁或各自开一个 KV 破坏互斥关系。

跨领域依赖若形成循环，应抽取窄的读接口或把编排提升到用例层；**不能把同步不变量改成最终一致事件来掩盖循环依赖**。接口必须保留现有锁作用域或等效的原子检查，避免“先检查后写入”的竞态。

### 5.2 Spearlet：拆分职责，但保持一次收口

将 `TaskExecutionManager` 的职责直接分配给对应组件，并同步更新调用方；不为保留旧公开入口增加转发层：

- `Invocation` 负责输入与准入、运行时选择及启动一次执行。
- `InstanceController` 负责物化、目标副本收敛、实例启动/停止；复用现有 scheduler、materializer。
- 执行状态所有者集中管理 response、inflight、instance/execution 关联和终态提交；completion 编排只通过其操作更新状态。
- `SmsReporter`、`ExecutionArchiveWriter` 保留既有职责，不再造第二套汇报/归档接口。
- 生命周期 owner 负责循环、请求任务及退出，不把运行所有权藏在可克隆 manager 中。

不要给每张 map 再包一个 Manager，也不要让拆出的组件都持有整个 `TaskExecutionManager`。先记录状态转换、permit 释放、日志提交和报告顺序；正常完成、取消、runtime fatal、Task 删除必须进入同一个终态处理协议。

工作队列当前使用 unbounded channel。是否改有界队列属于**独立行为变更**：必须定义超载返回、等待/拒绝策略、取消和 shutdown 排空语义。不能在搬代码时偷偷换队列；更不能简单阻塞 completion 通道导致执行无法释放资源。

### 5.3 Gateway 与 AI Admin：区分 BFF 编排和权威规则

Gateway 的 HTTP upgrade、WebSocket frame I/O 留在适配器；trigger 准入与提交、会话关联形成可测试的应用用例，继续使用现有 SMS gRPC client，不为重构改变部署或网络路径。

AI Admin 的 HTTP body 和 JSON/proto 映射可以先拆到相邻私有模块。跨节点预检是实际编排，不应硬塞进 Repository。先在网关应用模块中提取预检用例；确属所有入口必须强制执行的规则，才下沉到 AI 控制面。禁止为“thin handler”把长函数原样塞进 `utils`。

### 5.4 前端：共享包中立、页面按能力分解

[私有 UI 包](../packages/web-ui/package.json) 负责两个应用共用的基础控件、主题、语言与字号偏好。应用通过明确的导出使用这些能力。

- 采用本地包依赖；保留两个应用现有构建入口和独立部署，不要求同时改造整个 npm workspace。
- React、i18next、react-i18next 为 peer dependency；React DOM 渲染由各应用负责。Vite、Vitest、TypeScript 解析同一个包，Tailwind 扫描包内源码。
- 公共包不包含 Admin 路由、领域 API、查询缓存或应用文案。两个应用注册各自词典；偏好 key 可按新模型调整，不编写旧浏览器数据兼容逻辑。
- `TasksPage` 拆为页面编排、创建对话框、表单状态/纯转换与列表展示。已有 `taskTemplateStrategies` 继续复用。
- 已复用的 ProjectSelect、ObjectPicker 通过稳定 feature 出口提供；不把所有业务组件搬进通用 UI 包。
- Console 的连接传输、会话状态转换与 React hook 分工，保留已有 stream client；避免建立第二份会话状态。

## 6. 状态权威与一致性

| 状态 | 权威与边界 | 新实现必须满足 |
| --- | --- | --- |
| Task snapshot | SMS 持久化 Task 记录 | 投影不能成为第二份独立权威；保留恢复与补偿 |
| Task operational state | 基于依赖校验的派生状态 | 不把 Unknown 与 Blocked 混为一谈 |
| instance/execution 索引 | 基于上报事件的 SMS 读模型；Spearlet 拥有本地执行状态 | 不将 SMS 观测等同实时引擎状态；保留新鲜度与收敛协议 |
| Objects consumer | 引用保护及其共享协调 | 提交失败不能释放仍被使用的对象保护；明确提交与补偿顺序 |
| ProjectFS | 元数据、内容、写句柄各有职责 | close 才提交；未 close 的句柄在终止时放弃，不隐式提交 |
| gateway session/stream | 网关层关联状态 | 不替代 Task/Execution 权威；保留连接绑定规则和容量边界 |

同一数据库不意味着跨所有存储有事务。保留现有批量原子操作和领域恢复策略；本轮不引入通用 Unit of Work、分布式事务、全局 event sourcing 或 outbox。若之后确需提升持久化与事件投递保障，应单独设计，不能宣称结构重构已经获得“恰好一次”。

## 7. 生命周期、类型与可读性

### 7.1 生命周期

装配入口创建明确依赖；可克隆服务句柄只提供业务访问；唯一 owner 管理启动、取消和等待。目标阶段为 `build -> restore -> start -> ready -> drain -> stop`，直接按实际依赖形成启动与关闭顺序，不保留旧构造器的隐式启动行为。`restore` 只负责新版自身重启恢复，不包含旧版本数据转换；不需要恢复的组件不增加空阶段。

依赖现有 Tokio/tokio-util 即可。区分进程级循环、每次执行任务和引擎 worker，各自有 owner，不用一个全局集合接管所有任务。启动失败需要回收已启动资源；关闭先停止新工作，保留在途写入/事件完成所需组件，最后释放存储。超时应报告未退出组件；`abort` 不保证停止原生阻塞调用。

### 7.2 类型与错误

先收敛实际反复误用的边界：Task/Execution/Instance ID、状态枚举、必要的已验证输入、存储错误。没有多处混淆风险的字符串不强制 newtype。输入转换只在有实际边界时进行，不机械复制相同字段的 DTO。持久化编码和自有 wire schema 可随设计调整，同批更新所有受影响调用方，不保留旧格式转换链。

领域错误区分无效输入、冲突、找不到、前置条件失败与基础设施失败；适配层映射 HTTP/gRPC/errno。未知错误保留 source 和操作上下文，不通过字符串匹配决定业务分支。不能把 `SmsError` 改名后整包搬到 `common` 来假装消除依赖。

### 7.3 可读性约束

- 函数名称表达业务动作，顶层用例呈现清晰步骤，纯规则与 I/O 分开。
- 新生产文件约 200–400 行、函数约 40–60 行作为讨论信号，不是 CI 硬上限；排除生成代码、声明表与独立测试，超出时说明内聚理由。
- 不为达标拆散同一状态机；也不接受只拆文件但所有组件仍可修改全部状态。
- 双语注释优先解释不变量、锁顺序、失败补偿和设计原因；不重复描述赋值语句。
- 在迁移领域的模块文档中记录：入口、依赖、状态所有者、生命周期、错误和关键测试。

## 8. 验证架构是否真正变好

验收以可观察变化为准，不以文件数量或抽象数量为准：

1. 已迁移的 Task 用例可不启动 listener 而运行；RPC 不再直接写投影或协调回滚。
2. `storage` 的生产代码及模块归属测试不再反向依赖应用模块。
3. 一个业务不变量只有一个写入口，相关 map/lock 不暴露给无关模块。
4. 每个受改动的后台任务能指出 owner、取消路径、等待方式及失败处理。
5. 新增 Host capability 时，通用语义进入共享层，引擎代码只处理适配差异，并通过双引擎契约测试。
6. Admin 与 Console 不再互相导入源码，共享包没有应用反向依赖。
7. 修改一项规则不需要同时修改多个传输入口的副本；真实扩展任务的修改面在后续 PR 中记录，不人为承诺固定文件数。

依赖约束先用可见性和小范围静态 import 检查；已存在例外带理由和移除阶段，不允许新增例外扩大旧问题。`rg` 检查只能作为快速提示，不能证明完整 Rust 依赖图无环；真正独立性通过后续编译边界或专门依赖检查验证。

## 9. 明确不做的事情

- 不引入统一存储层、万能状态容器、DI 框架或新的数据库/缓存。
- 不重新拆分部署服务，不全仓立即拆 crate，不统一所有 transport。
- 不为了架构形式替换已有的 ProjectFS、AI Backend、Runtime 或共享 Host ABI。
- 不为旧架构、旧数据或旧客户端保留兼容门面、版本分支、双读双写、数据迁移器；允许必要的破坏性调整，但不借机做无关重写。
- 不将“不兼容”解释为削弱权限、泄露凭证、混用 Objects/ProjectFS 空间或自动清理用户数据。
- 不把所有异常都改成 fail-fast，也不把行为修复伪装为纯结构重构。
- 不依赖一次“大扫除”恢复秩序；按[路线图](architecture-modularity-roadmap-zh.md)逐条业务流程落地。

## 10. 相关契约

- [Task 删除验证](task-deletion-validation-zh.md)
- [ProjectFS 设计](project-filesystem-design-zh.md)
- [Objects 安全删除](object-safe-deletion-design-zh.md)
- [类型模型演进](repo-type-model-refactor-roadmap-zh.md)
- [Wasm 双引擎设计](wasm-dual-engine-runtime-design-zh.md)
- [现有存储后端约束](storage-backend-cleanup-zh.md)

这些专题文档提供现有契约或待确认方案，不意味着其所有计划已实现。出现不一致时先以当前源码与测试确认现状，再记录明确决策。
