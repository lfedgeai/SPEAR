# AI Backend Provider 模型设计

## 已落地的身份与协议解耦

`ProviderName` 是开放字符串值对象，不是 enum，也不依赖厂商注册表。
去除首尾空白后，格式为 `[a-z0-9][a-z0-9._-]*`，不会静默改写大小写。
配置中的身份会保留到存储、assignment、运行时组装、上报和管理端投影。
每个 backend 必须显式提供身份，profile 不再推断厂商。

`ApiProfile` 选择已经实现的线协议。厂商 enum、厂商/profile 白名单、
`CanonicalBackendKind` 别名和 `BACKEND_FAMILY_*` 别名均已删除。
`LocalRuntimeKind` 从已校验的 profile 选择托管控制器，不使用品牌名。

llama.cpp supervisor 只返回就绪 endpoint。Assignment 物化时复制原始 spec，
仅更新 endpoint 与 placement 覆盖项，不制造厂商身份，也不将 profile 改写为
`chat_http`。本地 llama.cpp/vLLM profile 在获得 endpoint 后复用 chat HTTP
adapter；没有 endpoint 的声明不能组装为可调用 adapter。
vLLM 支持已经存在的外部 endpoint，托管进程编排仍未实现。
持久化前拒绝缺少 endpoint 或不支持的模式；assignment 在注册为 Ready 前
检查连通性与模型访问，endpoint 不可达或模型不存在时返回 Error。

### 共享领域类型

`BackendHosting`、`BackendDesiredState`、`BackendManagementMode` 和
`BackendOrigin` 只在 [ai_backend_lifecycle.rs](../src/ai_backend_lifecycle.rs)
定义一次，通过 [ai_backend_types.rs](../src/ai_backend_types.rs) 导出，
供 SMS 与 Spearlet 复用。[ai_backend_proto.rs](../src/ai_backend_proto.rs)
负责 wire 转换。旧 backend `Canonical*` 名称与 SMS 重复的 `*Model` enum
已删除，不提供别名。
推理 IR 的 `AiRequest`、`AiResponse` 和
`CanonicalError` 表示统一的 adapter 中间表示，保留其名称。

生命周期解析器对显式非法值返回错误。管理模式只接受 `sms_remote` 或
`sms_local`，不接受旧 `remote`/`local` 别名。
配置 origin 只有缺省时才默认 `static_config`；非法值在诊断上报中保持
unspecified，不能进入运行时组装。未知或 unspecified protobuf 生命周期值
转换失败。Admin 只解析一次身份，直接构建领域值，并在提供强类型视图前
拒绝非对象 metadata。

同一核心模型接受以下配置：

| provider_name | api_profile | operations | transports |
| --- | --- | --- | --- |
| qwen | chat_http | chat_completions | http |
| qwen | rt_asr_qwen_ws | speech_to_text | websocket |
| my-company-gateway | chat_http | chat_completions | http |
| my-company-asr-proxy | rt_asr_qwen_ws | speech_to_text | websocket |

新增复用已有协议的厂商只需配置。模板是可选便利，不是准入规则。
新增真实协议仍需实现 adapter/profile；新增托管运行时仍需实现 controller。
DeepSeek 和 TokenRhythm 预设分别使用 `deepseek`、`tokenrhythm` 身份，
同时复用 `chat_http`，均不需要新增厂商枚举变体。

### 边界契约

- 身份和协议只在 backend 上以 `provider_name`、`api_profile` 表达。
- 远端连接设置使用 `remote.config`，包含 `base_url`、`credential_ref`、
  `operations`、`features`、`transports`；没有嵌套厂商标签或品牌配置 enum。
- 本地结构化设置使用 `local.runtime` 和 `local.config`。
- 本地模型预检选择 `runtime`；远端预检携带 `provider_name`、`api_profile`。
- 远端预检响应共用一个 `result` 对象，携带未改写的身份/profile、phase、
  可选错误和状态字段、checks、`auth_valid`、`model_accessible`。
  不再需要按 provider 划分的 outcome enum。
