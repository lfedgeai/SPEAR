# Web 管理页面使用指南

本文介绍当前 `spear-next` 管理页面的实际使用与交互细节，覆盖节点、文件、任务、AI backend 与相关控制面操作。

## 访问与鉴权

- 启用：运行 SMS 时添加 `--enable-web-admin --web-admin-addr 127.0.0.1:8081`
- 地址：`http://127.0.0.1:8081/admin`
- 管理 Token：
  - Nodes 页工具栏或 Settings 页输入 Token 并点击 `Apply`
  - Token 会写入 `localStorage('ADMIN_TOKEN')`

## 顶部设置

- 主题：暗/亮切换。
- 语言：顶栏和设置页均可选择跟随浏览器、简体中文或 English。切换即时生效且保留草稿，详见[界面语言偏好](ui-internationalization-zh.md)。语言不改变时区。

## 列表概况

- 资源列表在页面标题下使用紧凑的只读统计行，不再单独占用统计卡片，也不增加筛选入口。窄屏自动换行，复用现有主题与语言设置。
- Credentials 复用原响应中未筛选的分类计数，显示总计、已启用、已禁用；已禁用使用中性色而非错误色。Projects 统计现有完整目录，包含子项目。两者都不额外发起概况请求。
- Nodes、Tasks、Objects、MCP、AI Backends 和 AI Models 通过现有 API 仅请求一个条目，读取未筛选总数。搜索、分页和状态筛选不改变该总数；匹配结果数量仍留在列表内。
- 明确保留统计范围：项目任务不含子项目；Objects 仅包含 `user_uploaded`，不含 ProjectFS；本地和远程模型页保留对应 hosting 范围。切换后端视图时，总数在后端与模型视图之间切换。
- [ListSummary](../web-admin/src/features/shared/ListSummary.tsx) 只负责展示。[useListTotal](../web-admin/src/features/shared/useListTotal.ts) 在各资源查询族中缓存总数 15 秒，并在页面活跃期间每 15 秒刷新。API 调用、范围及刷新由页面管理；原资源缓存失效通知和成功的变更操作会刷新概况。
- 加载时显示 `...`；缺失、无效或失败的计数显示 `-`，不伪造为零。MCP 降级后仅含内建能力的部分目录，不作为完整总数。
- 高密度网格列表现在会保留一个最小内容宽度，在较窄视口下退回为横向滚动，避免元数据列互相挤压。对象目录还把更新时间放到操作按钮组上方，保证最密集的行布局依旧稳定。
- 窄屏下，执行历史、任务实例、MCP 和 AI 管理页的多列表格可以在表内左右滚动，查看最右侧的列；筛选器和分页保持原位。简短的键值详情表不强制设置最小宽度。
- Dashboard 保留概览卡片。Execution History 没有可靠总数，Task Instances 是逐步加载的详情视图，均不推算全局数量。只有已有可靠聚合数据时才展示状态细分。
- 在**实例健康状态**中，`终止中`要求心跳有效且未过期。`终止时心跳已过期`表示最后上报的状态是终止中，不代表已经终止。心跳缺失或时间来自未来则归为未知。展开任一终止分类，可按每页 20 条查看实例 ID、最后心跳并打开详情。任务的活跃实例列表仍不包含过期记录；查看明细不会删除记录或改变状态。
- [展示测试](../web-admin/src/features/shared/ListSummary.test.tsx)、[缓存测试](../web-admin/src/features/shared/useListTotal.test.tsx)及[页面集成测试](../web-admin/src/features/shared/ListSummaryPages.test.tsx)覆盖未知值、语言切换、范围隔离、搜索独立、刷新和部分目录。

## 节点（Nodes）

