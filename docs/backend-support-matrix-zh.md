# Backend Support Matrix

本文档描述 `spear` 当前代码里**已经落地**的 backend 能力矩阵。

目标是把三件事分开说明：

- IR / 协议层定义过哪些 operation
- 运行时内建 adapter 真正支持哪些 operation
- Web Admin 当前允许创建哪些 remote backend

这份矩阵只描述**当前已实现行为**，不把设计稿、历史预留字段或未来计划视为“已支持”。

## 设计原则

- `provider_name` 是开放身份，不是厂商白名单。任意合法身份都可以复用已实现的
  profile；下文组合只是预设示例，不是准入规则。
- `api_profile`表示 backend adapter 形态，例如 `chat_http`
- `operations` 表示该 backend 对外声明的能力，例如 `chat_completions`
- backend 能否参与路由，不只取决于 `operations` 是否能解析，还取决于该 `api_profile` 是否真的实现了这些 operation
- 装配层在注册前校验 profile、hosting、operations 和 transports 的一致性
- 静态可用不等于网络验证；realtime preflight 要求 WebSocket 会话确认，
  不声称已测试音频转写

## 当前内建支持矩阵

| API profile | Hosting | Transport | 当前支持的 operations | 说明 |
|---|---|---|---|---|
| `chat_http` | remote | `http` | `chat_completions` | OpenAI 与 Qwen 共享的 provider-neutral HTTP chat adapter |
| `asr_openai_http` | remote | `http` | `speech_to_text` | 同步 multipart 文件转写 |
| `asr_qwen_http` | remote | `http` | `speech_to_text` | 临时上传、Qwen 异步 Filetrans 与结构化结果下载 |
| `ollama_chat` | remote 或本地 endpoint | `http` | `chat_completions` | Ollama-compatible HTTP adapter |
| `rt_asr_openai_ws` | remote | `websocket` | `speech_to_text` | OpenAI 风格 realtime websocket ASR adapter |
| `rt_asr_qwen_ws` | remote | `websocket` | `speech_to_text` | Qwen realtime websocket ASR adapter |
| `llamacpp` | local | `http` | `chat_completions` | 节点本地托管 `llama-server` adapter |
| `vllm` / `vllm_openai_compatible` | local | `http` | `chat_completions` | 已存在的外部 endpoint；托管进程编排尚未实现 |
| `stub` | local / internal | in-process | `chat_completions` | 仅用于测试 / 开发，不是面向生产的 backend |

## Web Admin 当前创建能力

当前 Web Admin 提供 guided template 与 Custom Backend 编辑器：

- 远端模板使用共享 `remote.config`
- 本地模板选择 `local.runtime`，并使用 `local.config`
- Custom Backend 接受任意合法厂商身份
- Guided 和 custom 编辑器复用 profile 能力检查。通用 compatible gateway
  必须填写自身身份，不默认宣称支持工具调用。
- 独立文件 ASR 模板使用 `asr_openai_http` / `asr_qwen_http`；
  `chat_http + speech_to_text` 仍是非法组合。

### Remote

当前 remote 创建流支持的 `provider_name / api_profile` 组合：

| Hosting | Provider | API profile | 默认 / 常见 operations | 说明 |
|---|---|---|---|---|
| `remote` | `openai` | `chat_http` | `chat_completions` | 标准 OpenAI HTTP chat backend |
| `remote` | `openai` | `asr_openai_http` | `speech_to_text` | 文件 ASR，默认 `gpt-transcribe` |
| `remote` | `qwen` | `asr_qwen_http` | `speech_to_text` | Qwen File ASR 模板，默认 `qwen-audio-3.0-asr-flash-filetrans` |
| `remote` | `openai` | `rt_asr_openai_ws` | `speech_to_text` | 当前 realtime websocket ASR backend |
| `remote` | `qwen` | `chat_http` | `chat_completions` | 通过共享 HTTP chat adapter 访问 Qwen chat |
| `remote` | `qwen` | `rt_asr_qwen_ws` | `speech_to_text` | Qwen realtime websocket ASR backend |
| `remote` | `ollama` | `ollama_chat` | `chat_completions` | 指向外部 Ollama-compatible endpoint |

### Local

当前 local 创建流支持的 `provider_name / api_profile` 组合：