- 不提供旧请求别名或双读双写兼容路径。
- 共享 `BackendSpec`、静态 `AiBackendConfig`、强类型视图与路由调试快照均使用
  `api_profile/provider_name`。路由过滤器 `Candidate` 使用 `api_profile`；
  静态配置不接受旧字段别名。
- Protobuf 字段编号保持不变，但源码/JSON 字段名已变更。需要重新生成客户端
  并更新 TOML 文件，不提供混合版本兼容路径。
- 前端协议/预设位于 `backendProfiles.ts`，本地控制器选择位于
  `local_models/runtime.rs`。Assignment 直接使用 `LocalRuntimeKind`，
  不再维护重复的选择器枚举。`KIND_*` 别名已删除。
- 凭据来源的 `kind = "env"` 和 protobuf Value 的 `kind` 属于独立概念，保持不变。
- 响应 `_backend`、semantic/transport/error capture 与 Rust SDK
  `BackendDebugView` 使用 `provider_name/api_profile`，不保留旧别名。
  原 `adapter_kind` 的值来自配置中的 profile，不是内部 adapter 枚举。
  共享 HTTP adapter 保留 `llamacpp`/`vllm` profile；stub 响应也保留配置中的
  厂商身份，不再制造 `stub` 厂商。Capture 分层共享同一元数据投影，
  adapter 的结构化错误不再被通用 host 错误工件覆盖。
  详见 [chat hostcall 契约](api/spear-hostcall/chat-completion-zh.md)。

[配置指南](llm-backends-configuration-zh.md) 提供当前示例。身份契约测试覆盖
新字段序列化、旧字段拒绝、protobuf 往返、维护配置的有效性、调试快照和过滤器候选。

### 校验证据

共享的 profile 能力校验会拒绝空值、未知值及不匹配的 operations/transports，
不再静默过滤未知项。Chat profile 接受 `chat_completions/http`，
实时 profile 接受 `speech_to_text/websocket`，测试 stub 额外支持 `memory`。
Assignment record/spec 的身份必须一致，hosting 约束仍然显式保留。

静态 `BackendInfo` 可用表示配置和 adapter 可组装，不代表已验证网络 endpoint
或音频转写。远端 assignment/preflight 额外进行协议专属探测：

- Chat HTTP：Bearer 鉴权的模型列表访问。
- Filetrans HTTP：仅验证上传权限，不上传音频、不宣称模型执行成功。
- Ollama HTTP：原生模型列表访问。
- Realtime ASR：复用 adapter 的 URL、headers 和会话初始化，要求 WebSocket
  upgrade 及 session-update 确认。不发送音频，会话接受不等于端到端转写质量验证。

WebSocket 探测总超时为 15 秒，frame/message 上限为 64 KiB。
未知 profile/check 明确失败。HTTP 模型列表不能验证 ASR WebSocket 会话。
本地 mock-server 测试不会使用真实厂商凭据或 endpoint。

编辑器使用相同的 operation/transport 约束，接受自定义厂商身份，
并在切换 hosting 时保留身份。
Guided 与 custom 编辑器复用能力校验。旧 HTTP 文件 ASR 模板因没有对应 adapter
而被移除；现在独立的 `asr_openai_http` / `asr_qwen_http` 模板提供文件转写。
通用 compatible gateway 模板要求填写自身厂商身份，
不默认宣称支持工具调用。vLLM 模板要求已有 endpoint，并生成
`mode=external_endpoint`；其网络/模型检查在 assignment reconciliation
阶段执行，不复用 llama.cpp 创建前的模型来源预检。

### 回归状态