- 列表支持搜索、按时间排序、分页与详情弹窗
- 搜索结果与完整列表共用同一套分页，名称或 metadata 命中过多时也可以继续翻页
- 节点列表的过滤、排序与分页已经下沉到 SMS `NodeService` gRPC 查询层，admin handler 只负责组装管理端视图，避免前端或 BFF 先全量拉取再本地切片。
- SSE：后端 `GET /admin/api/nodes/stream`，用于实时刷新统计与列表
- 工具栏：包含搜索框、排序选择、Admin Token 输入框与 `Apply Token` 按钮

## 对象（Objects）

- 选择文件：点击 `Choose files` 打开系统文件选择器（隐藏原生 `<input type="file">`，前端使用按钮触发）
- 上传：点击 `Upload` 将本地文件上传为对象；当前兼容模式下对象 key 由后端适配层生成
- 列表现在默认显示全部 SPEAR 对象，并提供 `全部对象`、`上传对象`、`执行产物` 三个来源筛选，让运维可以直接把目录总数与 Dashboard 对齐，同时保留 execution/captures 作为执行产物的专用视图
- 摘要显示服务端统计的所选来源跨页总数。选择 `全部对象` 时，总数请求不限制来源。
- 对象主列表现在复用对象 API 的 cursor 分页能力；搜索命中过多时也支持前后翻页
- 列表操作：
  - `Details`：进入对象详情页查看 metadata
  - `Download`：直接下载对象内容
  - `Pin / Unpin`：切换对象的删除保护状态
  - `Retain / Release`：调整对象引用计数
  - `Delete`：删除后立即刷新
- 页面默认展示 metadata，不在列表页直接展示对象内容
- 当对象被引用或已被 pin 时，前端会禁用删除按钮

## 项目选择

- 已有项目但尚未选择时，内容区显示文件夹图标、“选择一个项目”标题、目录指引及次要创建按钮。
- 项目目录为空时，改为“创建第一个项目”与主要创建按钮。URL 中的 `project_id` 不存在时显示“未找到项目”，即使目录为空也优先保留这一含义。
- 两个创建入口共用原有根项目弹窗。显示引导不会自动选中项目或请求任务、文件资源；点击目录后只打开对应项目的内容。
- 加载和请求失败保留独立的加载、重试状态，不会被误报为空目录。
- 引导复用现有明暗主题和双语目录。在两栏布局断点以下，指引改为上方目录，而不是左侧。
- [ProjectEmptyState](../web-admin/src/features/projects/ProjectEmptyState.tsx) 只负责展示；[ProjectsPage](../web-admin/src/features/projects/ProjectsPage.tsx) 继续管理查询、URL 选择及变更操作，不引入额外状态存储或通用空状态框架。
- [页面测试](../web-admin/src/features/projects/ProjectsPage.test.tsx) 覆盖状态优先级、创建、选择、加载与重试、语言切换及无提前资源请求。

## 任务创建（Tasks → Create Task）

- `Tasks` 主列表现在支持翻页，搜索后的结果集也会继续分页而不是只展示前若干条。
- `Tasks` 列表的搜索、排序与分页现在由 SMS `TaskService` gRPC 接口直接处理，Web Admin 只补充副本统计等管理视图字段，避免重复实现查询逻辑。
- 选定模板后才打开新草稿，并请求创建表单所需的 MCP 目录。返回模板选择器会丢弃当前草稿；提交失败则保留输入和显式 MCP 选择，可直接重试。请求进行中，创建、返回和取消按钮均不可用。
- 当前提供的模板包括：
  - `Binary`
  - `Script`
  - `Container`
  - `WASM`
  - `Process`
  - 位于 `Advanced` 分组下的 `Custom`
- 模板选择器使用可滚动列表，模板变多时会通过 scrollbar 展示完整选项，而不会撑出视口。
- 当前弹窗已按区块组织：
  - `Basics`
  - `Executable`
  - `MCP tools`
  - `Advanced`
- 默认创建路径现在更精简：
  - `Basics` 只保留 `Name` 与 `Description`
  - routing 与 scheduling 先走默认值
  - `Endpoint` 默认由 `Name` 自动生成