| Hosting | Provider | API profile | 当前能力 | 说明 |
|---|---|---|---|---|
| `local` | `llamacpp` | `llamacpp` | `chat_completions` | 节点本地 `llama-server` 管理模式 |
| `local` | `vllm` | `vllm` | 已有 endpoint | 必须填写 base URL，不启动进程 |

vLLM 模板写入 `local.runtime=vllm`、`local.config.mode=external_endpoint`
和 `spec.base_url`。Assignment reconciliation 在 Ready 前检查连通性和模型访问；
探测失败时上报 Error，不注册 backend。缺少 endpoint 或显式指定不支持的模式，
在持久化前拒绝。这不表示 llama.cpp 的模型来源预检支持 vLLM。

OpenAI 与 Qwen realtime profile 均通过真实 PCM 夹具转写测试，包括最终转写事件。
该证据独立于不发送音频的 preflight，不代表准确率或 Docker 部署已验收。
详见[设计验收证据](ai-backend-provider-model-design-zh.md#回归状态)。

同步 profile 和新增 Qwen Filetrans profile 均有通过 host API 完成真实 WAV 转写的证据。
统一使用请求/响应 FD 和 epoll，关闭/终止可取消本地工作。
输入仍限 WAV/MP3/FLAC、最大 6 MiB；默认截止时间 120 秒，可配置到 30 分钟。
Filetrans 预检只验证上传权限，不验证模型执行或转写。
云端任务取消、持久化恢复和 guest URL 输入仍未支持。
详见[文件 ASR hostcall 契约](api/spear-hostcall/file-asr-zh.md)。

也就是说，当前 Web Admin 不再只暴露 remote backend，而是已经把 local / remote 都纳入统一创建入口，并附带 placement 配置。

### Local llama.cpp 显式字段

对于 `local + llamacpp`，Web Admin 当前已显式暴露常用 runtime 参数，并在保存时自动写回 metadata：

- `model_url`
- `model_path`
- `skip_download`
- `download_timeout_s`
- `threads`
- `ctx_size`

## IR / 协议里已出现但当前未落地的 operation

下列 operation 仍可能存在于部分 IR、调试或 filter 协议代码里，但**当前没有任何内建 backend api_profile 对它们提供完整落地支持**：

- `embeddings`
- `image_generation`
- `text_to_speech`
- `realtime_voice`

其中：

- `realtime_voice` 当前已经不再接受为 `BackendSpec.operations` 的合法声明值
- 其余几个 operation 仍保留在 IR / 协议枚举里，主要是为了兼容已有抽象层与未来扩展，但当前没有内建 adapter 可直接执行

因此，判断“是否支持”时应以**运行时 adapter + api_profile-operation 校验**为准，而不是只看枚举里有没有这个名字。

## 当前推荐用法

- 如果要创建标准文本聊天 backend，使用：
  - `api_profile = chat_http`
  - `operations = ["chat_completions"]`
- 如果要创建 realtime ASR backend，使用：
  - `api_profile = rt_asr_openai_ws` 或 `rt_asr_qwen_ws`
  - `operations = ["speech_to_text"]`

## 不推荐的配置

以下配置在当前代码里不应再被视为有效运行时配置：

- `rt_asr_openai_ws` + `realtime`
- `rt_asr_openai_ws` + `realtime_voice`
- `rt_asr_qwen_ws` + `realtime`
- `rt_asr_qwen_ws` + `realtime_voice`
- `chat_http` + `speech_to_text`
- 任意 `api_profile` 声明一个该 adapter 并未实现的 operation

## 后续扩展建议

如果后续要正式支持新的 operation，建议按以下顺序推进：

1. 先落地对应 backend adapter 的实际实现
2. 再在装配层把该 operation 纳入该 `api_profile` 的支持矩阵
3. 最后再把它暴露到 Web Admin 的可选项中

不要反过来先把 operation 暴露给用户，否则很容易出现“UI 可选但运行时不可用”的伪能力。

## 相关当前文档

- [web-admin-overview-zh.md](./web-admin-overview-zh.md) 说明当前 Web Admin 页面与 API 范围
- [web-admin-ui-guide-zh.md](./web-admin-ui-guide-zh.md) 说明实际操作流程
- [ai-backend-unified-control-plane-design-zh.md](./ai-backend-unified-control-plane-design-zh.md) 说明 backend 标识、placement 与 status 背后的控制面模型