- Backend 前端测试：53 项通过；应用 TypeScript 检查通过。
- Filetrans 集成测试：40 项通过（文件 HTTP 契约 8 项、FD 生命周期 6 项、
  Filetrans 流程 6 项、Admin model API 12 项、Admin preflight 8 项）。
  覆盖 execution 清理与阻塞读取并发，以及 Filetrans 开始计费任务提交后
  不可重试整个调用的边界。
  协议清理后还验证响应身份为 `asr_qwen_http`、拒绝已移除的长名称，
  并且不回退到音频聊天协议。
  之前的 registry/router-filter/llama.cpp 验收结果保留为历史证据。
- 响应身份补充验收：新增两项集成测试，覆盖自定义厂商身份在 chat HTTP、
  llama.cpp、vLLM、vLLM-compatible、Ollama，以及 stub 文本/工具响应中的保留；
  原有六项身份契约也通过。Rust SDK 测试 36 项通过（core 12 项、helper 24 项）。
  Hostcall 断言同时检查 guest、semantic、transport、error 字段，并防止错误工件重复写入。
- `cargo check --lib --tests` 通过，包括迁移后的 live-test 调用方。
- Wasmi 和 WasmEdge 均通过实际文件 ASR WASM ABI 执行测试，覆盖超限输入、
  缓冲区扩容、响应缓存和关闭后读取。WasmEdge 库与 Rust SDK 的
  `wasm32-wasip1` 目标编译通过。
- 串行 Rust 库测试（`--test-threads=1`）：841 项通过，1 项已有 task 删除状态
  测试失败（`test_deleting_task_preserves_status_on_runtime_updates`）。
  默认并行运行得到 800 项通过、42 项失败，多数源于凭据测试竞争修改进程全局
  `SMS_CREDENTIAL_MASTER_KEY`。两项问题均未修复；串行运行用于诊断，
  不代表默认测试集通过。
- 协议更名前的真实 Filetrans：`qwen_filetrans_temporary_upload_completes` 使用
  `qwen-audio-3.0-asr-flash-filetrans` 和北京原生 endpoint 通过；
  临时上传、提交、轮询和下载经新 FD API 返回非空文本。
- 之前的真实同步文件转写：OpenAI、Qwen 均通过
  `SPEAR_RUN_LIVE_TESTS=1 cargo test --test file_asr_live_tests -- --nocapture --test-threads=1`，
  将已有 PCM 夹具封装为 WAV，经 host API 发送并要求非空最终文本。
  仅模型列表预检成功不算该项验收。
  同步 Qwen adapter 现已移除；该结果仅为历史证据，不代表当前仍支持该协议。
- 之前的真实 OpenAI 与 Qwen 实时音频转写：使用
  `SPEAR_RUN_LIVE_TESTS=1 cargo test --test realtime_asr_live_tests -- --nocapture --test-threads=1`
  执行，两个 profile 测试均通过。两者都发送已有 PCM 夹具，并要求最终转写事件。
  显式开启 live 后，缺少配置/凭据会失败，仅有 partial text 不算成功。
  该证据覆盖配置中的 endpoint 和模型，不代表所有厂商部署或转写准确率。
- 未验证 Docker testcontainers 或真实 vLLM 托管进程启动；后者尚未实现。
- 浏览器已确认受支持的模板列表、vLLM endpoint 必填、自定义 gateway 身份必填，
  以及 File ASR 分类、Qwen Filetrans 模型和原生 endpoint 默认值。
  开发页面的后端数据 API 不可用，因此不宣称完成浏览器创建和持久化验证。

## 摘要

这份设计文档提出一个尽量小、但能长期维护的 AI backend 建模方式，把下面四件事明确拆开：

- 厂商身份，例如 `qwen`、`openai`
- 能力类型，例如 `chat_completions`、`speech_to_text`
- 传输方式，例如 `http`、`websocket`
- API profile，也就是 runtime 真正知道如何对接的协议形状

核心建议是：