- `Advanced` 统一承载控制面和运行时覆盖项：
  - `Endpoint`
  - `Version`
  - `Priority`
  - `Desired Replicas`
  - `Scheduling Strategy`
  - `Capabilities`
  - `Checksum`、`Args`、`Env` 等可执行运行时参数
- `Custom` 模板进入第二步后会默认展开 `Advanced`，因为它定位为偏专家向的手动组装入口。
- 长表单对话框统一采用：
  - sticky header
  - 可滚动 body
  - 固定 footer 操作区
- 可执行类型：`No Executable | Binary | Script | Container | WASM | Process`
- Executable Source：`object | s3 | minio | https`
- 选择对象资源：
  - 点击 `Choose Object` 打开对象选择弹窗
  - 点击 `Use` 将对象 key 带回表单
  - 选择器现在会按当前 task executable type 过滤对象，因此 capture artifact 与不兼容的对象类型不会再混在一起
  - 对象结果列表会固定在可滚动面板里，目录很长时也可以通过 scrollbar 连续浏览
- 提交任务时会写入结构化 `reference`，对象来源使用 `{ "kind": "object", "object_key": "<key>" }`
- 参数：`Capabilities`（逗号分隔）、`Args`（逗号分隔）、`Env`（每行 `key=value`）
- MCP 工具（可选）：
  - 可以为任务启用 MCP，并从 MCP registry 里选择该任务可见的 server
  - “默认启用” server 会映射到 `Task.config["mcp.default_enabled_server_ids"]`
  - “Allowed” server 会映射到 `Task.config["mcp.allowed_server_ids"]`，作为任务级上界

## Task 与 Instance 详情页

- `Task Detail` 页面现在新增 `Gateway sessions` 与 `Recent triggers` 两块运行时面板，统一通过 `/admin/api/tasks/{task_id}/gateway-*` 这组 Web Admin API 暴露，同时复用同一份 SMS gateway runtime handler 逻辑。
- 在多 listener 部署下，这两块面板现在会复用 SMS HTTP gateway 写路径使用的同一份进程级 `SessionTriggerStore`，因此 Console 创建的 endpoint session 也能稳定出现在 Web Admin 里。
- 选择某条 session 后，页面会展开一个内联 inspector，同屏展示聚合后的 session 快照与其关联 trigger outcome，方便运维直接定位 gateway admission 和 upstream 失败原因，而不必手工拼多条接口。
- 当有界的内存热读模型已经淘汰较老的 session/trigger 记录时，Task 详情页会显式展示 retention 提示，不再把热视图伪装成完整历史。
- `Instance Detail` 页面现在也会在 `recent executions` 已经发生 retention 裁剪时显示提示条，并提供跳转到 `Execution History` 的入口，以便查看更大范围的 task 级历史。

## MCP Servers

- `MCP` 页面现在通过一个 transport-aware 编辑器同时管理本地与远端 server。
- `Transport` 提供：
  - `Local Command`：用于基于 stdio 的本地子进程 server
  - `Remote HTTP`：用于通过 HTTP 或 HTTPS 访问的 `streamable_http` server
- `Local Command` 需要填写：
  - `command`
  - `args`
  - `cwd`
  - `env`
- `Remote HTTP` 需要填写：
  - `HTTP Endpoint`
  - 可选 `Headers`
  - 可选 `Auth Ref`，从共享 credentials 注册表中选择，用于解析 bearer token
