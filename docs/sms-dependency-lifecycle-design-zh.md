# SMS 依赖组织与生命周期设计

状态：历史提案，已由[模块化架构改进设计](architecture-modularity-design-zh.md)与[分阶段路线图](architecture-modularity-roadmap-zh.md)取代，不再作为当前实施计划。保留正文供历史参考；其中 `StorageResources`、`SmsRepositories` 等组织方式不是新方案的实施要求，也不表示已实现。

[English](sms-dependency-lifecycle-design-en.md)

## 1. 结论与范围

采用 **集中装配入口（Composition Root）+ 显式构造器注入 + 领域内聚 + 进程级生命周期管理**。

不是新增一个包揽所有读写的 StorageManager，也不是给每个类型强制增加接口。底层存储、领域仓储、业务服务和后台任务分别承担明确职责；启动入口连接它们。

本设计解决三个问题：

- `SmsServiceImpl` 构造函数同时创建依赖、恢复数据和启动后台任务，难以独立理解与测试。
- `SmsRuntimeStores` 混合仓储、服务及索引，名称和边界不一致。
- 共享实例和后台任务所有权部分隐含在构造过程及 `Arc` 引用中，缺少完整的退出契约。

不改变：RPC/HTTP 契约、KV key 与序列化格式、Objects/ProjectFS 命名空间、凭证加密格式、RocksDB/Memory 选择及现有缓存预算。不引入 Moka、DI 框架、新数据库、通用事务框架或多 SMS 写者支持。

## 2. 当前实现与依据

| 当前位置 | 实际职责 | 设计含义 |
| --- | --- | --- |
| [runtime.rs](../src/sms/runtime.rs) 的 `SmsRuntimeStores` / `build_runtime_stores` | 打开两类 KV，构造仓储、凭证状态、执行索引和文件服务 | 已有集中装配雏形，应演进而非另建平行路径 |
| [service.rs](../src/sms/service.rs) 的 `new_with_process_shared_state` | 再次提取依赖，构造 Mailbox、Objects、Task context，执行恢复和启动任务 | 应拆分阶段，不以减少局部变量数量为唯一目标 |
| [tasks/domain.rs](../src/sms/tasks/domain.rs) | 聚合 TaskRegistry、仓储与校验器 | 保留现有内聚边界 |
| [admin_credentials.rs](../src/sms/admin_credentials.rs) | 快照持久化、内存状态、加解密、校验及 Watch | 当前是服务/状态对象，不能仅改名为 Repository |
| [main.rs](../src/apps/sms/main.rs) | 创建一个 SMS 服务，向 HTTP/Admin 共享 Objects 依赖，管理监听器 | 当前生产入口已经共享，不应误称每个 listener 都重开数据库 |
| [ProjectFS lifecycle](../src/sms/project_fs/maintenance.rs) | 使用弱引用在内部启动后台任务；索引 projector 已由[原子提交](instance-execution-index-commits-zh.md)替代 | 弱引用避免一种引用持有，但不等于可等待的关闭机制 |

`SmsProcessSharedState` 当前只聚合 assignment、backend registry 和 placement。多次调用完整构造器并传入同一对象，并不意味着其他数据库句柄、文件服务或后台循环也共享。

`Arc::clone()` 不复制数据库或业务数据。当前问题是装配位置和生命周期，而不是这些 clone 本身造成显著内存开销。

## 3. 目标架构

```mermaid
flowchart TD
    Main["SMS main / 进程宿主"] --> Runtime["SmsRuntime / 装配与生命周期所有者"]
    Runtime --> Storage["StorageResources / metadata_kv + index_kv"]
    Storage --> Repos["SmsRepositories / 仅装配期仓储集合"]
    Repos --> Domain["领域服务与 Context"]
    Content["OpenDAL 内容适配器"] --> Domain
    Runtime --> Workers["受管理的后台任务"]
    Workers --> Domain
    Main --> Adapters["gRPC / HTTP / Web Admin"]
    Adapters --> Domain
```

图中箭头表示创建或使用关系，不要求各层运行时相互持有整个集合。HTTP/Admin 继续使用已有 gRPC client；Objects 的进程内共享路径保持不变，不为统一架构增加新的网络跳转。

### 3.1 StorageResources：底层资源