- 边界层 `provider_name` 保持稳定字符串，内部使用已校验值对象
- 按所选 profile 校验 `operations` 和 `transports`
- 引入一个内部 `api_profile` enum 作为 runtime 分发依据
- 不再把厂商身份当成主要 dispatch key

这样可以避免 over engineering，同时解决当前 `Qwen` 既是：

- 某些场景下的 OpenAI-compatible chat provider
- 又是一个有自己 realtime ASR websocket 协议的 provider

## 当前问题

之前的实现中，`provider_family` 和 `backend kind` 混合承载了多层语义。

现状可以从这些文件看到：

- 已删除的 `CanonicalBackendProvider` enum 逐个枚举品牌。
- Profile 类型位于 [../src/ai_backend_types.rs](../src/ai_backend_types.rs)。
- `chat_http` 和 `rt_asr_qwen_ws` 都能服务任意合法 provider 身份。
- Typed config 和 Admin 现在共用协议中立的远端设置。

最关键的观察是：

`Qwen` 不只是一个厂商标签，它跨越了多种协议形状：

- OpenAI-compatible chat HTTP
- Qwen 专属 realtime ASR websocket

这意味着一个字段，例如 `provider_family`，无法同时优雅回答下面这些问题：

- 这个 backend 属于哪个厂商
- 它提供什么能力
- 它要求什么 transport
- runtime 应该走哪个协议适配器

## 设计目标

- 模型保持小而清晰
- 新增一个 OpenAI-compatible 厂商时，不要到处加 Rust enum 分支
- 对真正需要 `match` 的行为维度保留强类型
- 让 Qwen chat 和 Qwen realtime ASR 都能自然落位
- 尽量复用现有 runtime adapter
- 不引入 plugin system 或大型 registry framework

## 非目标

- 不做动态协议插件加载器
- 不做任意厂商 payload 的通用 schema 引擎
- 不把所有 provider 都压成一个巨大 free-form JSON blob

## 推荐模型

### 1. Provider Identity

在写入和读取边界上使用 `provider_name: String`。

例如：

- `openai`
- `qwen`
- `ollama`
- `vllm`
- `my-company-gateway`

这个字段只回答一个问题：

- 从产品和运维视角看，这个 backend 属于谁

它不应该是 runtime 的主 dispatch key。

### 2. Capability Set

用一个小 enum 集合表达 backend 提供的能力。

例如：

- `chat_completion`
- `speech_to_text`
- `text_to_speech`
- `embedding`

这个字段回答的是：

- 这个 backend 能做什么

当前阶段只需要非常少的值。

### 3. Transport Set

用一个小 enum 集合表达 backend 如何被访问。

例如：

- `http`
- `websocket`
- `webrtc`

这个字段回答的是：

- 调用方通过什么方式连接这个 backend

### 4. API Profile

引入一个内部 enum，表达 runtime 实际知道如何执行的 wire protocol 和请求响应形状。

已实现的远端 profile 标识符：

- `chat_http`
- `rt_asr_openai_ws`
- `rt_asr_qwen_ws`
- `ollama_chat`

这个字段回答的是：

- runtime 该走哪个 adapter 实现

这个字段应该继续保持强类型和 enum，因为代码必须在这里做明确分支。

## 为什么这个模型适合 Qwen

采用这个拆分后，Qwen 就不需要再被塞进一个全局 `family` 概念里。

### Qwen chat

- `provider_name = "qwen"`
- `operations = ["chat_completions"]`
- `transports = ["http"]`
- `api_profile = chat_http`

这表示：

- 厂商是 Qwen
- 能力是 chat
- transport 是 HTTP
- 协议形状是 OpenAI-compatible chat completions

### Qwen realtime ASR

- `provider_name = "qwen"`
- `operations = ["speech_to_text"]`
- `transports = ["websocket"]`
- `api_profile = rt_asr_qwen_ws`

这表示：

- 厂商还是 Qwen
- 能力是 realtime ASR
- transport 是 websocket
- 协议形状是 Qwen realtime ASR