- `Test Connection` 会基于当前表单值执行一次非持久化预览，并在保存前展示当前 `tools/list` 结果。
- `Save` 和 `Test Connection` 都会以 JSON payload 调用同一条管理端校验链路，这样预览与持久化阶段的 transport 校验语义保持一致。
- 对于远端 HTTP server，预览会执行与运行时一致的 MCP 握手：`initialize` -> `notifications/initialized` -> `tools/list`。
- 预览同时会带上自定义 `Headers` 与由 `Auth Ref` 解析出的 bearer auth，因此管理员可以在保存前验证需要鉴权的远端 MCP server。
- MCP 现在复用与 AI Backends 相同的共享 credential picker，因此 bearer auth 引用来自同一份共享控制面注册表，而不是手填自由文本。
- 列表页会统一展示标准化后的 transport 标签和一个 `target` 列：
  - stdio 行显示 command
  - 远端 HTTP 行显示 MCP endpoint URL
- 详情页会根据 transport 自动切换 `Stdio` 或 `HTTP` 摘要卡片。
- 列表页支持服务端搜索与分页；过滤结果过多时仍可继续翻页浏览，而不是先全量拉取后本地切片。

## AI Models

- AI Models 页面分为 `Local` 与 `Remote`
- 列表支持搜索与可用性筛选（available/unavailable）
- 点击某一行进入详情页，查看该模型在各节点上的实例分布与状态
- AI Models 现为只读聚合页。创建、编辑、placement、启停和删除动作统一在 `AI Backends` 中执行。
- Remote AI Models 页面提供跳转到共享 credentials 页的入口：`Credentials`

## AI Backends

- 这是 backend 定义与 placement 的控制面写入口。
- 共享 credentials 现在位于独立的顶层 `Credentials` 页面，而 `AI Backends` 聚焦于 backend 定义与 placement。
- 页面顶部可切换：
  - `Backends`
  - `Model Views`
- 创建入口统一为 `Add Backend`：
  - 第一步是 template picker
  - template picker 按 `Chat`、`ASR`、`Realtime ASR`、`Advanced` 分组
  - 常用模板第二步是精简向导，只展示最少必要字段
  - 只有 `Custom Backend` 才会打开完整编辑器
- backend 行内仍可继续编辑已有配置。

### Add Backend → Chat Templates

- 用于 OpenAI、DeepSeek、Qwen、Ollama 或其他外部 endpoint 类型的 adapter。
- Chat 模板选择器现在会优先展示 provider 专用预设，顺序为：
  - `OpenAI API`
  - `DeepSeek API`
  - `TokenRhythm API`
  - `Qwen API`
  - `Other OpenAI Compatible`
  - `Ollama Endpoint`
- 精简向导默认只展示：
  - `Display name`
  - `Model`
  - `Base URL`
- `Credential ref`（仅适用于需要凭据的模板）
- remote 模板默认放到 `All Nodes`，不在精简向导中展开完整 placement 配置。
- 两个编辑器的 **Model** 均可自由输入。OpenAI、DeepSeek 和 Qwen 会按所选 API profile 预填默认模型；可以选择候选项，也可以直接输入实际部署名。编辑已有 backend 时保留已保存的模型名。
- OpenAI 候选来自官方模型目录（`developers.openai.com/zh-Hans/api/docs/models/all`）。聊天默认 `gpt-6.2-sol`，只推荐支持 Chat Completions 且未弃用的通用文本模型。文件和实时转写均默认 `gpt-transcribe`。低延迟流式转写还可选 `gpt-live-transcribe` 和 `gpt-realtime-whisper`；模型不支持服务端 VAD 时，请使用手动分段。选择推荐项不会更改运行时配置。
- 通用网关、Ollama 和本地运行时的模型名取决于部署，创建时留空。候选项不是端点的实时清单，也不保证账号有权使用。扩展推荐时，只需更新 [modelPresets.ts](../web-admin/src/features/ai-backends/modelPresets.ts) 中对应的厂商和 profile 条目。
- `OpenAI API`、`DeepSeek API`、`TokenRhythm API`、`Other OpenAI Compatible` 和 `Qwen API` 现在都会为 `chat_http` 默认启用 `supports_tools`。
- `TokenRhythm API` 按 OpenAI-compatible 托管 endpoint 建模：
  - `chat_http` 默认预填 `neohorse-1.6-flash`。候选项取自 `tokenrhythm.studio/models` 文本分类中支持 OpenAI 聊天协议的模型，不含仅支持决策接口的模型；也可直接输入自定义模型 ID。
  - `base_url` 默认是 `https://tokenrhythm.studio/v1`
  - 运行时会继续拼接 `/chat/completions`，对应公开的 `https://tokenrhythm.studio/v1/chat/completions` 请求地址
  - 鉴权仍通过 `credential_ref` 走标准 `Authorization: Bearer <token>` 请求头