- 装配模块内私有，持有 `metadata_kv`、`index_kv` 两个共享句柄，沿用现有配置校验及缓存预算分配。
- 每个 SMS 应用实例对每个配置的物理数据库只初始化一次；不同逻辑存储路径不能因类型分组而意外合并。
- 负责打开和提供资源，不知道 Task、Credential、Project 等业务语义。
- OpenDAL 内容适配器由 Objects/ProjectFS 的既有工厂按各自配置创建；不得合并两个数据命名空间。
- 不向 handler 暴露原始 KV，不提供 `get_repository(name)` 等动态查找。

### 3.2 SmsRepositories：有类型的装配期集合

收纳 AI Backend、MCP、Mailbox、Task snapshot、Task operational state、Project、Object consumer 等现有仓储句柄。

集合只方便集中构造与连接依赖，不是长期传给所有业务模块的全局容器。装配完成后可以消费该集合；仓储仍由实际使用者通过 `Arc` 持有。

仓储实现继续保留在领域目录内。复用已有 `AiBackendRepository` 等接口；没有替换或测试隔离需求的类型，不强制新增一对 trait/implementation。ProjectFS 内部仓储继续封装在文件服务内，不为列表整齐而暴露出来。

### 3.3 领域服务与 Context

| 领域 | 本轮组织方式 | 不应承担的职责 |
| --- | --- | --- |
| Task | 复用 `TaskDomainContext`，明确其跨领域校验依赖 | 打开数据库、启动全局任务 |
| Objects | 保留 `SharedBlobStore` 与同一 `ObjectConsumerRepository` 的配对装配 | 管理 ProjectFS 文件树 |
| ProjectFS | 一个 `ProjectFileSystem` 协调元数据、内容、句柄及锁 | 管理 Objects 生命周期 |
| AI Backend | 复用现有 Repository / Service 分层 | 直接获取全局 runtime |
| Mailbox | 保留明确的三个构造依赖 | 获取所有 SMS 仓储 |
| Credentials | 暂保留 `AdminCredentialsState` 的服务身份 | 为了命名一致冒充纯仓储 |
| Indexes | 保留记录与索引的原子提交所有权 | 被强行包装成普通 CRUD repository |
| Global settings | 保留现有轻量实现 | 为单一对象增加空壳 Context |

只有多个协作者共享真实不变量、且在多个地方共同传递时才新增领域 Context。禁止按字段数量机械地建立 `XxxManager`。

### 3.4 SmsRuntime 与传输适配层

`SmsRuntime` 是进程宿主持有的生命周期所有者，不是可任意访问的 Service Locator。它负责构建、恢复、启动及停止，通过明确接口交出可克隆的 RPC 服务句柄和网关所需依赖。

`SmsServiceImpl` 可以继续实现现有多个 tonic service trait，第一阶段无需拆成几十个 RPC 类型。其构造器只接收已装配依赖，不打开数据库或隐式启动循环。业务模块不能依赖整个 `SmsRuntime` 或反向引用进程宿主。

初期允许保留 RPC 服务已有字段，逐领域调整访问点。不要为了把顶层字段缩成一个 `runtime` 而隐藏所有依赖。

## 4. 所有权与一致性

| 对象 | 所有权与共享规则 |
| --- | --- |
| KV / OpenDAL 句柄 | 按资源配置创建，使用者共享；不按请求或 listener 重建 |
| Objects consumer 协调器 | BlobStore、Task 引用变更、HTTP/Admin 使用同一个实例及生命周期锁 |
| Project repository / ProjectFS | 所有调用入口共享归属协调与文件句柄；不得只共享 KV 却重建锁 |
| TaskRegistry / execution index | 同一 SMS 应用内共享同一组实例 |
| 凭证状态与 Watch | 单份状态对应单一 revision 序列；不按 listener 复制快照 |
| 后台任务句柄与取消信号 | 仅进程级 owner 管理；RPC 句柄 clone 不会重新启动任务 |

共享数据库不等于共享应用锁；共享容器也不提供跨 KV、跨内容存储的原子事务。继续使用领域内锁和已有原子批次，保持既有锁顺序、内容发布及失败恢复协议。

单 SMS 写者仍是边界。多进程运行需要独立设计租约、fencing 或 CAS；本次不能宣称支持主动多写者。

## 5. 显式启动协议

目标流程为 `build -> restore -> start -> serve`，但分阶段实施，不能把顺序重排伪装成纯结构改动。

1. **Build**：校验配置，打开存储，创建仓储与领域服务。返回带阶段和组件上下文的 `Result`，不以 Memory 降级掩盖失败；不启动常驻任务。既有 bucket 检查、索引初始化等副作用必须显式保留并记录。
2. **Restore**：执行所有对外服务前必需的数据校验和恢复。失败不开放业务流量，不清空数据后重试。
3. **Start**：启动已注册、可取消、可等待的后台任务；listener bind 或任务启动失败时，回收已启动的同一应用资源。
4. **Serve**：只有必需恢复步骤完成、监听器成功绑定后才宣布就绪；克隆服务只克隆句柄。