这样就能很清楚地表达：

- Qwen 在某个能力上可以是 OpenAI-compatible
- 但在另一个能力上完全可以不是 OpenAI-compatible

## 当前实现状态

当前控制面实现已经开始按这套拆分稳定收口：

- Rust admin 读写 DTO 已经把边界字段切到 `provider_name` 和 `api_profile`，不再继续以旧的 `provider` 和 `backend_kind` 作为主语义。
- 所有合法 provider 名称都被接受，不依赖品牌。
- Web Admin 的编辑表单、详情页、guided template 和 template strategy 现在都以 `provider_name` 和 `api_profile` 作为 UI 主字段。
- 远端 profile 共用结构化 `remote.config`，backend 保存唯一的厂商身份。
- Web Admin 的 backend/model 详情展示也直接显示 `api_profile`，让前端展示和新的控制面边界模型保持一致。

这样可以让边界层继续保留品牌身份，同时让 runtime dispatch 仍然稳定地围绕协议形状来做。

## 为什么 `provider_name` 应该是字符串

在边界模型里，`provider_name` 应该是一个规范字符串，而不是强制 enum。

优点：

- 新增一个 OpenAI-compatible 厂商时，不需要到处修改 Rust enum
- admin UI 可以更轻松地增加新厂商模板
- 未知厂商仍然可以被存储、展示、做通用校验

这类做法很符合业界通用实践：厂商身份属于产品元数据，不一定是代码 dispatch 维度。

但不是所有东西都应该改成字符串。

## 哪些维度应该继续保持强类型

下面这些字段应该继续保持为小 enum：

- `capability`
- `transport`
- `api_profile`

这些才是真正的行为维度，runtime 必须在这里做 `match`。

如果一个新厂商复用了已有的 API profile，就不需要新增 runtime enum。

如果一个厂商引入了真正新的 wire protocol，那么新增一个 `api_profile` enum 分支是正确且必要的，这不是反模式。

## 对业界 Best Practice 的落地理解

业界里比较稳妥的做法通常都会拆开下面几层：

- vendor metadata
- capability metadata
- transport
- protocol adapter

最重要的一条经验是：

- dispatch 应该基于协议形状，而不是基于品牌名

品牌名适合用来做：

- template
- 默认值
- 文档
- credential 路由
- analytics

协议 profile 适合用来做：

- 请求编码
- 响应解码
- realtime event 处理
- transport 相关校验

## 推荐的最小数据形状

在 admin 和 config 边界上，可以收敛成：

```text
provider_name: string
capabilities: Capability[]
transports: Transport[]
api_profile: ApiProfile
endpoint:
  base_url: string
  model: string
  credential_ref?: string
```

如果要补充一些轻量元数据，也可以保持很小：

```text
provider_display_name?: string
provider_docs_slug?: string
```

这一步不需要引入大型 registry。

## 对本仓库的推荐改造

### A. 用 `provider_name` 取代边界层的 `provider_family`

在 admin write/read model 层：

- 把概念从 vendor family 改成 vendor identity
- 删除旧输入契约，不提供兼容别名

这个变更应该落在：

- admin DTO
- typed config view
- web-admin form payload

### B. 引入 `api_profile`

在内部用一个强类型 enum 做 runtime dispatch。

这样可以替代当前 `provider`、`backend kind`、`protocol family` 互相混用的情况。

runtime 应该主要基于 `api_profile` 做分发。

### C. 继续显式保留 `capabilities` 和 `transports`

不要从 `provider_name` 隐式推导所有东西。

例如：

- `provider_name = qwen` 不代表一定支持 `speech_to_text`
- `provider_name = qwen` 不代表一定使用 `websocket`

这些都应该明确写在 backend 模型里。

### D. `backend kind` 只在它仍有价值时保留

如果 `backend kind` 只是重复表达 `api_profile`，那就可以合并。

