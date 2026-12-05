# Web 管理页面使用指南

本文介绍当前 `spear-next` 管理页面的实际使用与交互细节，覆盖节点、文件、任务、AI backend 与相关控制面操作。

## 访问与鉴权

- 启用：运行 SMS 时添加 `--enable-web-admin --web-admin-addr 127.0.0.1:8081`
- 地址：`http://127.0.0.1:8081/admin`
- 管理 Token：
  - Nodes 页工具栏或 Settings 页输入 Token 并点击 `Apply`
  - Token 会写入 `localStorage('ADMIN_TOKEN')`

## 顶部设置

- 主题：暗/亮切换使用 Ant Design 主题算法，所有控件自动适配
- 时区：设置页选择后，页面所有时间按所选时区显示（包括任务与文件）

## 节点（Nodes）

- 列表支持搜索、按时间排序、分页与详情弹窗
- 搜索结果与完整列表共用同一套分页，名称或 metadata 命中过多时也可以继续翻页
- 节点列表的过滤、排序与分页已经下沉到 SMS `NodeService` gRPC 查询层，admin handler 只负责组装管理端视图，避免前端或 BFF 先全量拉取再本地切片。
- SSE：后端 `GET /admin/api/nodes/stream`，用于实时刷新统计与列表
- 工具栏：包含搜索框、排序选择、Admin Token 输入框与 `Apply Token` 按钮

## 对象（Objects）

- 选择文件：点击 `Choose files` 打开系统文件选择器（隐藏原生 `<input type="file">`，前端使用按钮触发）
- 上传：点击 `Upload` 将本地文件上传为对象；当前兼容模式下对象 key 由后端适配层生成
- 列表现在默认聚焦用户上传对象；execution capture artifacts 保留在 execution/captures 视图，不再回流到任务对象选择器
- 对象主列表现在复用对象 API 的 cursor 分页能力；搜索命中过多时也支持前后翻页
- 列表操作：
  - `Details`：进入对象详情页查看 metadata
  - `Download`：直接下载对象内容
  - `Pin / Unpin`：切换对象的删除保护状态
  - `Retain / Release`：调整对象引用计数
  - `Delete`：删除后立即刷新
- 页面默认展示 metadata，不在列表页直接展示对象内容
- 当对象被引用或已被 pin 时，前端会禁用删除按钮

## 任务创建（Tasks → Create Task）

- `Tasks` 主列表现在支持翻页，搜索后的结果集也会继续分页而不是只展示前若干条。
- `Tasks` 列表的搜索、排序与分页现在由 SMS `TaskService` gRPC 接口直接处理，Web Admin 只补充副本统计等管理视图字段，避免重复实现查询逻辑。
- 创建流程现在先进入 task template picker。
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
- `OpenAI API`、`DeepSeek API`、`TokenRhythm API`、`Other OpenAI Compatible` 和 `Qwen API` 现在都会为 `chat_http` 默认启用 `supports_tools`。
- `TokenRhythm API` 按 OpenAI-compatible 托管 endpoint 建模：
  - `base_url` 默认是 `https://tokenrhythm.studio/v1`
  - 运行时会继续拼接 `/chat/completions`，对应公开的 `https://tokenrhythm.studio/v1/chat/completions` 请求地址
  - 鉴权仍通过 `credential_ref` 走标准 `Authorization: Bearer <token>` 请求头
- `provider` 现在只表示 canonical family：
  - remote 编辑器中的 provider 选择器只暴露 `openai`、`qwen`、`ollama`
  - `DeepSeek API`、`TokenRhythm API` 和 `Other OpenAI Compatible` 只存在于 template picker，用来提供默认值而不是引入新的 provider family
- OpenAI-compatible 模板在创建/更新时会统一收敛到 canonical remote `openai` provider family
- OpenAI-compatible chat 模板现在会继承 canonical `openai` family 的默认值，因此 `supports_tools` 会默认开启；只有在明确确认某个 gateway 不支持 tool calling 时，才需要由操作员手动关闭。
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

## 常见问题

- 下拉长期悬浮：已移除强制 `open`，恢复默认交互
- Scheme 重置：当 URI 不包含 `://` 不再重置；对象资源统一使用对象引用，不再依赖 legacy 文件 URI
- 对象选择弹窗：支持按对象 key 过滤、分页浏览与快速选择

## 相关文档

- [web-admin-overview-zh.md](./web-admin-overview-zh.md) 说明当前页面与 API 结构
- [backend-support-matrix-zh.md](./backend-support-matrix-zh.md) 说明当前支持的 backend kind、provider 与 operation
- [ai-backend-unified-control-plane-design-zh.md](./ai-backend-unified-control-plane-design-zh.md) 说明 AI Backends / AI Models 背后的控制面模型
- [ui-tests-guide-zh.md](./ui-tests-guide-zh.md) 说明前端测试方式
- [ollama-discovery-zh.md](./ollama-discovery-zh.md) 说明 Ollama 发现逻辑