- `provider` 现在只表示 canonical family：
  - remote 编辑器中的 provider 选择器只暴露 `openai`、`qwen`、`ollama`
  - `DeepSeek API`、`TokenRhythm API` 和 `Other OpenAI Compatible` 只存在于 template picker，用来提供默认值而不是引入新的 provider family
- OpenAI-compatible 模板在创建/更新时会统一收敛到 canonical remote `openai` provider family
- OpenAI-compatible chat 模板现在会继承 canonical `openai` family 的默认值，因此 `supports_tools` 会默认开启；只有在明确确认某个 gateway 不支持 tool calling 时，才需要由操作员手动关闭。
- `Qwen API` 的 chat 模板现在默认预填：
  - `model = qwen4-max`
  - 聊天候选取自 `www.qianwenai.com/models` 北京地域（`cn-beijing`）的通用文本与代码目录，覆盖 Qwen 4、3.8、3.7 和 3.6 系列的通用模型，不含第三方、专用任务或即将下线的模型。其他模型 ID 仍可手动输入。
  - `base_url = https://cn-beijing.maas.qianwenaiapi.com/compatible-mode/v1`
- 当编辑已有的 OpenAI/Qwen chat backend 且其缺少 `supports_tools` 时，完整编辑器现在会显示一个可一键修复的提示，因为带工具的 cchat 会话否则可能会在模型路由前就被过滤掉。
- `qwen` 现已出现在 remote provider 选择器中：
  - chat / 多模态理解走 `chat_http`
  - realtime ASR 走 `rt_asr_qwen_ws`
- 对于 Qwen realtime ASR，Web Admin 会继续把 `base_url`、`credential_ref`、`operations` 和 `transports` 放在顶层 backend spec 中，以匹配当前 SMS admin API 的 payload 约定。
- 对于 `openai`、`qwen`、`ollama` 这类已支持的 remote provider，Web Admin 现在会在创建前执行节点侧 preflight。
- 这个 preflight 是从目标 SPEARlet 节点发起的，而不是从浏览器或 SMS 进程发起。
- 对于多节点 placement，默认策略是“创建前抽样严格验证 + 创建后通过 placement reconcile 做全量节点验证”。
- 如果抽样节点上的 endpoint 可达性、credential 验证或 model 访问失败，创建会立即终止，并返回节点侧错误。
- 对 Qwen realtime ASR 来说，需要把 `AI Backends` 页面或 backend status API 中的
  `status=ready` 且 `available=true` 视为控制面成功标志。如果 backend 仍停留在
  `error`，那么即使 UI 创建或编辑本身成功，运行时执行阶段仍可能退化成
  `no candidate backend`。

### Add Backend → Realtime ASR Templates

- 用于低延迟语音识别 backend，例如：
  - `OpenAI Realtime ASR`
  - `Qwen Realtime ASR`
- 这些模板会明确区别于普通 chat backend：
  - 默认 `operation` 为 `speech_to_text`
  - 默认 `transport` 为 `websocket`
  - 默认模型也会切换到 realtime ASR 对应模型
- guided 向导仍然只展示最少必要字段：
  - `Display name`
  - `Model`
  - `Base URL`
  - `Credential ref`

### Add Backend → Local Chat Templates