如果它仍然承载内部 adapter-family 语义，那就保留为纯内部字段，不要继续污染边界层模型。

关键是停止让“厂商身份”和“适配器身份”彼此打架。

## 实施状态与后续 Phase

### 当前状态

截至当前代码状态，这个模型已经完成了第一批高价值收口：

- Web Admin 创建/编辑主链路已经切到 `provider_name + api_profile`
- provider 身份已经开放，没有厂商 enum 或 `UnknownProvider` 分支
- backend 模板、表单默认值、详情页和 preflight 结果展示已经基本对齐新语义
- Web Admin profile helper 与预设模块不再使用 backend-family 命名
- SMS -> Spearlet 的 preflight 内链路和契约测试已经切到 `provider_name / api_profile`
- SMS record/read model 与共享运行时、配置字段均使用 `provider_name / api_profile`
- Spearlet remote preflight 按 API profile 分发，并在报告中保留厂商身份
- 节点侧 `BackendInfo` 上报纳入 typed-config 与 runtime assembly verification
- assembly 和 assignment 共用 profile/operation/transport 校验，record/spec 身份必须一致；不限制品牌/profile 组合

但这还不等于整个 AI backend provider 模型已经完成。当前剩余工作主要集中在：

- 真实厂商会话/音频验证，以及明确的 vLLM 生命周期支持范围
- 产品支持矩阵的剩余验证，而不是继续增加兼容别名

### Phase 1: 边界模型收口

目标：

- 在边界层建立 `provider_name + api_profile + capabilities + transports` 这套新语义

内容：

- 保留现有 runtime adapter
- 在 admin DTO、typed config view、web-admin payload 中引入 `provider_name`
- 在边界模型里引入 `api_profile`
- 使用 `ApiProfile`，不保留旧类型别名
- Qwen 和自定义身份通过同一值对象被接受

完成标准：

- Web Admin 创建/编辑请求不再依赖 `provider_family`
- admin read/write DTO 以 `provider_name / api_profile` 为主
- `Qwen chat` 与 `Qwen realtime ASR` 可以在新边界模型下被正确表达

状态：

- 已完成

### Phase 2: UI 与命名统一

目标：

- 让用户可见的 Web Admin 主链路和命名体系完全对齐新模型

内容：

- 迁移编辑器、模板、列表、详情页到 `provider_name / api_profile`
- 收口 `provider family / backend family` 的 helper、常量、默认值表与测试命名
- 更新用户向支持矩阵和 preflight 文档中的当前术语

完成标准：

- Web Admin 主页面不再把新字段映射回旧概念
- 新增代码不再继续扩散 `provider_family / backend_kind / backend family`
- 前端定向测试与类型检查稳定通过

状态：

- 已完成

### Phase 3: Preflight 内链路统一

目标：

- 让 SMS -> Spearlet 的 preflight 请求/响应都稳定使用 `provider_name / api_profile`

内容：

- 把节点侧 `/internal/ai/local-models/preflight` 请求收口到 `runtime`
- 把节点侧 `/internal/ai/backends/preflight` 请求收口到 `provider_name + api_profile`
- 使用共享结果结构，身份和 profile 仅作为数据
- 增加真正的 contract test，直接断言 SMS 发往 Spearlet 的 JSON 字段

完成标准：

- 节点侧 handler 不再解析 `provider / backend_kind`
- preflight 契约测试能阻止旧字段回流
- SMS 与 Spearlet 的 create-time preflight 语义完全一致

状态：

- 本地 mock 验证的契约与协议探测已完成；真实厂商测试仍归入 Phase 5

### Phase 4: Control Plane 核心模型收口

目标：

- 让 SMS 内部 domain / proto / read model 不再长期停留在旧术语上

内容：

