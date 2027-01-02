# 全仓结构与可维护性审查

日期：2027-01-02。对象：HEAD `3b433c366ee6ae729816381c478a01bde8b1e722` 加当前工作区，包含未跟踪源码。

[English](code-review-2027-01-02-en.md) | [五项重点缺陷 HTML](code-review-findings-2027-01-02-zh.html) | [缺陷 Markdown](code-review-findings-2027-01-02-zh.md)

[ProjectFS 分层改进待办](#project-fs-layering) | [具体实施计划](project-filesystem-refactor-plan-zh.md) | [生产与测试边界](#test-code-boundaries) | [覆盖率治理](#coverage-plan)

## 1. 先处理行为问题

以下五项是正式优先清单，均为 P1、静态置信度 10/10，没有确认 P0。置信度表示调用链证据充分，不表示已经运行复现。存量表示相对上述 HEAD 已存在；新增表示当前工作区改动引入，不是本次审查产生。

| 问题与位置 | 具体影响 | 建议及验收 |
| --- | --- | --- |
| 存量：[Kubernetes execute](../src/spearlet/execution/runtime/kubernetes.rs#L588-L602) 吞掉内层错误 | `timeout` 返回 `Ok(Err(error))` 时仍被 `Ok(_)` 当作完成；上层继续收到 Completed | 分别处理 `Ok(Ok(()))`、`Ok(Err(...))`、超时；测试 apply 成功但 get 失败时绝不返回 Completed |
| 新增：[TaskFilesClient::abort](../src/spearlet/task_files.rs#L203-L217) 提前删除写身份 | 首次 AbortWrite 未到服务端就失败，同句柄重试退化为只处理读句柄的 Abort，并假成功 | 保留有界且绑定可信归属的待取消身份；测试两次都调用 AbortWrite，最终 ABORTED 且不发布 |
| 存量：[Makefile test-ui](../Makefile#L333-L343) 清理无所有权进程 | 启动测试前按 8080/8081 端口直接 kill，可能终止开发者已有服务 | 只清理本次保存的 PID/Child；占用即失败或使用动态端口；验证外部服务不收信号 |
| 存量：[Kubernetes manifest](../src/spearlet/execution/runtime/kubernetes.rs#L324-L343) 环境变量缩进错误 | 普通非空环境变量就会生成非法 YAML；现有空 map、子串断言未覆盖 | 用结构化值序列化，验证 `containers[0].env`、headers、引号和换行 |
| 新增：[ProjectFsBrowser pending](../web-admin/src/features/projects/ProjectFsBrowser.tsx#L94-L100) 无法退出 | commit 丢响应后，服务端遗忘会话；Retry/Cancel 都 404，页面一直禁止刷新、导航和修改 | 区分临时失败、已知终态、已遗忘结果；允许明确确认后退出未知状态并刷新，不把 404 当成功、不重放 append |

第五项不是“所有写入五分钟后失效”：终态结果默认保留 300 秒；活动会话须先过期，再进入结果保留期。单句柄 abort 的 owner cleanup/远端过期只是兜底，不证明本次取消成功。

## 2. 结论与范围

**结论：架构主方向合理，但跨模块契约的可读性落后于实现复杂度。应做局部、行为受测试保护的整理，不需要推倒重来。**

| 维度 | 判断 | 最值得改进的部分 |
| --- | --- | --- |
| 模块化 | ProjectFS 已分离控制/内容与底层存储，但用例编排、状态规则和协作机制仍混杂；全仓成熟度不一致 | 优先收敛 ProjectFS 职责边界，另治理大型装配模块、后端 binding、前端异步状态；见[第 12 节](#project-fs-layering) |
| 代码位置 | 多数符合职责；有迁移后的历史错位 | `commit.rs` 已不做写提交；gateway 反向依赖 handlers；测试物理位置与注册模块不一致 |
| 命名 | 领域动词大多合理；资源类型和控制参数偏泛 | `Owner/Write/State/Admission`、两个 coordination 文件、位置型 guards 和布尔控制参数 |
| 清晰度 | 关键并发实现有双语解释；读者仍需跨文件拼契约 | 谁持有资源、何时释放、失败能否重试、未知结果如何收敛 |
| 注释 | 不能笼统说“没有注释”，也不能说“已足够” | 关键边界缺函数级 rustdoc；SDK 方法和共享夹具尤其明显 |
| 最佳实践 | 控制/内容分离、稳定 ID、显式状态、资源所有权、错误分类值得保留 | 异步错误不能假成功；取消不能丢身份；清理须有所有权；测试须区分前置失败与通过 |
| 测试与文档 | 已有实质故障注入、真实场景和边界测试 | feature 矩阵、SDK wrapper 执行、诊断留存，以及当前契约与历史记录分离 |

盘点 1,426 个源码、配置和文档文件，共 289,486 行；这不是逐行读完的声明。六组阅读清单去重后，实质阅读涉及 370 个文件，包含局部章节。ProjectFS/storage 分组 92 个文件、Spearlet 文件/Wasm 分组 36 个文件按完整当前文件深读；其他后端、前端、测试、部署与文档为重点抽样。

排除生成 bundle、依赖、锁文件、运行数据和日志。多数 AI adapters、ASR、通信内部、调度策略、管理页面及历史中文文档没有逐行覆盖，因此不能宣称全仓无其他缺陷。

本轮未运行 Cargo、Docker、Kubernetes、浏览器或全量测试。只完成所列 Shell 脚本的 `bash -n`、候选 JSON/行号检查，以及同缩进 YAML 最小片段解析。历史测试通过数字不算本轮验证结果。未修改源码、测试、依赖和配置，未提交；仅新增本组审查交付文档。

## 3. 应保留的架构

```text
Wasm / MCP -> Spearlet TaskFilesClient -> 共享 ProjectFilesRuntime
                                      -> 本地 Buffer -> 直接 PUT 对象存储
                                      -> SMS 写控制 API
Web Admin -> 管理控制 API + 独立签名 PUT

SMS ProjectFileSystem
  -> 授权 / Task lease / 领域锁计划 / 会话编排
  -> ProjectFsRepository
       -> 布局 / 索引 / WriteBatch / 持久化恢复屏障
       -> RocksDB
```

- 控制面和文件字节分离，避免恢复 SMS 字节中转链路。
- stable node ID、`revision` 与 `content_revision` 分离，改名不等于内容变化。
- 乐观发现锁集合、全序获取、持锁重读；不要退回 Project 全局写锁。
- 正常 publication 共享准入，Unknown 后排他恢复；不要把屏障当作通用事务或业务锁。
- 冻结后复用同一 write ID/spec/bytes，close 明确发布；Drop、abort、维护不自动发布。
- 原子保存节点、引用、写结果并释放 pins；永久 tombstone 继续隔离 late PUT。
- native/image 共用真实 Wasm/RPC 业务场景；资源夹具只管理自身 Child、容器 ID 或 Compose 项目。
- `storage` 独立错误类型、共享 UI 不依赖业务、现有 AST 架构边界测试继续保留。

这些保证当前依赖单 SMS 元数据权威；多 Spearlet 并发不等于支持多个 SMS 共同修改同一 RocksDB。

## 4. 命名与代码位置

先做内部机械整理，避免同时改变算法、协议或生命周期。下列均为建议，尚未实施。

| 当前位置/名称 | 建议 | 原因 |
| --- | --- | --- |
| `src/sms/project_fs/commit.rs` | 优先并入读模块；确需独立时命名 `read_close.rs` | 当前只含 `close_read/finish`；写提交已经在 `session_commit.rs`，不要仅为两方法保留误导性文件 |
| `src/sms/project_fs/coordinator.rs` | `domain_locks.rs` | 存放资源键、锁注册和守卫，不是业务编排 |
| `src/sms/project_fs/coordination.rs` | `lock_plan.rs` | 负责路径发现、锁集合规划与重验证 |
| `task_files/runtime.rs::Owner` | `ExecutionFileOwner` | 是 execution 的资源生命周期所有者，不是文件权限所有者 |
| `Write / State / Admission` | `LocalWriteSession / LocalWriteState / WriteAdmission` | 区分本地缓冲会话、远端持久会话和准入名额 |
| `execution / admit / projects` | `get_or_create_execution_owner / try_admit_write / cleanup_projects` | 准确表达副作用、非阻塞准入与待清理集合 |
| `PublicationGuards` 三元组 | 具名字段 `membership / mutations / task_access` | 让 guard 角色和移交所有权直接可见；仍需审查析构顺序 |
| `Operation::Session(id, bool)` | 具名 quota 参数或小枚举 | bool 实际控制 WriteQuota，不是泛指“可写” |
| `resolvePending(abort: boolean)` | `retryPendingWrite / cancelPendingWrite` | 两种用户意图与结果处理更清晰 |
| `tests/testcontainers_e2e.rs` | `mounted_binary_e2e.rs` | 当前通过 Docker CLI 挂载二进制，名称应符合实际执行方式 |
| `generate_job_manifest` | `build_job_spec`，位于 `kubernetes/job_spec.rs` | 构建结构化 Job，而不是拼接 YAML 文本 |

不必重命名 `move_node`、`close_read`、`expire_writes`、`PublicationBarrier` 等已有准确领域术语；应补契约和术语表。`max_write_buffer_bytes` 可澄清为上传文件上限，但先区分 SMS 上传限制、Spearlet 总预算和 Wasm 单次传输限制。

遵循“不兼容旧版本”的既定要求：公开配置或协议真要更名，应明确一次性切换并更新文档、调用方和测试，不增加兼容别名、旧入口或双链路。内部整理不要顺带扩展成公共 API 重设计。

## 5. 模块与函数组织

| 区域 | 最小整理 | 保留边界与验证 |
| --- | --- | --- |
| [ProjectFileSystem](../src/sms/project_fs/service.rs) | 提取有限依赖的锁规划、纯会话状态规则；读/目录/写/维护按用例归组，详见[第 12 节](#project-fs-layering) | 保留统一入口、共享仓储与协调器；不是继续拆散 `impl` 或创建持有整个门面的包装 Service |
| [SMS service](../src/sms/service.rs) | 对象图留在 service 门面；按现有 proto 服务拆 RPC；MCP 文件导入移到 bootstrap 职责 | 保持 RPC -> 用例 -> 仓储；不新增 DI/Service 框架 |
| [gateway/handlers](../src/sms/handlers/stream.rs) | upstream resolver 归 `gateway/upstream.rs`，handler 和 hub 共用 | 去掉 gateway 对 handler 的反向依赖；保留绑定 Drop 与共享 deadline |
| [两个配置加载器](../src/sms/config.rs) | `load_with_cli` 拆为来源应用、文件加载、CLI 覆盖、特定环境覆盖和校验几个阶段 | 保留当前真实优先级例外；先用冲突矩阵固定行为，不擅自统一 env 优先级 |
| [Spearlet task_files](../src/spearlet/task_files/write.rs) | 保持现有文件边界；仅提取 `load_append_base`，让 close 的 status/prepare/commit 更易读 | 不移动 `OpenCleanup`、固定 deadline 或字节预算的 Drop 责任 |
| [Wasmi backend](../src/spearlet/execution/runtime/wasm/backends/wasmi.rs) | bindings/GuestMemory 与执行调度分开；沿已有 lifecycle 子模块演进 | 保留单一注册表、两后端 parity、真实 guest 取消测试 |
| [Wasm facade](../src/spearlet/execution/runtime/wasm.rs) | 先移内联测试，再考虑配置类型 | 校准模拟 metadata/cache 注释，不把保存 bytes 称作缓存编译模块 |
| [Process/Kubernetes](../src/spearlet/execution/runtime/process.rs) | Process logs 独立；Kubernetes job spec 与命令/轮询分离 | 不强制不同 runtime 共用不适合的资源状态机 |
| [AI 装配](../src/spearlet/ai/mod.rs) | 说明节点控制面 AI 与 execution AI 的区别，集中静态装配入口 | Router/IR/adapters 留执行侧；控制器保留身份校验和 Ready 前 preflight |
| [cchat](../src/spearlet/execution/host_api/cchat.rs) | 脱敏归 capture，响应 metadata/解码归 response | 保留 guest ABI 名称，不创建另一个 ChatService |
| [ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) | 领域 hook 收敛 transfer/retry/cancel/dispose；Browser 留目录和渲染 | 用小型可辨识状态，数值 progress 与文案分离；不引状态机库 |
| [Console App](../web-console/src/App.tsx) | 任务详情请求拥有独立 request identity；必要时提取领域 hook | success/error/finally 都检查身份，不用一个巨型 hook 替换巨型组件 |
| [SDK Boa](../sdk/rust/crates/spear-boa/src/lib.rs) | 修改相关能力时再按 loader、binding family、tool runtime 拆私有模块 | 保留显式装配，不新增通用注册框架 |

大文件不是同一种问题：约 1,962 行 Wasmi 是多职责实现；916 行 MCP client 的生产门面约 208 行，其余主要是测试；长 OpenAPI/路由主要是声明式数据。不要按固定 80 行阈值机械拆分，也不要每个 hostcall 一个文件。

`PublicationGuards` 具名化不自动证明锁集合正确；领域错误从 `tonic::Status` 渐进解耦可以列为后续事项，但不值得现在全仓替换错误体系。现有 wire code、errno、Rejected/Unknown 语义必须先由测试固定。

## 6. 注释应补什么

优先为跨模块入口写简短双语函数契约，不给每行赋值加旁白：

| 位置 | 必须讲清 |
| --- | --- |
| [PublicationBarrier](../src/sms/project_fs/repository/barrier.rs) | 与领域锁的区别；attempt 需处于有效 admission；Unknown 只有成功恢复能清除；单次 page 不构成跨页快照 |
| [publish/apply](../src/sms/project_fs/repository/publication.rs) | guards 被移交到 worker；请求取消不提前放锁；不承诺整个进程终止后 worker 继续 |
| [commit_write](../src/sms/project_fs/writes/commit.rs) | HEAD 在锁外，随后持锁重读与重新授权；COMMITTED retry 返回历史结果，不是当前节点快照 |
| [collect_garbage](../src/sms/project_fs/maintenance.rs) | 恢复/过期、持锁检查并声明 Deleting、锁外远端删除三个阶段；late PUT 与永久墓碑 |
| [runtime 所有权](../src/spearlet/task_files/runtime.rs) | 短 client Drop 不结束 execution；owner cancellation fence；buffer、permits、冻结 bytes、结果各自释放点 |
| [SDK File](../sdk/rust/crates/spear-wasm/src/fs.rs#L45-L112) | 单次 64 KiB 与整文件上限不同；调用方分块；EOF/字节数；pread 不移游标；close 失败保留 FD；Drop 不发布 |
| [E2E fixture](../tests/common/project_fs_daemon.rs) | ready 不等于 assignment ready；restart 强杀保留 DB；stop 正常退出；谁持有和清理进程/日志 |

另修正 [execution 模块](../src/spearlet/execution/mod.rs) 把 DashMap 称为 lock-free 的过度承诺；说明分片锁与局部原子指标。注释准确性比双语行数更重要。

需要一张生命周期表，而不是继续散落描述：

| 资源 | 所有者/释放契约 |
| --- | --- |
| buffer reservation | 最后一个持有 bytes 的 clone 释放后退还，不能在 registry remove 时提前退还 |
| 两级 write admission | pending open、Write 和 cleanup 持有；当前 Committed Write 也保留名额 |
| COMMITTED result | 允许同 ID 查询历史结果；保留期和 active 额度不是同一概念 |
| owner fence | 短生命周期 client 之间共享，用于阻断 execution 再创建写入 |
| durable pins/tombstone | SMS 持久元数据；不是本地内存锁，也不授予发布权限 |

当前同 execution 保留 32 个 Committed Write 时可能耗尽 owner 名额，这是现有明确容量取舍，不直接报 bug。应先补连续 close 边界测试与说明，再决定是否拆轻量结果保留和活跃准入。

## 7. 测试与文档路线

测试按保证分类，而不是把“跑过某个命令”当作全覆盖：

| 层级 | 改进重点 |
| --- | --- |
| 默认 feature | 保留读、目录、元数据和已有 unsupported-upload 契约；不要重复新增已有用例 |
| `sms-rustfs` feature | 明确执行迁移到真实直传的写测试，保留撤权、改名、历史结果断言；不能 ignore 求绿 |
| Rust 故障注入 | AbortWrite 首次未执行、close 响应丢失、并发 rename/commit、Unknown 恢复 |
| 前端组件 | Retry/Cancel 双 404、挂载状态下取消重试、非空 API base URL、InfoDialog A/B 乱序 |
| SDK wrapper guest | 使用真实 Rust `File` 编译 guest，覆盖 0/65536/65537、append 总量、close retry、Drop 不发布 |
| native/image/Compose | 保留共享真实场景；前置缺失显式失败；日志跨 restart/panic 留存；只清理本次资源 |
| 发布组合 | 明确统一镜像 ARM64+Wasmi 与 split image、x86_64、WasmEdge 的不同覆盖，不互相替代 |

文档优先复用现有目录，而不是再建一套网站：

1. 以 `docs/README-en.md`、`docs/README-zh.md` 为唯一人工维护导航；INDEX/通用 README 缩为入口。
2. API 与 indexes 文档作为现行契约；SMS buffer 等旧设计和分阶段实施记录明确归历史，历史测试数字不改写成今天通过。
3. 增加小型 EN/ZH 术语表：publication、guard、barrier、pin、Unknown、各类 ID 与 owner。
4. module-owners 增补 ProjectFS/SDK，连接职责、源码、首个验证入口。
5. README 语言命名逐步统一 `-en/-zh`；链接使用相对路径。修正 `coverage-quick` 目标名和 Compose 的 `E2E_IMAGE` 前置条件。

## 8. 分批实施

| 批次 | 范围 | 完成标准 |
| --- | --- | --- |
| A：正确性 | 五项重点问题独立修复；同时校准默认测试 feature lane | 每项有失败路径回归；不混入重命名；默认与目标 feature 的测试都真实执行 |
| B：契约 | 模块职责、关键 rustdoc、术语和生命周期表 | EN/ZH 等价；保证与实现一致；现有错误码、锁顺序和取消语义不变 |
| C：内部整理 | ProjectFS 文件名、类型名、具名 guards、测试归属与编译隔离 | 机械移动与行为变更分开；无旧入口别名；关键测试保持原断言；正常构建不依赖测试支持 |
| D：热点模块 | 优先按[第 12 节](#project-fs-layering)拆 ProjectFS 锁规划与状态规则，再逐个处理用例边界、backend、领域 hook 或装配模块 | 依赖方向更清晰；共享锁与原子提交语义不变；没有新框架；定向测试与对应构建矩阵通过 |
| E：交付治理 | 日志制品、导航、feature/image/ABI 验证矩阵、覆盖率分母与基线 | 失败可诊断；前置失败不能冒充通过；文档声明与实际执行对应；分域覆盖率可复现且缺失明确 |

不建议现在做：拆分所有 crate、引入 DI/工作流引擎/通用 CRUD 框架、给每个 ID 增加包装类型、增加第二写入链路、改用 Project 大锁，或把本次整理扩成透明分块大文件项目。

## 9. 其余候选与待确认事项

共核对 11 条功能候选；正式报告按优先级仅展示五项。以下六条保留为后续工作，不与纯命名建议混淆：

- [默认写测试 feature 错配](../src/sms/project_fs/service_tests.rs#L139-L147)：直传夹具只在 `sms-rustfs` 安装，默认测试却无条件走 BeginWrite。静态路径确认，未观测实际 CI 失败；已有 unsupported-upload 测试应保留。
- [Objects base URL](../web-admin/src/api/objects.ts#L190-L201)：list/head 走统一 client，而 upload/delete/actions/get 绕过配置地址。不是缺 token；signed PUT 也不应接入管理员认证封装。
- [Console 旧响应](../web-console/src/App.tsx#L217-L222)：A 弹窗请求结束后可能覆盖已重开的 B。请求身份检查比新增 hook 层本身更重要。
- [页面内重试取消](../web-admin/src/features/projects/ProjectFsBrowser.tsx#L158-L164)：按钮依赖 progress，但重试只在 PUT 后报告 committing，上传中无入口；卸载取消已存在。
- [显式 RustFS 测试假绿](../tests/rustfs_blobstore_e2e.rs#L73-L75)：直接 `--ignored` 执行时无 Docker 正常 return。默认 `make e2e` 已有 fail-fast，不能扩大成默认入口必然假绿。
- [native 日志丢失](../tests/common/project_fs_daemon.rs#L103-L104)：restart 截断同一日志，panic 清理 TempDir 后无 daemon 证据；不造成假绿，但影响诊断。

需要产品决策的只有容量语义等真正取舍，例如 Committed 结果是否继续占 write admission；其他明确缺陷不需要以“架构讨论”替代修复。以上是审查建议，不代表这些代码调整或测试已经实施。

<a id="test-code-boundaries"></a>

## 10. 补充：生产与测试代码边界

目标是让读者从**目录、模块名、类型名和模块头**就能识别测试用途，同时由**编译条件和依赖方向**保证它不进入正常产品代码。不能只把文件改成 `mock.rs` 就认为隔离完成。

### 10.1 统一分类

| 类别 | 建议标识 | 如何确认 |
| --- | --- | --- |
| 产品运行逻辑 | 领域目录与正常业务名称 | 正常构建的模块图、feature 和调用链；不能按名字含不含 Test/Mock 判断 |
| 单元测试 | 本模块下 `tests.rs` 或 `tests/`，入口显式 `#[cfg(test)]` | 测试子模块只参与相应 Rust test harness，不影响正常库/二进制 |
| 测试辅助代码 | 本领域 `test_support/`，类型用 `*Fixture`、`Fake*`、`Mock*`、`Test*` 表达准确角色 | 入口也须 `#[cfg(test)]`；限制可见性，生产模块不得依赖它 |
| 集成/E2E 驱动 | `tests/*_integration.rs`、`tests/*_e2e.rs`，共享辅助位于 `tests/common/` | 独立 Cargo 测试目标，不属于 SMS/Spearlet 产品入口 |
| 前端测试与夹具 | `*.test.ts(x)`、`test-support/` | 正常应用 import 图不引入测试模块；仅 Vitest 的 exclude 不能证明构建隔离 |
| 示例、基准与开发工具 | `examples/`、`benches/`、职责明确的脚本 | 与产品运行库分开列；示例生成的 guest 可能被发布或执行，不等于所有示例产物都无产品用途 |

Rust 有个重要区别：集成测试引用的库通常按**不带 `cfg(test)`**编译，因此不要为了让集成测试访问私有测试辅助，把它们无条件导出到产品库。优先在 `tests/common/` 组合公开 API；只有确有跨 crate 复用需求时才讨论独立测试支持包，不预先增加 `test-utils` feature。

### 10.2 最小组织方案

保持生产模块原位；先把同一领域的测试辅助收进一个明确命名的目录，不把所有测试移到仓库顶层。

```text
src/sms/project_fs/
  service.rs
  sessions.rs
  repository/
    publication.rs
    tests/                 # Repository-private tests / 仓储私有测试
  tests/                   # Domain tests / 领域测试
  test_support/            # Test-only fixtures / 仅测试夹具
    mod.rs
    write_client.rs
    upload_server.rs
    process_backend.rs
    process_harness.rs

tests/
  project_fs_daemon_integration.rs
  project_fs_image_e2e.rs
  common/
    project_fs_client.rs
    project_fs_scenario.rs
```

这是目标布局示例，不是本轮已经移动的目录。少量简短测试可继续就近放在 `#[cfg(test)] mod tests`；复杂夹具和大量内联测试再独立成文件。Cargo 自动发现的顶层测试入口保留，不为整理路径改变执行方式。

测试辅助模块头统一简短双语声明：

```rust
//! Test-only ProjectFS fixtures; excluded from normal product builds.
//! 仅供 ProjectFS 测试使用的夹具，不参与正常产品构建。
//! Uses the public write-control path; does not implement a second writer.
//! 调用公开写控制链路，不实现第二套写入逻辑。
```

该声明必须与实际 `cfg` 注册一致。目录名和注释服务读者，编译边界提供保证；`cfg!(test)` 只是布尔表达式，不能替代 `#[cfg(test)]` 排除代码。

### 10.3 命名与验收原则

- 用 `*Fixture` 表示持有服务器、目录、client 等资源的夹具；用 `Fake*` 表示简化实现；用 `Mock*` 表示可配置行为或交互期望的替身。真实服务客户端只是由测试驱动，不应一律叫 Mock。
- 测试专用函数放在 `test_support` 后，可以保留 `start/seed/open` 等局部清晰名称；必须留在生产类型旁的测试钩子才使用 `*_for_test` 并加 `#[cfg(test)]`，不要给所有测试内部函数机械加前缀。
- 夹具使用显式字段，如 `fixture.sms`、`fixture.runtime_client`，避免 `Deref` 或同名 `open/write/close` 掩盖实际调用路径。
- 扩展已有架构测试，检查正常生产依赖不指向测试支持；需理解模块与 `cfg` 上下文，不能用简单字符串包含检查代替编译语义。前端沿用现有 source-boundaries 机制。
- 目录移动前后都执行相同单测、集成目标和 feature 组合；保留断言与测试发现。正常构建检查和测试构建检查分别运行，不依赖“测试通过”证明产品没有测试依赖。

正常构建中仍可达的模拟或临时代码，应标成**产品路径中的临时实现**并单独治理，不能通过更名到 `test_support` 或从 coverage 排除来掩盖。是否退役必须依据调用方和替代实现，而不是名称判断。

### 10.4 当前仓库的具体对照

下表保留审查时的身份判断与建议；B2 已实施的文件链接已指向现位置，实施状态及验证见[优化计划](project-filesystem-refactor-plan-zh.md#b2让测试用途与编译隔离一致)和[测试代码地图](e2e-testing-zh.md#projectfs-测试代码地图)。

| 当前代码 | 已确认身份 | 最小整理建议 |
| --- | --- | --- |
| [process_backend.rs](../src/sms/project_fs/test_support/process_backend.rs)、[process_support.rs](../src/sms/project_fs/test_support/process.rs) | 仅在 `test + sms-rustfs + rocksdb` 下编译；虽启动真实组件，仍是测试夹具 | 移入领域 `test_support/`；`Server` -> `TestRpcServer`，`Worker` -> `TestWorkerProcess`；模块头写明三个 gate |
| [test_support.rs](../src/sms/project_fs/test_support/mod.rs)、[transport_test_support.rs](../src/sms/project_fs/test_support/http.rs)、[write_fixture.rs](../src/sms/project_fs/test_support/write_driver.rs) | 都通过父模块 `cfg(test)` 注册；不是 SMS 旧写链路 | 收敛为 `test_support/{mod,http,write_driver}.rs`；`Harness` -> `HttpTestHarness`，`TestFiles` -> `WriteTestDriver` |
| [runtime_lifecycle_tests.rs](../src/sms/project_fs/repository/tests/runtime_lifecycle.rs) | 物理上在 ProjectFS 根目录，逻辑上由 `repository.rs` 注册，依赖 `super::test_kv` | 移到 `repository/tests/runtime_lifecycle.rs`，保留 repository 注册与原 gate，不随意改父模块 |
| [repository/test_kv.rs](../src/sms/project_fs/repository/test_support/observed_kv.rs)、[commit_test_support.rs](../src/sms/project_fs/repository/test_support/upload_server.rs) | 分别为 test、test + sms-rustfs 的仓储测试辅助 | 可移到 `repository/test_support/{observed_kv,upload_server}.rs`；`HeadServer` -> `TestUploadServer`，不扩大可见性 |
| [task_files/test_support.rs](../src/spearlet/task_files/test_support.rs) 及 runtime 的测试观测方法 | 即使给产品类型增加方法，也受父模块或逐项 `cfg(test)` 约束 | 沿用已清楚的结构；必要时将 runtime 观测整理为其测试子模块，保留私有字段访问与 feature gate |
| [MCP client 内联测试](../src/spearlet/mcp/client/mod.rs#L210-L916)、[Wasm 内联测试](../src/spearlet/execution/runtime/wasm.rs#L1156-L1832) | 产品文件中存在大型 gated 测试块，不代表整个文件都是测试 | 移到本模块 `tests/`，保留原逻辑模块名和 gate；不按“第一个 tests 后都是测试”切割 |
| [tests/common](../tests/common/) 中 ProjectFS client、daemon、image、scenario 和 image_resources | Cargo 集成测试辅助；调用真实产品服务不改变其身份 | 现有目录已明确，可保留；模块头写“仅由集成测试入口编入”；`Resources` 可改 `TestImageResources` |
| [WasmModuleHandle / WasmInstanceHandle](../src/spearlet/execution/runtime/wasm.rs#L174-L211)、[load_wasm_module](../src/spearlet/execution/runtime/wasm.rs#L394-L435) | **没有 test gate，属于正常 Wasm 产品路径**；Mock 注释不能证明测试专用 | 保留产品位置，准确描述元数据/实例状态及当前占位行为，不把它们从产品 coverage 分母排除 |

这些边界来自 [ProjectFS 注册](../src/sms/project_fs/mod.rs#L38-L59)、[repository 注册](../src/sms/project_fs/repository.rs#L12-L42) 和直接调用方的静态核对，不是本轮构建结果。`repository.rs` 同时注册产品与测试子模块，不能整文件归为测试。

迁移还须注意 [process_tests 的精确选择器](../src/sms/project_fs/process_tests.rs#L12)：子进程用完整测试名称 `--exact` 重启自己。优先保留逻辑模块名，仅调整物理路径；若改变逻辑层级，必须同步选择器、`super`、`pub(super)` 与直接调用方。不为目录整洁修改生产 API 或弱化测试。

<a id="coverage-plan"></a>

## 11. 补充：Code Coverage 治理

本节是工具与配置的静态核对及后续方案，**没有执行 coverage，也没有产生新的覆盖率百分比**。前文的文件阅读数量是审查范围，不是代码覆盖率。历史局部报告同样不能代表当前全仓。

### 11.1 当前状态

| 范围 | 已确认事实 | 建议 |
| --- | --- | --- |
| [Makefile coverage](../Makefile#L364-L406) | 优先 LLVM，缺失时走 Tarpaulin；HTML/LCOV 分别重新采集；`coverage-no-fail` 会忽略失败 | 收敛到已有 `cargo-llvm-cov`，固定版本，一次采集导出多格式；正式门禁不允许静默换工具或忽略失败 |
| [完整脚本](../scripts/coverage.sh)、[quick 脚本](../scripts/quick-coverage.sh) | 仍调用 Tarpaulin；quick 没有显式缩小测试集合；脚本会安装工具、清输出并打开浏览器 | 明确 quick 的实际测试范围；CI 采集与安装、清理、浏览器预览分离，不把执行入口当无副作用查询 |
| [tarpaulin.toml](../tarpaulin.toml) | 多个采集参数放在 `[report]`；文件过滤混用 include/exclude 声明；声明 35% 不代表有效门禁 | 按固定工具版本校准配置语义；`[report]` 不是采集配置，package selector 不等于文件过滤；不能直接沿用这些声明作为测量事实 |
| [coverage workflow](../workflows/coverage.yml)、[活动 CI](../.github/workflows/core-build.yaml) | 前者不在 `.github/workflows`；当前活动 workflow 没有 coverage 采集/上传步骤 | 在真实 CI 入口建立独立 coverage job；不把未启用的 70% 检查或本地配置称为现行门禁 |
| [Admin Vitest](../web-admin/vitest.config.ts)、[Console Vitest](../web-console/vitest.config.ts) | 已有 V8 coverage、全 `src` include，包含未导入的应用文件；没有 thresholds；普通 test 不采集 | 保留正确的 include；显式执行已有 coverage script，不能重复建议“首次纳入未导入文件” |
| [共享 UI](../packages/web-ui/package.json)、[SDK workspace](../sdk/rust/Cargo.toml) | 不属于两个应用完整 `src` 分母；SDK 是独立 workspace，根测试不等于全部 SDK 测试 | 独立归属或规范路径后去重采集；显式选择 SDK manifest，保留 host/guest 区别 |
| [Wasm feature 约束](../src/spearlet/execution/runtime/wasm.rs#L7-L11)、[默认 features](../Cargo.toml#L157-L163) | Wasmi/WasmEdge 互斥；默认没有 `sms-rustfs`；当前 LLVM 命令不自动沿用 backend 参数 | 不用 `--all-features`；各 lane 显式 `--no-default-features` 与后端/存储 feature 组合 |

这是入口配置判断，不证明本机工具版本或远端 required checks 已配置。Tarpaulin 可短期作为同口径、非阻断对照，但不直接比较两套历史百分比；它也支持 LLVM engine，不能简单描述为“旧工具都是 ptrace”。

### 11.2 统计口径

- **分母是第一方生产可执行代码。** 测试夹具、测试驱动和确认的生成代码不计入生产覆盖率，但测试仍必须执行。编入当前 lane 而未执行的生产代码保留零命中；不能只统计被测函数或已导入模块。
- **条件编译移除不等于覆盖。** 未启用的 feature、另一后端、wasm32-only SDK 应由其他 lane 负责，否则标记未测量。不能因为不出现在报告中就宣布它们已覆盖。
- **不要整文件误排。** `repository.rs`、`wasm.rs` 同时含生产和 gated 测试代码；不能排除整个文件。固定工具链不能准确剔除内联测试时，应披露分母影响或后续移动测试，不禁用测试。真实错误处理、入口点、`panic/todo` 和产品路径中的 Mock 注释不是排除理由。
- **排除规则可审查。** 跟踪目标源码清单、排除原因和规则版本；第三方依赖、静态资源、手写 build.rs 分别声明范围。手写构建逻辑另有构建契约验证，不冒充生成代码。
- **指标分开。** Rust line/function/region、可用时的 branch，以及前端 V8 line/statement/function/branch 分别展示；region 不是 branch，执行过一行也不证明断言正确或并发安全。
- **数据可追溯。** 每次记录 commit/worktree、manifest、target、features、工具版本、测试筛选、执行/ignored/skipped 数量和报告清单。没有报告、过期报告、缺失 lane 是失败或不完整，不能用 0%、100% 或空分母通过代替。

### 11.3 最小覆盖矩阵

| 通道 | 范围 | 不能混淆的边界 |
| --- | --- | --- |
| Rust 默认行为 | 根 package 的库及 SMS/Spearlet 两个 binary，`wasmi,rocksdb` | 保留未开启直传时的拒绝行为；不要只执行 `--lib` |
| Rust 直传/后端 | `wasmi,rocksdb,sms-rustfs`；独立 `wasmedge,rocksdb,sms-rustfs` | 两者均关闭 default features 后显式选择；一个后端通过不能代替另一个 |
| SDK native | 显式 `sdk/rust/Cargo.toml --workspace`，按 crate/module 报告 | native fallback 命中不是 wasm32 文件 API 的覆盖；共享 `spear-ssf` 路径不能重复加权 |
| Rust SDK guest 契约 | 编译真正使用 `spear-wasm::File` 的 guest，在对应 backend 执行 | 现有手写 WAT 不等于执行 Rust wrapper；host coverage 不等于 guest source coverage |
| Admin/Console/共享 UI | 各应用现有 V8 scope；共享 UI 给出明确归属及路径去重 | jsdom 覆盖率不能代替浏览器验收；dependency inline 不是 coverage include |
| native/image E2E | 现有真实业务场景，加服务端插桩及子进程 profile 回收 | 测试 harness 被覆盖不证明实际 daemon 或镜像内服务被覆盖 |

对于 E2E，先在专用环境中插桩编译实际测试及 `sms/spearlet`，确认 `CARGO_BIN_EXE` 指向对应 binary；将唯一、可写、绝对路径的 `LLVM_PROFILE_FILE` 传播给子进程。容器还需环境、挂载与制品回收，报告保留匹配的 binary/object。等待所有正常退出的进程后再合并。强杀恢复测试可能丢失 profile，不能为了数字改成正常退出；另设正常退出采集，并明确强杀场景的数据限制。

guest 源码百分比只有在 wasm target 的插桩、profile 导出和 source mapping 均验证后才报告，否则写 **N/A + guest 契约结果**。Rust branch 也须固定并验证支持该能力的工具链，必要时独立 nightly 实验 lane；当前无 branch 数据时保留 line 门禁与下面的行为清单，不假定 branch 已可用。

### 11.4 优先补哪些测试

这些区域已有相关测试；以下是要核对完整命中与断言的清单，不声称全部尚未覆盖：

| 优先级 | 场景 | 必须断言 |
| --- | --- | --- |
| 首批 | AbortWrite 首次未执行/失败后重试、owner 取消、close 丢响应 | 不假成功、不发布、保留同一写身份/冻结 bytes，资源最终释放 |
| 首批 | Commit 历史结果、HEAD 后撤权/改名/冲突、prepare 未完成 | 返回与持久状态一致，同基础版本最多一位胜者，权限重验生效 |
| 首批 | Publication 的 success/Rejected/Unknown、恢复失败与重试、GC late PUT | 不提前放锁；不把未知当拒绝；未恢复前不危险删除，墓碑阻止复活 |
| 第二批 | SDK 0/65536/65537、append 总量、无效 FD、pread、失败 close、Drop | 边界 errno、游标语义、失败句柄保留、Drop 只 abort |
| 第二批 | 前端状态双 404、上传重试时取消、请求乱序、API base URL | pending 可正确恢复、旧请求不覆盖新请求、签名 PUT 不带管理认证 |
| 第二批 | Kubernetes 内外层错误、非空 env，测试前置条件与清理 | 不报 Completed；解析真实结构；无条件缺失假绿；不清理外部资源 |

覆盖率用于找漏测位置；故障注入、双向断言与真实存储/进程场景用于证明行为。两者不能互相替代。

### 11.5 渐进门禁

1. 先统一工具、分母和 feature 矩阵，运行若干稳定 CI 周期建立基线，不立即要求全仓 90%/100%。
2. 新增/修改的**可执行生产行**可先建议 80%，前端 changed branches 可先建议 70%；这些只是起点，不是当前值或已部署规则。不足 10 行的小变更逐项审核未覆盖路径，关键授权/状态迁移/清理路径即使总比例达标也须检查。
3. SMS、Spearlet、storage、SDK 和前端按同口径模块基线逐步提高，默认不退步；明确例外、负责人和补齐期限，不通过降低阈值或扩大排除求绿。
4. PR changed coverage 对 merge-base 的新增/修改可执行行计算；纯文档、删除或无可执行变化为 N/A。使用稳定 CI job 名汇总真实通过、失败、跳过和未测量状态。
5. 仅合并同提交、兼容工具链/target/source mapping 的数据；独立 backend gate 不被 union 替代。相同源码按规范路径去重，命中取并集，不能平均百分比或重复相加。不同语言/分支映射保持独立指标。

本轮仅补充上述建议及导航；未移动测试、修改覆盖率配置、安装工具、新增测试或重新生成测量数据。

<a id="project-fs-layering"></a>

## 12. 补充：ProjectFS 分层改进待办

本节补充后续重构建议，**不表示已经修改代码，也不新增功能缺陷结论**。范围不仅是 `sessions.rs`，还包括 SMS 文件系统、共享仓储/对象存储、Spearlet 本地会话和管理端传输状态。目标是收敛职责与依赖，而不是机械减少方法数。

### 12.1 问题定位

核对版本中，`ProjectFileSystem` 的实现分布在 10 个文件；启用 `sms-rustfs` 时共 37 个关联函数/方法（含 `new`，不计自由函数和 `Plan` 方法），关闭该 feature 后为 36 个。这不是超出某个方法数量阈值的证据；主要问题是同一类型同时承担请求编排、权限检查、锁集合发现、状态迁移、句柄管理和 GC 协调。

多个文件中的 `impl ProjectFileSystem` 仍操作同一组依赖。缩短单个文件并没有自动形成封装：理解一次 commit 仍需往返会话查询、上传验证、授权、锁规划和仓储提交；部分内部机制与公开用例处于同一方法层次。

不能据此认定当前架构完全没有分层。`ProjectFsRepository`、`ContentStore`、`HandleRegistry`、`MutationCoordinator` 和共享 `S3UploadStore` 已形成有价值的边界。统一门面也能防止 RPC/HTTP 调用方自行拼接授权与提交流程。应保留这些基础，优先把不属于门面的规则和机制移到明确的归属。

### 12.2 具体职责调整

以下保留审查时点的问题描述。B3 已提取 [LockPlanner](../src/sms/project_fs/lock_plan.rs)，旧 coordinator 现位于 [domain_locks.rs](../src/sms/project_fs/domain_locks.rs)。B4 已将 Prepare/Renew/Abort 规则归入 [WriteSession](../src/sms/project_fs/write_session.rs)，共享身份与返回类型归入 [types.rs](../src/sms/project_fs/types.rs)，保留用例中的 IO 与授权。实施结果见[重构计划](project-filesystem-refactor-plan-zh.md)。

B5 已将读关闭/过期归入 reads，stat/list 归入目录操作，写控制/提交/维护/票据归入 writes；上传后端装配不再依赖门面，仓储查询和变更共用唯一 publication/recovery 入口。下文历史文件名的链接指向当前归属，详见[现行职责地图](project-filesystem-distributed-write-zh.md#44-用例归属与读生命周期)；这里不重新测量审查时的方法数或覆盖率数值。

B6 已采用建议的本地所有权命名，提取 append 基础读取，将浏览器传输/重试/销毁归入 [useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts)。页面现在基于 phase 在 PUT 返回前开放挂载中的重试取消，不再等待进度文案。详见[资源生命周期表](project-filesystem-distributed-write-zh.md#45-spearlet-所有权与浏览器传输生命周期)。前文命名与取消观察描述的是审查时实现，不代表当前布局。

| 当前区域 | 分层或阅读问题 | 最小调整方向 | 必须保留 |
| --- | --- | --- | --- |
| [service.rs](../src/sms/project_fs/service.rs)、[directories.rs](../src/sms/project_fs/directories.rs) | 构造、访问上下文、授权、查询及目录用例集中在同一类型；辅助方法与外部操作不易区分 | 门面保留装配和公开用例；命名空间用例集中表达授权、协调与仓储操作。先明确访问策略契约，必要时再提取小组件 | 不将授权塞入只负责存储的 Repository，也不让 RPC/HTTP 各自实现目录规则 |
| [coordination.rs](../src/sms/project_fs/coordination.rs)、[原 coordinator.rs](../src/sms/project_fs/domain_locks.rs) | 锁注册机制已独立，但路径跟踪和锁规划算法仍挂在门面，两个名称也容易混淆 | 将 `plan/trace/ancestors` 收入只依赖仓储与必要配置的规划器；统一协调入口先保留 | 全序、共享/独占模式、持锁重读、集合变化后整体释放重试；不为子组件创建独立锁注册器 |
| [sessions.rs](../src/sms/project_fs/writes/mod.rs)、[write_session.rs](../src/sms/project_fs/write_session.rs) | `change_write` 同时处理锁、身份、权限、Prepare/续租/Abort 规则及持久化；领域类型只承担部分规则 | 沿 `WriteSession` 提取纯状态行为，显式传入时间和限额；写用例保留 IO、授权与提交 | 状态方法不访问仓储、不签名上传、不自行加锁；保留 wire/schema 和既有状态语义 |
| [session_commit.rs](../src/sms/project_fs/writes/commit.rs)、[uploads.rs](../src/sms/project_fs/upload_backend.rs) | 上传配置/错误映射、票据编排、HEAD 校验与最终提交跨文件，主流程不够显眼 | 标明配置装配、存储适配和写用例三种职责；集中展示 prepare/upload/commit 阶段，复用现有上传存储 | HEAD 锁外执行，随后重读、重验权限/epoch/spec；票据不超过会话期限；冲突持久化，COMMITTED 返回历史结果 |
| [io.rs](../src/sms/project_fs/reads.rs)、[commit.rs](../src/sms/project_fs/reads.rs)、[handles.rs](../src/sms/project_fs/handles.rs)、[read_pins.rs](../src/sms/project_fs/read_pins.rs) | 读打开/读取、关闭、过期和内容保护分散；`commit.rs` 名称误导读者 | 按读快照生命周期归组，将小型读关闭实现并入读模块；注册表与保护机制继续独立 | 读快照身份、活动保护与关闭结果保留不同；Append base 在放锁前建立临时 pin；不统一读写句柄协议 |
| [lifecycle.rs](../src/sms/project_fs/maintenance.rs)、[session_maintenance.rs](../src/sms/project_fs/writes/maintenance.rs) | 读句柄过期、写会话过期和对象 GC 属于不同生命周期，却容易被看作一个万能清理流程 | 保留明确维护用例，将扫描、保护判断/持久声明、远端删除三个阶段写清；待依赖稳定后再考虑独立回收组件 | 先恢复再回收；持锁声明 DELETING，锁外远端删除；终态保留期与永久墓碑不同，维护不自动发布 |
| [repository.rs](../src/sms/project_fs/repository.rs)、[repository/](../src/sms/project_fs/repository/) | 路径查询、索引、session/pin 校验、batch 与恢复屏障分布较广，调用前置条件不够直观 | 明确“查询/路径”“原子领域写入”“发布与恢复”三组内部职责；guards 具名化，入口补契约 | 保留一个权威仓储及共享恢复屏障；不拆成独立 NodeStore/SessionStore 后破坏跨记录原子性；页读取不是跨页快照 |
| [rpc.rs](../src/sms/project_fs/rpc.rs)、[rpc_writes.rs](../src/sms/project_fs/rpc_writes.rs)、[管理端适配](../src/sms/web_admin/project_fs_writes.rs) | DTO 转换、身份解析和领域操作如果继续交织，会诱发不同入口重复规则 | 适配器只承担传输身份、请求/结果转换、错误表达和调用统一用例 | 不在 RPC/HTTP 复制配额、冲突、状态迁移或 GC 决策；暂不全仓重写 `tonic::Status` 错误体系 |
| [task_files.rs](../src/spearlet/task_files.rs)、[task_files/runtime.rs](../src/spearlet/task_files/runtime.rs)、[task_files/write.rs](../src/spearlet/task_files/write.rs) | 短命 client、执行 owner、本地 buffer、冻结结果与远端会话是不同层，泛化命名掩盖所有权 | client 保留控制流程，runtime 保留共享资源生命周期，Buffer 保留字节预算；用名称与生命周期表区分本地/远端状态 | 不把本地 `State` 与 SMS `WriteState` 合成一个通用状态机；不因 registry remove 提前返还仍被 bytes 持有的预算 |
| [ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx) 与管理端 API | 展示、上传进度、重试/取消及远端未知结果容易混成组件状态 | 领域 hook 管一次传输的生命周期；页面管目录和渲染；管理 API 与签名 PUT 保持独立 | 本地取消不等于远端 Abort 成功；404 不等于提交成功；同一 ID/spec/bytes 重试，不重放 append |

### 12.3 目标层次与依赖方向

```text
RPC / HTTP adapters
  -> ProjectFileSystem: read / namespace / write / maintenance use cases
       -> WriteSession / Node: domain state and invariants
       -> access policy / lock planner: shared coordination mechanisms
       -> ProjectFsRepository / ContentStore / S3UploadStore: persistence and IO
```

这是职责图，不是要求新增四层 trait 或每个名词一个 Service。具体边界：

- **适配层**不作持久状态决策；Wasm/MCP/Spearlet/Web 各入口使用同一服务端语义。
- **用例层**明确顺序和副作用，持有或移交必要守卫；不要把整段流程藏进通用 `with_transaction`/`with_access` 包装器。
- **领域规则**处理给定状态、时间和限制下的合法变化；不反向依赖门面或传输。
- **协调机制**只依赖所需仓储/配置/共享注册器；锁规划允许查询元数据，不应被误称为完全无 IO 的纯函数。
- **持久化层**负责布局、索引、一致性校验、原子 batch 与恢复；不能把事务不变量全部移出仓储，仅留下通用 CRUD。

提取后的组件不得持有整个 `ProjectFileSystem` 再逐项转发。优先传入窄引用或复用已有共享所有权，不另建大而全的 `Context`、循环 `Arc`、协调器或 publication barrier。

### 12.4 写会话的首个示例

`change_write` 适合作为首个状态规则提取点，目标主流程为：

1. 获取 membership、Task lease 和领域守卫。
2. 读取当前会话并核对原 owner。
3. 按操作执行授权与有效性检查；Abort 与 Prepare/Renew 的条件不同，不能统一成一套更严格的检查。
4. 调用会话领域行为，使用显式时间/限制计算新状态；重复 Prepare 需精确匹配冻结规格，Renew 不突破最大期限，Abort 不改写已提交结果。
5. 将新旧记录及守卫交给仓储原子持久化，保留 pin/index 更新与取消后 worker 持锁语义。

`prepare/renew/abort` 是候选方法名，不是本轮新增 API。Begin 的目标解析、Commit 的锁外 HEAD/持锁复验、GC 的持久删除声明仍是 IO 用例，不应强行塞入纯 `WriteSession` 方法。

### 12.5 后续实施顺序

先执行第 8 节 A 批行为修复；分层整理按以下小批次进行，不与故障修复混在一个大改动里：

| 次序 | 工作 | 交付判断 |
| --- | --- | --- |
| 1 | 固定模块职责、关键入口契约和现有行为测试；记录重构前覆盖率口径 | 分清产品/测试、用例/机制、内存/持久状态；不是要求先有全仓 coverage 百分比 |
| 2 | 提取锁规划，再单独提取会话状态规则 | 新模块依赖更少；不接收整个门面；锁集合、错误码、终态/续租语义和序列化布局不变 |
| 3 | 归组读、目录、写与维护；处理误导文件名与具名 guards | 机械移动独立提交范围；不按固定方法数拆文件；保留逻辑测试模块、选择器与可见性 |
| 4 | 梳理上传装配/适配、仓储内部入口、Spearlet 所有权与前端传输 hook | 每次只优化一个边界；不创建第二上传/发布链路，不合并不等价的本地/远端状态 |

“独立提交范围”指变更应便于独立审查，并非授权自动 Git commit。本轮没有实施上述代码调整。

### 12.6 验收与覆盖率

- 保持 `membership -> Task lease -> domain guards -> authorization -> publication admission` 的既有协调顺序及各用例已有的前置检查；Abort/status 在 Task 删除后的归属检查能力不能被通用授权包装器误删。
- 保留并发 rename/commit、同基础版本单胜者、撤权/epoch、Unknown 恢复、取消不中断在途持久提交、GC late PUT 和永久墓碑的原断言。
- 为提取出的状态规则建立小型表驱动测试：Open/Prepared/终态、相同/不同规格、idle/max deadline、Append 下限；纯规则测试不能替代原仓储、RPC 和真实对象存储验证。
- 锁规划测试比较完整资源集合及共享/独占模式，并保留集合变化重试场景；结构测试复用已有 AST 边界机制，不仅检查文件名或字符串。
- 覆盖率沿用[第 11 节](#coverage-plan)的分母和 feature/backend 矩阵：同一生产逻辑移动后按新路径映射，不通过移入测试目录、扩大排除或重复统计抬高数字；未执行的 lane 仍标未测量。
- 完成标准是“用例流程更集中、内部依赖更窄、调用方不必自行拼锁与状态”，而非方法总数减少。此文档更新未运行行为测试或 coverage，也未改变产品分层。