- 用于 `llamacpp`、`vllm` 等节点本地 runtime。
- 精简向导默认是 `Single Node`，并要求选择目标节点。
- 对于 `local + llamacpp`，UI 已直接暴露常用 runtime 字段，不再要求手写 JSON：
  - `Model URL`
  - `Model Path`
- 当使用 `Model URL` 时，Web Admin 现在会在创建前执行一次节点侧 preflight。
- 这个 preflight 是从目标节点发起的，而不是从浏览器或 SMS 进程发起。
- 如果目标节点无法访问该 URL，则创建会立即失败，并直接返回节点侧错误。

### Add Backend → Custom Backend

- 当模板向导不够用时，选择 `Custom Backend`。
- 这个入口会打开原有完整编辑器，适用于：
  - 自定义 provider / backend family
  - 手动 placement 策略
  - labels / metadata
  - operations / features / transports
  - 其他高级运行时细节

### Add Backend → ASR Templates

- 用于非实时 speech-to-text backend，例如：
  - `OpenAI ASR`
  - `Qwen ASR`
- 这些模板与 realtime ASR 分开，默认走标准 HTTP 请求路径，而不是 websocket。
- guided 向导会保留最少必要字段：
  - `Display name`
  - `Model`
  - `Base URL`
  - `Credential ref`
- 默认 `operation` 会切换为 `speech_to_text`，方便后续继续扩批处理转写或文件转写 backend。

### Placement

- backend 创建时即可配置 placement。
- 当前支持：
  - `All Nodes`
  - `Single Node`
  - `Selected Nodes`
- `All Nodes` 默认不会在创建前同步阻塞验证每一个节点，而是最多抽样 3 个节点做严格预检，剩余节点交给 assignment controller 在创建后异步完成验证。
- 还支持每条 placement 的 override：
  - `Weight override`
  - `Priority override`

### Backend 详情页

- 详情页可查看：
  - backend 摘要
  - placements
  - node status
  - read model views

## Credentials

- `Credentials` 顶层列表支持服务端过滤与分页浏览；名字/类型/描述命中过多时会继续按页请求，而不是一次性拉全量。
- 入口：顶层 `Credentials`
- 用于创建、轮换、禁用和删除可被 AI Backends 与 MCP servers 复用的 secret 引用
- Credentials 现作为共享控制面资源管理，不再挂在 AI Models 目录下，也不再隐藏在 AI Backends 子菜单中

## Execution History

- `Execution History` 现在支持基于当前 filter 的 cursor 翻页，筛选后的结果集也可以持续前后翻页查看。
- 复选框仅选择当前页的终态记录（`completed`、`failed`、`cancelled`、`timeout`）。表头支持半选态，运行中记录不可选；选择记录与打开执行详情相互独立。
- 选中记录后，列表标题原位替换为紧凑操作栏，显示数量、仅当前页、清空选择和删除。翻页、修改每页条数、应用/清空筛选或跳转至其他筛选 URL 都会清空选择，不支持跨页“选择全部筛选结果”。
- 确认弹窗列出准确目标，键盘默认焦点在取消按钮。删除会永久清理执行归档记录、日志、captures、产物及其索引，但不会删除 Task、实例或 ProjectFS 文件；操作不可撤销。请求进行中禁止重复提交和改变列表范围。
- 结果持续显示，直到主动关闭或列表范围改变。成功行从列表移除，失败行保留服务端原始错误，可再次确认并仅重试失败项。网络错误显示为结果未知，不声称服务端没有执行删除。清理不是原子事务，失败前可能已移除部分关联数据，重试会继续同一幂等清理链路。删除后页的全部记录后仍可通过分页返回。
- `POST /admin/api/executions/batch-delete` 接收 `{"execution_ids":["id-1","id-2"]}`，返回 `{ "success": boolean, "results": [...] }`，按请求顺序为每个标识符返回既有单条删除响应。每批接受 1–100 个唯一、非空、无首尾空白且各不超过 256 bytes 的标识符，请求体上限为 64 KiB；开始删除前会校验整个请求。
- [批量处理器](../src/sms/web_admin/execution_delete.rs) 以最多 4 路并发调用既有单条删除处理器和 SMS 清理链路。各项沿用服务端终态校验，已不存在的记录视为幂等成功；单项失败不取消其他项，整体成功只表示所有项成功，不代表事务原子性。单条删除接口保持不变，不引入 Group 实体、protobuf 变更或新依赖。
- 页面局部状态集中在 [useExecutionDeletion](../web-admin/src/features/executions/useExecutionDeletion.ts) 中；表格按需启用选择功能，确认弹窗和持续结果由独立组件负责。回归测试包括：[UI 交互](../web-admin/src/features/executions/ExecutionHistoryBatch.test.tsx)、[API 序列化](../web-admin/src/api/control.test.ts) 和 [HTTP/RPC 清理链路](../src/sms/web_admin/execution_delete/tests.rs)。