- 迁移 `AiBackendRecord`、`AiBackendSpec`、`AiModelView` 的核心字段语义
- 收口 validator、proto conversion、repository、service 中的 `provider / backend_kind`
- 保持已删除的 `CanonicalBackendKind` 与 legacy family alias 不再回流
- 把 AI backend list / AI model view 的查询过滤条件也统一到 `provider_name`
- `BackendSpec`、静态配置、调试快照与过滤器候选使用规范字段
- 让节点上报给 SMS 的 `BackendInfo` 状态也基于新模型做 verification，而不是只依赖 credential 是否存在
- 让 assignment materialize 前先做统一 runtime eligibility verification，而不是先 preflight / reconcile 再暴露错误
- 合并 SMS 与 Spearlet 的 backend 生命周期类型，独立维护 wire 转换
- 删除 Admin 重复身份解析与非法 origin 默认回退
- 统一响应元数据、debug capture 与 Rust SDK 字段，多个 profile 复用 HTTP 实现时
  仍保留配置中的身份

完成标准：

- `provider_name / api_profile` 成为 control plane 内外一致的 canonical 术语
- 删除旧字段名，不增加兼容层
- AI Models read model 与 backend read model 语义一致

状态：

- 已完成：核心字段、共享生命周期类型与边界转换已统一，不保留旧名称别名。
  先前只完成字段迁移时的完成声明未覆盖重复领域类型；本阶段现已包含其删除。

### Phase 5: 能力闭环与文档收尾

目标：

- 完成模型层面的最后闭环，而不是继续停在“边界改名”

内容：

- 保留 vLLM 外部 endpoint 支持，明确报告托管进程编排尚未实现
- 补齐 Web Admin API contract tests、AI Models wire tests、preflight contract tests
- 删除未实现的 HTTP ASR 模板，要求通用 gateway 填写身份
- vLLM 进入 Ready 前必须通过网络/模型检查，不支持的进程启动明确失败
- 执行真实 OpenAI/Qwen 夹具音频测试，要求最终转写事件
- 更新面向当前行为的中英文文档，明确哪些 phase 已完成、哪些仍在迁移

完成标准：

- 新模型在输入、存储、运行时预检、读模型、前端消费、测试、文档中形成闭环
- 文档不再把未完成项描述成已完成能力
- 后续新增 provider 只需要沿 `provider_name + api_profile + capabilities + transports` 扩展

状态：

- 已完成范围仅限已实现的协议与实时夹具音频检查，不代表所有语音能力或部署验收完成。
  同步文件 ASR 已在 Phase 6 实现；Docker/浏览器生命周期验收归入 Phase 7。
  尚未解决的 task 删除状态回归也意味着全库不能宣称全绿。

### Phase 6: 非实时 ASR

状态：有界文件 ASR 已实现统一 FD 生命周期，OpenAI multipart 和 Qwen Filetrans
均有真实转写证据；部署验收仍独立归入 Phase 7。

已实现：

1. 独立 `asr_openai_http` 和 `asr_qwen_http` 协议。
   Qwen File ASR 模板使用 `qwen-audio-3.0-asr-flash-filetrans`、原生 `/api/v1`，
   自动临时上传、任务轮询和结果下载。
   `asr_qwen_http` 唯一选择 Filetrans，旧 Qwen 同步音频聊天实现及原长协议名
   均已删除，不保留别名，不根据模型名切换协议。
2. 可选的 `SpeechToTextPayload.audio`：调用方持有的 WAV/MP3/FLAC 字节，
   最大 6 MiB。实时请求省略该字段；不读取宿主路径、任意 URL 或对象引用。
3. 默认 120 秒、最长 30 分钟端到端截止时间；同步响应 1 MiB、
   Filetrans 下载 8 MiB 上限，不自动重定向或重试。
   外部资源 URL 使用公网 HTTPS 和固定 DNS 解析，不转发 API Key。
