# AI 部署验收

日期：2026-12-15。[English](ai-deployment-validation-en.md)。

## 隔离方式

用户已释放磁盘空间，构建前可用空间约为 87 GiB。验收使用 Compose 项目
`spear-acceptance-ayifhx`、镜像 `spear-sms:acceptance-ayifhx` 和
`spear-spearlet:acceptance-ayifhx`、独立数据卷及 Web Admin 端口 28082。
没有升级或修改现有 `spear-local` 部署。

首轮两个镜像均已从工作区成功构建。使用 Wasmi；
Spearlet 目标为 `runtime_with_node`，不含 llama.cpp。
这不是 Docker WasmEdge 或本地模型控制器验收。
Compose 的 AI TLS skip-verify 配置仍启用，因此部署结果不能证明生产 TLS 校验。

## 已完成检查

| 范围 | 证据 |
|---|---|
| 内嵌前端构建 | Web Admin 和 Web Console 均在 SMS 镜像内通过生产构建 |
| 前端回归 | Web Admin：26 个文件、113 项；Web Console：9 个文件、19 项，全部通过 |
| RustFS | 现有 Compose smoke 脚本通过上传、元数据/列表、精确下载、引用增减、pin 删除保护及删除检查 |
| 凭据持久化 | 创建假测试凭据，隔离 SMS 重启后仍存在，删除后不再列出 |
| Eager 任务删除 | 无活跃实例的任务删除后，详情与列表均不再返回该任务 |
| 浏览器 | 新 SMS 镜像提供 backend 列表和模板选择；Qwen File ASR 显示 `qwen-audio-3.0-asr-flash-filetrans` 与北京原生 `/api/v1` 地址，和实时模板分开展示 |
| 节点注册 | 新构建的 Spearlet 已向隔离 SMS 注册并在线 |

凭据持久化复用了现有 Compose E2E 脚本的断言目标，通过临时程序执行，
避免在镜像构建尚未结束时再次触发该脚本的构建步骤。
未输出真实 API 密钥，也未将其写入临时配置文件。

## 真实厂商

5 项显式启用的测试均实际执行、未跳过，使用当前 host/adapter 实现：

| 测试路径 | 结果 |
|---|---|
| OpenAI chat，`gpt-4o-mini` | 返回预期的 `pong` |
| OpenAI 文件 ASR，`gpt-4o-mini-transcribe` | 非空最终转写 |
| Qwen 文件 ASR，`qwen-audio-3.0-asr-flash-filetrans` | 临时上传、提交、轮询和结果下载完成，返回非空最终转写 |
| OpenAI realtime ASR | 真实 TTS 输入与非空转写；测试接受累计 delta 或完整转写 |
| Qwen realtime ASR | 夹具转写与 `session.finished` |

这些是宿主侧真实测试，不是容器内 guest 执行。
命令及默认同步语义见[异步实施状态](ai-async-invocation-proposal-zh.md)。

## 部署发现

首个远端 assignment 未进入 ready，状态为
`backend hosting must be local or remote`，而 record 本身为 remote。
原因是领域模型到 protobuf 的转换将运行时 `BackendSpec.hosting` 写死为零。

修复将 record 的强类型 hosting 显式传入 spec 转换，映射为运行时对应的
remote/local 枚举。不新增重复持久化状态，也不增加运行时兜底。
增强的 roundtrip 测试先以实际值 `0`、期望值 `1` 失败；
修复后 Wasmi 全库 860 项、WasmEdge 全库 848 项通过。
控制面 HTTP/preflight 集成测试共 20 项通过（模型管理 12 项、预检 8 项），均未跳过。
详见 [hosting 投影](ai-backend-unified-control-plane-design-zh.md#运行时-hosting-投影)。

## 部署复验

修复版 SMS 镜像已重新构建，仅替换了隔离 SMS 容器。
原先失败的 backend 在没有修改 record 或 placement 的情况下恢复为 `ready`。
以下 5 类 profile 随后均通过 assignment、operation/transport 上报及
SMS 到 Spearlet 的真实预检：

| Profile | 预检证据 |
|---|---|
| `chat_http` | OpenAI models 接口鉴权及模型访问 |
| `asr_openai_http` | OpenAI 转写模型访问，不提交音频 |
| `asr_qwen_http` | 临时上传授权，不以此声称模型执行成功 |
| `rt_asr_openai_ws` | 真实 WebSocket 会话配置得到确认 |
| `rt_asr_qwen_ws` | 真实 WebSocket 会话配置得到确认 |

未修改的 `examples/guests/prebuilt/chat_completion.wasm` 经对象 API 上传、注册为任务并同步调用。
归档输出包含非空真实模型响应，任务删除最终收敛到不存在。
临时验收程序首次在异步实例化完成前便发起调用；
修正后的程序先等待活跃实例，未改变运行时调度行为。

浏览器显示 6 条验收记录均为 `ready`（5 类 profile 加原有恢复记录）。
修复版 SMS 的 RustFS 与凭据重启持久化检查也已重跑并通过。

## 清理与边界

3 个验收容器、项目网络及 3 个数据卷均已移除。
镜像标签保留以便复用，原有 4 容器本地部署未受影响。
未执行全局镜像或构建缓存清理。

容器内 guest 验证覆盖同步 chat，不包含 guest 内的文件/实时转写；
文件/实时转写有上文独立的宿主侧真实证据。
浏览器检查覆盖 backend 列表、状态及模板流程，不等于完整语音 UI 或响应式布局验收。
Docker WasmEdge、本地模型控制器、生产 TLS 及独立的 guest/SDK 工具循环迁移，
均不属于本轮验收范围。