## 常见问题

- 下拉长期悬浮：已移除强制 `open`，恢复默认交互
- Scheme 重置：当 URI 不包含 `://` 不再重置；对象资源统一使用对象引用，不再依赖 legacy 文件 URI
- 对象选择弹窗：支持按对象 key 过滤、分页浏览与快速选择
- 对象上传后现在会同时失效对象目录与任务可执行对象选择器缓存，并且重新打开选择弹窗时会强制刷新，因此新上传的 WASM 对象会立刻出现，不再需要等之前的五秒缓存窗口自然过期
- 已新增 `web-admin/src/features/objects/ObjectsPage.test.tsx` 回归测试，覆盖“对象上传后，已经打开的可执行对象选择弹窗也会立刻刷新到新 WASM 列表”的场景

## 共享外观

Admin 与 Console 的色板现统一来自
[共享主题](../packages/web-ui/src/theme.css)：低饱和绿色操作、柔和浅色表面、
炭灰深色表面。Console 不再局部覆盖这些语义颜色。字体排版和主题选择
保持共享，各自页面布局保持独立。后续应集中修改语义 token，
而不是在页面 CSS 中另行覆盖。

按钮、输入框、选择器和多行文本框复用共享基础控件。标准控件高 36px，
紧凑按钮高 32px，粗指针设备上的控件高 44px，控件圆角为 6px、字号为 14px。
纯图标按钮遵循相同密度。Console 按钮包装只提供局部 class 标记，不再维护另一套尺寸。
原生表单属性、焦点样式、禁用状态及 ref 保持可用。
密度 token 与色板选择器分离，避免明暗主题的选择器优先级覆盖粗指针尺寸。
浏览器检查覆盖两个应用的明暗主题、桌面宽度和窄屏触控宽度。

Console 运行时详情使用
[请求隔离状态](../web-console/src/hooks/useInspectorRuntime.ts)。
任务、endpoint 或连接状态变化后立即隐藏过期结果，迟到响应不能覆盖新选择。
加载状态根据请求身份派生，不再在 effect 内同步重置状态；这不是任务缓存。

## 相关文档

- [web-admin-overview-zh.md](./web-admin-overview-zh.md) 说明当前页面与 API 结构
- [backend-support-matrix-zh.md](./backend-support-matrix-zh.md) 说明当前支持的 backend kind、provider 与 operation
- [ai-backend-unified-control-plane-design-zh.md](./ai-backend-unified-control-plane-design-zh.md) 说明 AI Backends / AI Models 背后的控制面模型
- [ui-tests-guide-zh.md](./ui-tests-guide-zh.md) 说明前端测试方式
- 修改测试后，同时运行 `make web-admin-build` 和 `make web-admin-test`。构建目标会在打包前使用独立的 TypeScript 项目分别检查浏览器代码和 Vitest 文件；测试目标负责执行断言。
- [ollama-discovery-zh.md](./ollama-discovery-zh.md) 说明 Ollama 发现逻辑
