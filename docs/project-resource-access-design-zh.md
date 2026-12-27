# Project 与资源访问设计

状态：P1 基础与 Project 共享只读文件已实现。execute 授权及 P4 仍为计划。[当前文件契约](./project-file-access-zh.md)取代本路线图早期的 Task 清单交集方案。

**当前文件行为：** Project 的 `ProjectFileBinding` 直接向现有与未来全部直属 Task 授权。不要求 `Task.files` 子集，也没有父子项目继承。`project_file` consumer 保护配置中的 Objects，文件授权阻止 Project 删除。下文的通用 `ProjectObjectGrant`、`ProjectAccessService`、execute/readiness 检查及 `project_object`/`task_file` consumers 仍是未来设计，不是已发布 API。

## 1. 核心决策

Project 是 task 的组织与资源使用授权边界；Task 声明需要使用的资源，不能自行扩大权限。授权与资源存储、运行调度、用户身份认证分离。

```text
Project
  |-- Subprojects（包含根项目在内最多 3 层）
  |-- Tasks（每个 task 必须且只能属于一个 project）
  |-- Object grants（首版：读取、作为 executable 使用）
  |-- AI backend grants（后续）
  `-- External MCP grants（后续）

文件访问 = Task 直属 Project 的当前绑定
```

例如 Project 绑定 A/B/C，其全部直属 Task 都能通过 MCP 与 hostcall 读取 A/B/C。新增 D 立即对现有与未来直属 Task 生效，其他 Project 的 Task 不获得权限。

## 2. 最小数据模型

| 实体 | 首版字段与职责 |
| --- | --- |
| `Project` | `project_id`、不可变的 `parent_project_id`（根项目为空）、`name`、`description`、创建/更新时间；使用服务端 UUID 标识。 |
| `Task.project_id` | 必填的强类型字段，创建后不可变；不通过 metadata、环境变量或 endpoint 推断。 |
| `ProjectObjectGrant` | `project_id`、`object_key`、允许的 object 操作集合。 |
| `ProjectFileBinding` | 已实现的只读 `{binding_id, path, object_key}`，由直属 Task 共享，无 Task 清单。 |

Object 操作首版仅定义 `read` 和 `execute`，两者互不隐含。`execute` 表示允许 runtime 获取该 object 作为任务可执行载荷，不是允许 guest 读任意字节；`read` 不表示可执行。两者都不授予修改、删除或再次授权权力。授权操作使用强类型，不接受未知操作或任意策略 JSON。

首先实现具体的 `ProjectObjectGrant`，不预建只有 object 一种实现的通用 Resource 插件层。未来 MCP/backend 保留各自实体与强类型授权，通过同一 Project 访问服务边界接入。厂商名称仍是开放字符串，不因为 Project 增加 provider enum。

Project 和 grants 由 runtime 使用同一个 metadata KV 创建仓储并注入服务。Task 仍在原 task repository 中，object 内容仍在 BlobStore 中；不为每个 project 创建一套 KV、bucket 或 backend。

## 3. 归属不等于授权

Task 由 Project 拥有；object、backend、MCP server 暂时保留现有独立资源身份。通过授权关系让一个资源可被多个 project 使用，不复制对象内容或 backend 实例。

首版由可信平台管理员管理 project 和资源授权。以后若增加成员自助上传、所有权或跨 project 分享，需要单独定义谁能授予权限；不得允许任意用户凭 resource ID 给自己的 project 加权限。

Project 使用权限、Project 成员管理权限和资源管理权限是三个不同问题。本提案只设计第一项及 task 归属，不声称提供完整多租户 IAM。资源使用者不自动获得 backend 密钥或 object 删除权限。

## 4. 计划中的通用资源授权

本节描述未来通用授权，尤其是 executable grants。当前文件读取直接由 `src/sms/project_files.rs` 经 `ProjectService` 执行授权。

在 SMS 增加小型 `ProjectAccessService`，复用 project/grant/task repositories。它只解析可信 task 所属 project 并判断具体资源操作，不执行文件 I/O，也不负责模型路由。

| 入口 | 必须执行的检查 |
| --- | --- |
| task 创建 | project 存在；调用者有创建权限；object executable 具备 `execute`；未来 files 具备 `read`。 |
| 新 execution/实例复用 | 执行依赖仍有授权；缓存 executable 不能跳过检查。 |
| executable 获取 | 校验 task 绑定和 project `execute` 后，允许基础设施读取对应载荷。 |
| core MCP files 与 Wasm fs | `TaskFileService` 调用同一访问服务，校验 path 绑定和当前 project `read`。 |
| project 资源列表/picker | 服务端按授权和用途过滤；UI 过滤不是安全边界。 |

runtime/服务端通过 task_id 解析 project_id；guest 和模型不能传入另一个 project 来改变作用域。API 中出现 project_id 只是请求定位，不是认证凭据。所有直接按 ID 查询、列表和写操作也必须检查调用者管理权限。

首版 object 使用路径在线检查 SMS 当前授权，不把可长期失效的授权副本放入 ArtifactSpec 或 FD。拒绝时使用明确的 access-denied 分类，readiness 区分“无权访问”“对象丢失”“存储不可用”。readiness 是诊断，不能替代实际访问检查。

原始 object 下载、任意 URI executable、WASI preopen、原生 process 文件和外部 MCP 都可能绕过 object 授权。原始接口保持可信基础设施专用，task 发起的下载必须经过 task/project 检查。URI/process/container 等非 object 来源首版仍是显式的平台管理员权限范围，不把它们宣称为 Project object 隔离；不可信部署应禁用不受控来源和网络旁路。文件提案中的部署隔离要求继续成立。

## 5. 计划中的通用授权变更

已实现文件以当前文件契约为准：Project 目录可修改，全部直属 Task 共享，过期 FD 绑定 ID 在重新授权后仍被拒绝。下方 Task 专属声明属于早期通用提案。

Project grants 可以修改，Task 创建后 project_id 和文件绑定首版不可修改。授权检查与 grant 变更必须有确定顺序：撤权成功返回之后开始的检查不得读取旧的允许状态；首版单写者 SMS 在共享协调边界内实现，不能只依赖最终一致的事件通知。

- 撤销 `read` 后，已有文件 FD 的下一次读取也被拒绝；FD 不是永久授权凭证。
- task 面向 guest 的文件列表只返回“声明且仍获授权”的文件；管理端详情保留完整声明并标记失效。
- 撤销 `execute` 后，禁止新 execution 和重新装载，即使 runtime 已缓存载荷。
- 已经获准的读取可能完成，已经交付的字节无法撤回；正在运行的 execution 默认不自动强杀。强制停止使用现有取消/终止能力，属于独立操作。
- 更新受影响 task 的 readiness；拒绝不依赖这个异步诊断更新是否已经完成。
- 未授权、project 缺失或授权存储不可用时 fail closed，无 global/default fallback。

不在首版加入强撤回已下载内容、全局即时终止或分布式租约机制。

## 6. 计划中的通用删除保护

已实现文件每个绑定使用一个 `project_file` consumer，不采用下方计划的 `project_object`/`task_file` 组合。文件生命周期协调边界与限制见当前文件契约。

Grant 回答“能否使用”，consumer 回答“哪些配置仍依赖它”。撤权不能自动删除 task、内容或 task consumer。

建议 project 中启用的 object grant 也作为声明依赖，维护 `project_object` consumer，避免管理员刚给项目配置的资源在还没有 task 时被删除。相同 `(project_id, object_key)` 只记录一条，无论有几个操作权限。

撤销最后一个操作时释放 project consumer；引用它的 `task_executable`/`task_file` consumer 仍保留，task 被标记不可用。只有所有 project/task 引用释放且其他保留条件满足，才允许删除 object。重新授权可以恢复访问，不需要伪造或重建 task。

当前 consumer 模型以 task 索引为主。增加 project consumer 时，应明确新增 project 归属索引与幂等同步方法，不能把 project ID 塞进 task_id。反向索引不作为权限来源。

创建 task、修改授权、创建 consumer 与删除 object 使用同一生命周期协调边界，并测试部分写失败和重启核对。现有 KV batch 不等于事务；单进程锁不提供多 SMS 写者保证。沿用文件提案的单写者先行、恢复完成前禁止删除的约束，不为 Project 另造一套锁框架。

删除 Project 默认使用 restrict：只要还有 task（包括 deleting）、子项目或后续的 object grants 就拒绝，先显式清理依赖，不级联删除共享资源。历史 execution/日志保留可信的 project_id 归属，不能因 task 删除而变成无作用域数据。

## 7. API、UI 与现有数据

建议最小管理接口：

| 接口范围 | 能力 |
| --- | --- |
| `/admin/api/projects` | 创建与列表。 |
| `/admin/api/projects/{project_id}` | 详情、名称/描述更新、受约束删除。 |
| `/admin/api/projects/{project_id}/objects` | 查看授权对象及允许操作。 |
| `/admin/api/projects/{project_id}/objects/{object_key}` | 幂等设置操作集合、撤销授权；只允许可信资源管理员。 |
| task API | 创建时必填 project_id，列表可按 project 过滤，返回值携带归属。 |

UI 先创建/选择 Project，在 Project 详情管理资源授权，再进入该 Project 创建 task。文件 picker 只显示 `read` 对象；executable picker 只显示 `execute` 且类型兼容的对象。Project 切换时清除不适用的表单选择，服务端仍需重新校验。

暂不修改 endpoint 的全局唯一性，也不靠 project 名拼接 task ID。现有调度仍按 task/instance 工作，Project 不是新的调度层。

现有 task 必须通过一次显式迁移指定 Project，并为已知 executable 引用建立最小 grants；或在用户确认后重建开发数据。缺少映射时阻止迁移/启动相关任务并报告，不自动建立拥有全部资源的 default project。迁移前输出待映射任务和授权差异，不能未经确认删除数据。

### P1 已实现契约

- `sms.ProjectService` 在现有可信 SMS gRPC 传输上提供创建、详情、列表、更新、删除。Web Admin 调用该服务，不创建另一份仓储。
- Project 使用 protobuf 编码，以 `project:record:{project_id}` 为键存放在 runtime 持有的 metadata KV 中。持久性取决于配置的 backend；`memory` 不支持跨进程重启保留数据。
- HTTP 创建返回 `201` 和 Project 对象；详情/更新返回对象；列表返回 `{projects, total_count, max_depth}`；删除返回 `{success: true}`。校验/不存在/依赖冲突分别返回 `400`/`404`/`409`。这些路由沿用现有管理员认证边界。
- 创建/更新接受 `name` 和可选 `description`。名称去除首尾空白后非空，最多 128 个 UTF-8 字节，不含控制字符；描述最多 4096 个 UTF-8 字节。ID 由服务端生成，为规范 UUID，不可编辑。
- Project 列表要求 `offset >= 0`，`limit` 为 0-200（0 表示 100），按 ID 排序。Task 列表接受可选的精确 `project_id`，在计数、排序和分页前过滤。省略时可信管理员可查看所有项目，不是租户授权检查。
- 两个任务创建 API 均要求 `project_id`；任务详情、列表和删除快照返回归属。快照更新拒绝修改已有归属。Endpoint 仍为全局唯一。
- 注册在 task 持久化完成前持有共享 Project 归属读锁；删除持有写锁并检查权威快照，包括 deleting task。这是单写者 SMS 协调，不是跨进程事务保证。
- `/projects` 左侧显示可折叠目录，右侧复用选中项目的 Task 流程（小屏上下排列）。选中状态保存在 `?project_id=...` 中；切换目录重置任务搜索、分页和打开的弹窗。仅列出直接归属的任务，不汇总后代任务。创建 Task 默认带入选中项目，仍允许显式选择其他项目。P2 前资源 picker 不按 grants 过滤。

### 项目树

只使用一个不可变父引用，不引入闭包表、物化路径、独立子树仓储或移动 API。SMS 硬编码 `MAX_PROJECT_DEPTH = 3`：根为第 1 层，子项目为第 2 层，孙项目为第 3 层。列表响应返回上限，UI 不重复定义策略。创建接受可选 `parent_project_id`；省略或空值表示根，非空时父项目必须存在。元数据更新不允许修改父项目；HTTP 拒绝更新请求中的未知父字段。

项目创建持有与删除相同的归属写锁，期间校验祖先链。父引用不可修改，ID 由服务端生成，所以受支持的写入不会形成环。创建第 4 层会在写入任何记录前返回 `FailedPrecondition` / HTTP `409`。已有平铺 Project 的父引用为空，继续作为根项目。

**只有空的叶项目可以删除。** 任意直接 Task（包括 deleting 状态）、直接子项目或文件绑定都会阻止删除。后代项目需要先清空各自任务与文件绑定，再从叶节点逐级删除，不提供级联删除。父项目即使没有直接 Task，只要仍有子项目就受到保护。

管理台收齐有界分页接口的全部页面后构建目录，以 ID 关联父子、不依赖分页顺序，同级按名称/ID 排序。目录不一致（缺父节点、重复 ID 或环）时显示可重试错误，不静默显示残缺树。本实现复用当前规模适中的管理目录，不引入大目录懒加载或事务快照分页。项目树不增加授权继承，也不扩大 Task 的精确 `project_id` 过滤范围。

创建子项目使用同一个接口：

```json
{"name":"Evaluation","parent_project_id":"<existing-parent-project-id>"}
```

回归覆盖第 3/4 层边界、父项目不存在、父引用持久化、子项目/Task 删除保护、创建/删除两种取锁顺序、HTTP 拒绝迁移父项目、多页目录、目录选择/折叠、直接任务过滤及任务表单归属默认值。

### 管理台样式一致性

目录、选中项目概览、加载/错误状态及空状态复用管理台共享 `Card` 的背景和间距。目录导航使用侧栏的选中/悬停颜色及可见键盘焦点，项目选择框复用既有输入框主题色值。元数据弹窗采用紧凑宽度、明确的字段间距和右对齐操作区，删除操作使用共享危险按钮样式。长项目名在概览中换行，在目录中截断并通过提示保留完整路径；编辑/删除按钮保留包含项目名的无障碍名称，避免可见按钮重复长名称。

共享 Task 列表的表头和数据行统一使用 14 格网格，匹配既有列跨度。在窄面板中，表格保持最小宽度并在卡片内部横向滚动，工具栏可换行而不挤压标题。独立 Tasks 页面和 Project 内的 Tasks 使用同一布局。

`DialogHeader` 与其他基础 UI 组件一样支持可选的 `className` 覆盖。Project 短弹窗使用普通标题，避免与首个字段重叠；其他弹窗保留既有的默认吸顶标题。

本次仅调整展示：项目层级、删除限制、分页、任务范围及资源授权均保持不变。验证复用现有 Project/Task 交互测试，并通过浏览器检查明暗主题显示。

请求体示例，先通过 `POST /admin/api/projects` 创建 Project：

```json
{"name":"Research","description":"Experiment tasks"}
```

将返回的 ID 用于 `POST /admin/api/tasks`（或 `/api/v1/tasks`）：

```json
{"project_id":"<returned-project-id>","name":"worker","endpoint":"worker","version":"v1","priority":"normal"}
```

### 升级门禁

P1 未提供迁移命令。SMS 启动恢复任务前检查每份持久化 task 的 Project；ID 缺失/无效或 Project 仓储不可用时停止启动，并报告相关 task ID。不会修改或删除记录。

已有部署需停止写入并备份 task 与 metadata KV；清点 task-to-project 映射并取得明确批准；实现并验证离线迁移，创建 Project 记录、设置各快照的强类型 ID，同时保留其他字段和索引；重启前验证每个 task 都能解析到有效 Project。运行态不可变更新 API 不是迁移 API。迁移准备好之前，不要将 P1 部署到旧任务数据上。可丢弃开发数据的重建同样需要明确批准。P2 将单独清点和迁移 grants，P1 不推断授权。

## 8. 后续资源接入

| 资源 | 授权边界与注意点 |
| --- | --- |
| Objects | 首版落地；`read` 与 `execute` 分离。 |
| AI backends | 以后按稳定 backend_id 授予调用权限，在候选筛选和最终调用前执行；默认模型和 fallback 也不得越权。操作能力检查与项目授权正交。 |
| 外部 MCP | 以后按 server_id 授予使用权限；现有 Task/session subset 只能进一步收窄，并在工具执行时检查。 |
| Credentials | 留在服务端作为 backend/MCP 的依赖；允许调用不等于允许读取 secret，不先做 guest 可见凭证资源。 |
| Core MCP | 系统内建入口不等于全部授权；files 查 object grant，mailbox 等领域需要自己的后续作用域设计。 |

尚未接入授权的资源必须明确标为“未由 Project 隔离”，不能因为 task 多了 project_id 就宣称全资源隔离完成。

## 9. 实施顺序与验收

P1 与 P2/P3 的只读部分已通过当前 Project 文件目录一并实现。完整 P2 尚未完成，文件读取不依赖未来的 executable 授权。

1. **P1：Project 基础（已实现）。** 模型、仓储、CRUD、task 强类型归属、筛选与详情，以及上述升级门禁。测试覆盖必填/不存在的 project、不可变归属、restrict 删除、并发注册/删除、分页前过滤、共享存储和 HTTP/UI 流程。未实现租户级跨项目查询授权；所有查询仍为可信管理员操作。
2. **P2：Object 授权。** grants、访问服务、executable 获取/复用实例执行检查、project consumers、撤权和 readiness、恢复核对。测试 read/execute 分离、猜测 ID、缓存不能绕过、并发撤权/创建/删除、存储失败拒绝。
3. **P3：文件访问（只读已实现）。** Project 配置、直属 Task 共享、MCP、共享 Wasm hostcall 与底层 SDK 绑定共用一条 SMS 授权路径。测试覆盖同项目共享、跨项目拒绝、已有 FD 撤权、动态授权及字节/游标行为。部署隔离、真实存储验收及更广泛故障/负载测试仍单独验收。
4. **P4：后续资源。** 逐个接入 AI backend、外部 MCP；各自先定义撤权/缓存行为并补所有 fallback 路径测试，再标记其隔离完成。

P1 单独完成仅代表归属管理，不代表资源隔离。多用户成员角色、组织树、策略 DSL、配额/计费、网络全隔离和跨项目继承不在首版范围内。

## 10. 相关文档

- [英文版](./project-resource-access-design-en.md)
- [基于 Project 授权的 task 文件访问](./task-file-access-design-zh.md)
- [已实现的 Project 文件访问](./project-file-access-zh.md)
- [对象安全删除](./object-safe-deletion-design-zh.md)
- [现有 MCP Task 子集设计](./mcp-task-subset-design-zh.md)
