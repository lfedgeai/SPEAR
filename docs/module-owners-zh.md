# 当前模块职责

用这张表判断改动应该放在哪里。它描述已迁移的边界，不是所有子系统的清单，也不代表未来设计均已实现。

[打开纵向职责图](diagrams/spear-layers-zh.html)：左列是 SMS 控制面，右列是 Spearlet 执行节点。沿列向下看接口、用例和状态或执行；生命周期单列一行，不是请求步骤。浏览器在两列上方，Guest SDK 紧邻宿主，底部是共享契约与基础设施。对照三条箭头：[SMS Gateway](diagrams/spear-layers-zh.html#gateway) 调用本机 gRPC，留在左列；[SMS trigger](diagrams/spear-layers-zh.html#trigger) 提交调用到右列；[TaskFilesClient](diagrams/spear-layers-zh.html#files) 则反向访问 SMS 的 ProjectFS。两图共用组件、关系和四档缩放；组件详情可跳回系统图。

[打开交互式架构地图](diagrams/spear-atlas-zh.html)：同一画布按系统、子域、组件、行为入口四层缩放。第三级标有 ⊕ 的组件在 6.8× 起可原地展开；点选组件后的“定位行为与调用入口”也可进入。试试[删除项目](diagrams/spear-atlas-zh.html#projectRpc)、[发布文件写入](diagrams/spear-atlas-zh.html#pfs)或[解析凭证](diagrams/spear-atlas-zh.html#resolver)。连线是入口到选定协作者的直接调用，序号表示源码顺序，不代表分支总会执行；点击条目可打开带行号的函数定义。未标记的组件保留源码链接。整个 `diagrams/` 目录支持离线浏览。

地图直达：[Project 层次与归属](diagrams/spear-atlas-zh.html#projectDomain)、[后端定义与放置](diagrams/spear-atlas-zh.html#backendDomain)、[凭证管理](diagrams/spear-atlas-zh.html#credentialDomain)。节点侧分别见[后端装配与上报](diagrams/spear-atlas-zh.html#nodeBackends)和[凭证同步与解析](diagrams/spear-atlas-zh.html#nodeCredentials)。

[源码覆盖清单](diagrams/atlas-inventory-zh.html)区分具名地图节点和仅索引文件，可按路径过滤。专题入口：[节点放置](diagrams/spear-atlas-zh.html#placementArea)、[执行归档](diagrams/spear-atlas-zh.html#historyArea)、[外部 MCP](diagrams/spear-atlas-zh.html#externalMcp)、[Guest SDK](diagrams/spear-atlas-zh.html#guestSdk)。地图的 RPC 契约与其 Rust 实现是不同节点：注册点按服务器代码确定，不按 proto 所在目录猜测。

维护时，从仓库根运行 `python3 scripts/architecture-atlas.py` 更新补充图层与双语清单；`--check` 只检查生成物是否过期。Admin 路由来自 `AppShell.tsx`，服务声明来自 `proto/`，人工核实的补充节点及连线位于[领域数据](diagrams/atlas-domains.txt)。清单不表示测试覆盖率，也不表示某个部署启用了该模块。

| 改动 | 写入或生命周期负责人 | 优先验证 |
| --- | --- | --- |
| 注册 Task、占用 endpoint 或删除 Task | [RegisterTask](../src/sms/tasks/registration.rs) 与 [TaskLifecycle](../src/sms/tasks/lifecycle.rs) 协调变更；[TaskRepository](../src/sms/task_repository.rs) 持久化当前记录。[TaskMutationTracker](../src/sms/tasks/mutation_tracker.rs) 等待已接纳的变更结束，不存储数据。 | [注册契约](task-registration-use-case-zh.md)、[删除契约](task-lifecycle-use-case-zh.md) |
| 存储后端或错误 | [Storage](../src/storage) 拥有 KV 与内容存储原语，由 SMS 将错误映射成协议响应。 | [KV 边界测试](../tests/kv_error_boundary_tests.rs) |
| Gateway 准入或 AI 配置 | [Gateway](../src/sms/gateway) 分开准入、单次触发和会话；[AI Admin](../src/sms/web_admin/ai_backend_admin) 负责请求、映射和预检。 | [SMS 边界与验收](architecture-modularity-roadmap-zh.md) |
| 执行、收尾或副本协调 | [Invocation](../src/spearlet/execution/manager/invocation.rs) 负责准入，[completion](../src/spearlet/execution/manager/completion.rs) 认领运行时事件，[replicas](../src/spearlet/execution/manager/replicas.rs) 按 Task 串行对账。 | [执行验收](architecture-modularity-roadmap-zh.md) |
| 启动与停机 | 两个[进程入口](../src/apps) 持有监听器、[SMS 维护任务](../src/sms/maintenance.rs)、[Spearlet 执行后台任务](../src/spearlet/execution/manager/workers.rs)和[控制器](../src/spearlet/controller.rs)。克隆服务句柄不会获得进程所有权。 | [进程停机](../tests/process_shutdown_tests.rs)、[网关就绪](../tests/gateway_readiness_tests.rs) |
| UI 控件、Task 创建或聊天状态 | [共享 UI](../packages/web-ui/package.json) 导出控件和偏好设置；[Admin](../web-admin/src/features/tasks) 管理 Task 草稿；[Console 连接 hook](../web-console/src/hooks/useSpearConnection.ts) 持有活动连接，[会话 store](../web-console/src/hooks/useConversationStore.ts) 管理聊天记录。 | [Admin 契约](../web-admin/src/contracts)、[Console 生命周期测试](../web-console/src/hooks/connectionLifecycle.test.tsx) |

## ProjectFS 职责

| 职责 | 产品归属 | 验证 |
| --- | --- | --- |
| 读快照和句柄清理 | [reads.rs](../src/sms/project_fs/reads.rs)；打开结果、活动 pin、关闭结果保留是不同生命周期 | [读生命周期](../src/sms/project_fs/repository/tests/read_lifecycle.rs) |
| 目录操作与写控制 | [directories.rs](../src/sms/project_fs/directories.rs)、[writes/](../src/sms/project_fs/writes)；门面保留共享依赖和身份入口 | [API 契约](project-filesystem-api-zh.md) |
| 纯状态转换与完整锁集 | [write_session.rs](../src/sms/project_fs/write_session.rs)、[lock_plan.rs](../src/sms/project_fs/lock_plan.rs)、[domain_locks.rs](../src/sms/project_fs/domain_locks.rs)；不增加旁路上传或独立仓储 | [分层守卫](../tests/common/project_fs_layers.rs) |
| 原子元数据与恢复 | [repository/](../src/sms/project_fs/repository)；queries/paths、mutations/sessions/protections、publication 共用一个 KV 和屏障 | [索引](project-filesystem-indexes-zh.md)、[publication 测试](../src/sms/project_fs/repository/tests/publication_tests.rs) |
| Spearlet 字节、准入与 execution 清理 | [task_files/](../src/spearlet/task_files)；ExecutionFileOwner、WriteAdmission、LocalWriteSession、LocalWriteState 表达本地所有权，不是 SMS 持久状态 | [runtime 测试](../src/spearlet/task_files/tests.rs)、[native E2E](../tests/project_fs_daemon_integration.rs) |
| 浏览器传输生命周期 | [useProjectFsTransfer](../web-admin/src/features/projects/useProjectFsTransfer.ts)负责同 ID 重试/取消/卸载；[ProjectFsBrowser](../web-admin/src/features/projects/ProjectFsBrowser.tsx)负责元数据/渲染/翻译 | [hook 测试](../web-admin/src/features/projects/useProjectFsTransfer.test.ts)、[页面测试](../web-admin/src/features/projects/ProjectFsBrowser.test.tsx) |

测试专用 `test_support/`、`repository/tests/`、`*_tests.rs` 和前端 `*.test.*` 不是产品职责模块。[测试边界守卫](../tests/project_fs_test_boundaries.rs)检查注册与导入。原生 KV 访问仅归入 `repository/publication.rs`；健康状态下 publication 使用共享准入，不是 Project 级写互斥锁。

[分布式写设计](project-filesystem-distributed-write-zh.md)仍定义授权、锁顺序、pins 与终态历史。[B7 总账](project-filesystem-acceptance-2027-01-02-zh.md)将当前验证与未测覆盖率单独记录，不混同于职责保证。

## 自动检查的边界

本地和现有 PR 工作流执行 `make test` 时，都会运行下列检查：

- [Rust 检查](../tests/architecture_boundaries.rs) 验证 storage、Task 用例及执行 state/completion/outcome 中的直接路径和导入。Storage 不依赖 SMS 或 Spearlet，这些受检模块不能调用 HTTP/gRPC 适配器。检查不展开宏，也不分析传递依赖图。
- SMS 有两个明确的 Task 适配器：[transport](../src/sms/tasks/transport.rs) 映射协议结果，[placement](../src/sms/tasks/placement.rs) 发送远端提示，它们不是领域规则。RPC 测试夹具可使用传输类型。目前不需要临时生产豁免；不要通过扩大排除范围来接入新适配器。
- [Admin](../web-admin/source-boundaries.test.ts) 与 [Console](../web-console/source-boundaries.test.ts) 检查源码中的字面量导入及 CSS 导入。应用通过声明的导出使用共享 UI；共享包只使用本地源码和已声明的依赖。两端独立运行，只有测试可导入 [frontend-test](../frontend-test) 中的辅助函数。

定向检查：在仓库根执行 `bash scripts/cargo.sh test --no-default-features --features wasmi --test architecture_boundaries`，并在两个已安装依赖的应用目录分别执行 `npm test -- source-boundaries.test.ts`。文件体积是评审信号，不作为 CI 失败条件。

## 如何阅读早期文档

**现状：** 本表与[实施路线图](architecture-modularity-roadmap-zh.md)的逐阶段验收记录。**提案：** [设计文档](architecture-modularity-design-zh.md)解释取舍，不增加实现保证。**历史：** [旧 SMS 依赖方案](sms-dependency-lifecycle-design-zh.md)与[原始架构概述](project-architecture-overview-zh.md)不作为当前实现或配置依据。