目标恢复依赖如下：

- ProjectFS 索引初始化和旧状态检查完成，才允许文件访问及 GC。
- 校验 Task 的 Project 归属、恢复 Objects consumer 保护，再开放删除和 Task 变更。
- 恢复 TaskRegistry 和 ProjectFS 文件消费者关系，再启动依赖这些状态的分配或清理。
- 恢复 MCP 记录，再加载配置目录中的 MCP 项，保持当前覆盖顺序。
- 索引状态已直接提交，不再需要回放屏障，见[公共事件传输退役](event-transport-retirement-zh.md)。

索引恢复以权威 KV 打开及必要同步成功为边界，不再依赖事件重放。

### 5.1 失败策略

| 类别 | 目标处理 |
| --- | --- |
| KV 打开、内容初始化、权威 Task/Project 校验、消费者保护恢复失败 | 启动失败，不就绪，保留原始错误原因 |
| 权威索引存储无法打开或同步 | 保持不就绪并返回可诊断错误，不以空索引替代 |
| MCP 恢复、派生状态扫描、孤儿/陈旧执行清理 | 第一阶段保留当前 warn/retry 或后台策略；改变为强制阻塞须单独说明 |
| 运行时周期任务单次业务失败 | 按既有策略记录并下次重试，不自动重建整个 runtime |
| 关键常驻任务意外退出或 panic | 生命周期阶段增加检测，撤销就绪并进入有界关闭，不引入通用自动重启框架 |

不在此次结构重构中把 Task `Unknown` readiness 改为 `Blocked`，也不改变周期任务首次 tick 的时机来规避测试。

## 6. 后台任务与关闭

统一登记：Task operational-state 启动扫描、cleanup loop、assignment reconciliation、ProjectFS maintenance，以及 main 中的节点存活清理。两个节点清理路径是否合并需先核对状态和事件语义，不能直接删掉其中一个。

使用现有 Tokio / tokio-util 能力：取消信号加有所有者的任务句柄集合即可，不新增通用 scheduler。只登记进程级任务，不把每个请求任务都纳入一个全局容器。

目标关闭顺序：

1. 撤销就绪，停止接受新的外部业务请求，并停止周期任务发起新操作。
2. 给在途 HTTP/Admin 请求排空机会；它们仍可能需要 gRPC，因此不能先关闭内部依赖。随后排空直接 gRPC 请求；共享 listener 时通过请求准入区分，而非假设端口天然独立。
3. 保留完成在途写入所需的原子写入组件，等待正在执行的发布步骤到达安全边界。取消信号不应直接丢弃持锁的持久化操作。
4. 请求排空后，放弃剩余未显式 close 的 ProjectFS 写句柄，不将退出当作提交；停止并等待剩余后台任务。
5. 最后释放存储句柄。沿用既有 durability/sync 契约，不宣称 drop 等同物理断电保障。

使用单一总关闭 deadline，第一版复用现有退出超时预算；超时报告未完成组件，执行受控 abort。已经提交到阻塞线程的原生存储调用不能靠 abort 保证停止，必须依赖其既有提交/恢复协议。超时后的未确认结果不得报告成功。

`Drop` 只做取消/abort 兜底，不能承担异步排空；正式路径和集成测试都显式等待 shutdown。结构整理阶段不宣称已解决这些退出问题。

## 7. 模块布局与命名

沿用 Rust 标准模块组织，在现有 runtime 下按职责拆文件：

```text
src/sms/runtime.rs                 小型装配入口、类型与模块声明
src/sms/runtime/storage.rs         KV 配置、打开与 StorageResources
src/sms/runtime/repositories.rs    私有仓储集合与构造
src/sms/runtime/assembly.rs        领域服务连接
src/sms/runtime/recovery.rs        启动恢复与依赖顺序
src/sms/runtime/background.rs      后台任务登记与关闭
src/sms/runtime/cache_budget.rs    保留现有缓存预算实现
src/sms/service.rs                 RPC 服务及薄构造入口
```

这是目标职责分布，不要求第一步就创建所有文件；短小且内聚的代码可以合并。仓储实现不搬进 runtime，领域规则不迁入 assembly。仅需要供独立 binary crate 调用的入口为 `pub`，其余优先私有或 `pub(crate)`。