4. `asr_create/write/ctl/send/recv/close`、独立请求/响应 FD、epoll 就绪、
   规范错误、双引擎绑定与 Rust/C SDK；移除旧 `asr_transcribe` import。
   缓冲区扩容不重新提交工作。
   Rust SDK 的文件 ASR 仅暴露显式 FD 操作，已移除一站式阻塞封装；
   响应就绪、取消和清理由应用管理。
5. 关闭响应和 execution 清理会取消本地工作；复用的 WasmEdge scope
   也清理 ASR 描述符，不意味着已取消厂商云端任务。
6. Filetrans 预检仅验证上传权限，不宣称转写或模型执行成功。
   指定 Qwen 模型已通过 host API 完成真实 WAV 上传、任务执行与结果下载。

剩余边界：即使厂商允许更大文件，当前输入仍限 6 MiB；不支持持久化任务恢复、
云端取消、URL/对象输入或自动工件归档。Filetrans 返回结构化时间戳/说话人数据；
尚未验收真实准确率、说话人分离质量或长文件行为。
用法和验证步骤见[文件 ASR 契约](api/spear-hostcall/file-asr-zh.md)。

完成标准：调用方通过受支持的输入路径提交音频文件，获得非空最终转写；
非法音频、凭据错误、超时和不支持的能力组合都有明确且经过测试的结果。
仅会话建立或模型列表访问成功，不算文件 ASR 验收。

### Phase 7: 部署与回归验收

状态：待完成。

- 在 Docker 和已连接后端的浏览器中验证创建、placement、Ready、调用、禁用、
  删除的完整生命周期，并核对状态与运行时注册。
- 验证真实部署中的已有 vLLM endpoint 访问。vLLM 托管进程启动是独立暂缓能力，
  不是本次模型迁移的前置条件。
- 单独定位并解决 `test_deleting_task_preserves_status_on_runtime_updates`，
  不跳过测试，也不弱化其生命周期断言。
- 隔离凭据测试对环境变量的修改，避免默认并行测试竞争访问
  `SMS_CREDENTIAL_MASTER_KEY`。
- 在本文记录测试环境、覆盖的 profile 和剩余失败，不能将 mock 集成测试等同于部署验收。

## 这对 Qwen ASR 意味着什么

对于当前已实现的 Qwen 实时 ASR 路径：

1. 把 Qwen 当成普通厂商身份，`provider_name = "qwen"`
2. 选择已实现的 `api_profile = rt_asr_qwen_ws`
3. 明确 `operations = ["speech_to_text"]`
4. 明确 `transports = ["websocket"]`
5. 只有在 Qwen chat backend 显式选择 OpenAI chat profile 时，才复用 OpenAI-compatible chat 逻辑

这比把所有 Qwen 行为都塞进一个 `provider_family` 解释里更清晰。
非实时 Qwen ASR 由 Phase 6 的 `asr_qwen_http` 使用原生 Filetrans 实现，
不使用 `rt_asr_qwen_ws`。

## 为什么这不是 Over Engineering

这个方案没有引入：

- provider plugin
- schema interpreter
- code generation
- 动态协议加载器

它只是把当前产品里本来就已经存在的四个维度拆开：

- 厂商身份
- 能力类型
- transport
- 协议适配器

这是解释当前现实的最小正确模型。

## 命名建议

推荐命名：

- `provider_name`
- `capabilities`
- `transports`
- `api_profile`

不建议继续把 `provider_family` 当成主要产品概念，因为它现在同时混合了厂商身份和协议行为。

## 决策

采用下面这个模型：

- `provider_name` 用字符串
- `capabilities` 用 enum 集合
- `transports` 用 enum 集合
- `api_profile` 用 enum

runtime 用 `api_profile` 分发。
模板、默认值、文档和厂商身份用 `provider_name` 表达。

这样就能自然支持：

- Qwen chat over OpenAI-compatible HTTP
- Qwen realtime ASR over Qwen websocket
- 未来复用已有 profile 的新厂商
- 未来真正引入新协议的新厂商