命名约定：Repository 表示持久化访问，Service 表示业务用例，Context 表示内聚协作者，Runtime 表示运行所有权。保留确有含义的 State/Index 名称，不进行全仓库机械改名。

## 8. 凭证分层的后续边界

本次先把 `AdminCredentialsState` 放对位置。后续若拆分：

- `CredentialRepository` 只保存加密记录和 revision，不提供默认返回明文的通用列表。
- `CredentialService` 承担加解密、校验、引用保护和 Watch。
- 初期保留现有单 key 快照格式；按记录存储或消除全量常驻内存是另一项数据模型决策。
- 写入失败不得让内存状态或 Watch revision 宣称持久化成功；删除引用检查需与引用写入协调。
- HTTP/RPC 数据视图不因分层而增加 secret 暴露，日志不能打印明文、密钥或带认证信息的配置。

这些是后续验收约束，不表示当前实现已经全部满足，也不应为本次装配整理顺带重写凭证协议。

## 9. 渐进实施与验收

| 阶段 | 改动 | 完成条件 |
| --- | --- | --- |
| A：装配整理 | 提取资源/仓储装配、恢复函数，减少逐字段临时 clone；替换混合的 `SmsRuntimeStores` | 现有构造入口可委托新路径；启动顺序、错误策略、数据格式不变；共享实例回归通过 |
| B：运行所有权 | main 持有单一 runtime owner，构造不隐式启动任务；登记 cancel/join 与失败清理 | 多 adapter 不重复建库/启动循环；启动失败及正常关闭不遗留任务 |
| C：启动就绪 | 明确恢复依赖、索引就绪和准入；落实分阶段排空 | 索引恢复、恢复失败、请求排空测试可确定性验证；记录全部行为差异 |
| D：按需领域整理 | 单独评估凭证分层及其内存/持久化模型 | 独立设计与测试，不作为 A-C 的前置依赖 |

迁移期间旧构造函数只能委托唯一装配实现，不能保留两套 build 逻辑。测试不能通过全局 registry 偷存 owner；需使用显式持有 runtime 的 fixture。调用方迁完后删除无用桥接和已被覆盖的 `SmsProcessSharedState`，保留原有共享状态测试意图。

验收矩阵：

| 场景 | 必须验证 |
| --- | --- |
| 实例共享 | `Arc::ptr_eq` 核对仓储、consumer 协调器、ProjectFS 和索引；跨入口读写行为也一致 |
| 测试隔离 | 每个 fixture 独立 Memory KV 和临时内容目录；两套 runtime 不共享状态 |
| 持久化恢复 | 临时 RocksDB 关闭后重开，记录和引用保护保留，数据路径/key 不变 |
| Objects 删除 | 引用变更与删除的并发保护仍有效，不能只比较最终计数 |
| ProjectFS | close 提交、未 close 放弃、owner 清理、Project 隔离与 GC 契约保持 |
| 启动屏障 | 用通知/屏障暂停恢复，验证未就绪前不接收业务；禁止靠 sleep 推测完成 |
| 启动失败 | 在存储、恢复、监听器绑定阶段注入失败，已启动任务均退出，数据不被清空 |
| 退出与 clone | clone 不启动任务；取消后 join 完成；在途写入与依赖请求按顺序排空 |
| 回归范围 | 运行默认双引擎 `make test`；显式启用 `sms-rustfs` 编译路径，并独立执行真实 RustFS 测试 |

Docker 不可用、未显式执行 ignored 测试或未启用 live 开关，必须报告未验证，不能当作实际 E2E 通过。保留所有有效断言，不以缩小测试范围或屏蔽 warning 求绿。

## 10. 取舍与相关设计

- 选择显式装配而非 DI 框架：依赖编译期可见，容易导航，没有运行期类型查找。
- 选择装配期集合而非万能存储门面：统一创建，不抹平各领域契约。
- 选择已有领域边界而非每个仓储包装 Service：避免无业务意义的转发层。
- 选择有 owner 的后台任务而非散落 spawn：增加少量生命周期代码，换取可验证的退出与测试隔离。
- 不因减少 `service.rs` 行数而掩盖复杂度；衡量标准是依赖清晰、共享正确、错误可诊断、恢复与退出可测试。

相关依据：[metadata 与缓存](metadata-storage-cache-design-zh.md)、[Objects 存储](objects-storage-zh.md)、[内容存储](content-storage-zh.md)、[ProjectFS API](project-filesystem-api-zh.md)、[凭证控制面](credential-control-plane-design-zh.md)、[模块布局](rust-module-layout-zh.md)。
