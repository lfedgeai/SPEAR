# 文件 ASR：FD 与 Epoll

## 协议

- `asr_openai_http`：multipart `POST {base_url}/audio/transcriptions`，返回 JSON。
  默认模型为 `gpt-transcribe`。
- `asr_qwen_http`：原生临时上传与异步 Filetrans，
  默认模型为 `qwen-audio-3.0-asr-flash-filetrans`。
- 两者都声明 `speech_to_text`、`http` 和 remote hosting。厂商身份可独立配置，
  不要求厂商名称白名单。
- OpenAI API base URL 包含 `/v1`，不包含具体操作路径。
- Filetrans 使用原生 `/api/v1` base URL，而不是 `/compatible-mode/v1`。
  保留结构化转写、句子时间戳和上游返回的说话人信息。
  尚不支持调用方提供音频 URL 或对象引用。

已核对的协议资料：OpenAI “Create transcription”，以及千问的临时上传与
Qwen-Audio-ASR-Filetrans HTTP 文档。`asr_qwen_http` 唯一对应 Filetrans。
旧的 Qwen 同步音频聊天实现已删除，不保留兼容别名，不根据模型名切换协议。

组装层与 adapter 入口统一使用协议级名称：

| API Profile | Runtime Adapter Kind | Backend 类型 | 模块 |
| --- | --- | --- | --- |
| `asr_openai_http` | `AsrOpenAiHttp` | `OpenAiAsrHttpBackend` | `asr_openai_http` |
| `asr_qwen_http` | `AsrQwenHttp` | `QwenAsrHttpBackend` | `asr_qwen_http` |

强类型参数使用 `QwenAsrHttpParameters`，预检使用 `preflight_qwen_asr_http`，
协议契约测试位于 `qwen_asr_http_contract_tests.rs`。
参数仍保留 Qwen 专属校验与协议序列化规则，guest JSON 字段仍为 `parameters`。
Filetrans 保留在官方模型 ID、具体工作流程描述、错误信息和流程专属测试名中。
`qwen_temporary_upload` helper 保留其明确的上传职责。
这些协议名称不限制 `provider_name`，也不引入通用任务框架。

## 执行模型

Guest 创建请求 FD、配置选项、分块追加音频，最后只发送一次。
`send` 在调度前绑定一个 backend，不等待网络完成便返回独立的响应 FD。
同步 HTTP 与厂商异步协议都使用相同的 guest 契约。

Qwen 流程为：`GET uploads?action=getPolicy&model=...` → 签名 multipart 上传 →
`POST services/audio/asr/transcription` → `GET tasks/{task_id}` → 下载结果。
提交设置 `X-DashScope-Async: enable` 与 `X-DashScope-OssResourceResolve: enable`。
上传和提交使用相同模型、账号，file 为最后一个表单字段。
PENDING/RUNNING 任务每 3 秒查询一次；顶层成功还必须检查文件子任务状态。
不增加持久化任务服务、兼容别名或自动重复提交。

## 输入与限制

`SpeechToTextPayload.audio` 包含调用方持有的字节和显式格式。
实时请求省略该字段，继续通过独立流发送音频。

- 支持 WAV、MP3、FLAC，大小为 1 字节至 6 MiB。本地校验基本格式签名，
  完整编解码校验由上游完成。
- 6 MiB 上限用于限制每个请求的音频缓冲，独立于厂商上传限制。
- Options JSON 最多 4096 字节；未知字段与不支持的格式明确失败。
- `timeout_ms` 范围为 1–1800000，默认 120000。上传、轮询和下载共用截止时间。
  同步上游响应体限制为 1 MiB；Filetrans 下载 JSON 限制为 8 MiB。
  最终 JSON 还包含拼接文本和身份信息。
- 不读取 guest 提供的路径或 URL，不跟随 HTTP 重定向。
  动态上传/结果地址必须为固定 DNS 解析结果的公网 HTTPS，显式配置的 backend
  origin 除外。OSS 和结果下载均不携带 API Key，上传还遵守凭证返回的大小限制。
  本路径不记录或归档音频字节、
  上游错误响应体。
- 凭据复用现有 resolver；显式指定但缺失/禁用的凭据明确失败，不自动重试请求。
  Filetrans 开始提交后，失败（包括轮询/下载 HTTP 错误）均设置 `retryable=false`，
  避免重试整个调用导致重复创建计费任务；提交前的错误保留原有可重试性。
- 关闭响应 FD 会取消本地 HTTP/轮询并唤醒阻塞读取。
  后台工作通过通知感知终止；同步读取仍保留 100 ms 终止检查。
  execution 清理时关闭已登记的描述符并取消被跟踪任务，包括复用的 WasmEdge scope。
  后台仅弱引用 FD 表，不延长 host 生命周期。
  这些操作不承诺取消已提交的云端任务，也不保证停止云端计费；不支持跨 execution 恢复任务。
- execution scope 结束后，新请求/响应分配返回 `-ECANCELED`；
  只有显式开始下一次执行才重新开放准入。
- 临时音频 48 小时后过期，上传凭证有独立有效期。
  最终 JSON 不暴露临时输入地址和结果下载地址。

## Hostcall ABI

内部使用与业务无关的 runtime 任务作用域和共享单结果响应存储。
AiEngine/adapter 调用及外部 filter 路由均为异步，engine 不自行 spawn。
参见[重构状态](../../ai-async-invocation-proposal-zh.md)。

所有指针均指向 guest 线性内存。ABI/输入失败返回负 errno，
成功则返回请求/响应 FD 或字节数；`ctl` 和 `close` 成功返回 0。
旧 `asr_transcribe` import 已移除，不保留别名。

```c
int32_t asr_create(void);
int32_t asr_write(int32_t request_fd, int32_t audio_ptr, int32_t audio_len);
int32_t asr_ctl(int32_t request_fd, int32_t cmd,
                int32_t options_ptr, int32_t options_len_ptr);
int32_t asr_send(int32_t request_fd, int32_t flags);
int32_t asr_recv(int32_t response_fd, int32_t out_ptr, int32_t out_len_ptr);
int32_t asr_close(int32_t fd);
```

选项：

```json
{"format":"wav","backend":"my-file-asr","timeout_ms":60000}
```

`format` 必填；`backend`、`model`、`timeout_ms` 可选。
Backend 配置的模型优先；未配置时使用请求模型。
路由显式要求 HTTP，绝不回退为实时 WebSocket ASR。
`ASR_CTL_SET_OPTIONS=1` 替换完整选项；`options_len_ptr` 指向 `u32` 字节数，
与已有 control ABI 一致。`send` flags 必须为 0。
可选 Filetrans `parameters` 支持 `channel_id`（0/1）、`diarization_enabled`、
`speaker_count`（2–100，需启用说话人分离）。带 Filetrans 参数时，路由排除同步 adapter。

- 请求 FD 在发送前、未写满时可写，累计超限返回 `-EFBIG`。
  非法选项或音频返回 `-EINVAL`，校验失败后仍可修改请求；
  已发送后 write/configure/send 返回 `-EALREADY`。
- 关闭已发送的请求 FD 不取消响应；两个描述符都应关闭。
- 响应初始为 pending。通用 `spear_fd_ctl` 控制 `O_NONBLOCK`：
  未完成时非阻塞 recv 返回 `-EAGAIN`，否则等待。
- 完成设置 `EPOLLIN`；失败设置 `EPOLLIN | EPOLLERR`，错误结果仍可读取。
  使用现有 `spear_epoll_*` imports，缓存结果保持可读。
- `asr_recv` 使用 `u32` 容量/所需大小，`-ENOSPC` 报告所需大小；
  扩容重读不会重复付费请求。
- 错误类型或已关闭 FD 返回 `-EBADF`；通用 close/close_all 同样取消 ASR 工作。

成功响应：

```json
{"text":"recognized speech","model":"gpt-transcribe","_backend":{"backend_name":"my-file-asr","provider_name":"my-gateway","api_profile":"asr_openai_http"}}
```

静音可合法返回空 `text`。最终文本缺失或非字符串属于非法上游响应，不算转写成功。
运行时路由或上游失败通过不含 `text` 的 `error` JSON 对象返回。
Host 边界保留规范错误码及可重试性，包括路由、超时和凭据错误。
非法调用输入在发送 HTTP 前返回 `-EINVAL`。

## Rust SDK

SDK 提供 `create/configure/write/send/recv/close`，不提供一站式阻塞转写封装。
调用方拥有两个 FD，并将响应接入已有事件循环。
已有 `epfd` 和音频字节时，提交并注册事件，不等待转写完成：

```rust
use spear_wasm::{asr, constants::*, epoll_ctl};

let request = asr::create()?;
let submitted = (|| {
    asr::configure(
        request,
        r#"{"format":"wav","backend":"my-file-asr","timeout_ms":60000}"#,
    )?;
    asr::write(request, audio_bytes)?;
    asr::send(request)
})();
let request_closed = asr::close(request);
let response = submitted?;
if let Err(error) = request_closed {
    let _ = asr::close(response);
    return Err(error);
}
if let Err(error) = epoll_ctl(
    epfd, SPEAR_EPOLL_CTL_ADD, response.raw(), SPEAR_EPOLLIN | SPEAR_EPOLLERR,
) {
    let _ = asr::close(response);
    return Err(error);
}
// Store response in application state, then return to the event loop.
// 将 response 保存到应用状态，然后返回事件循环。
```

在单一所有者的事件处理逻辑中，`event` 对应该响应时：

```rust
if event.fd == response.raw() && event.events & (SPEAR_EPOLLIN | SPEAR_EPOLLERR) != 0 {
    let received = asr::recv(response);
    let unregistered = epoll_ctl(epfd, SPEAR_EPOLL_CTL_DEL, response.raw(), 0);
    let closed = asr::close(response);
    // Release resources before propagating any read or cleanup error.
    // 在返回读取或清理错误前释放资源。
    let result_json = received?;
    unregistered?;
    closed?;
    // Inspect JSON error before consuming text.
    // 消费 text 前检查 JSON 中的 error。
}
```

完成后从应用状态移除响应。取消、事件循环失败和退出时，也必须注销并关闭
尚未完成的响应 FD。共享 epoll FD 由应用负责，在循环结束时关闭。
`recv` 保留有界缓冲区扩容能力，不会重新提交请求。
未设置 `O_NONBLOCK` 时，在就绪前调用 `recv` 仍会阻塞。
C guest 使用对应的六个 `sp_asr_*` 声明。

## 配置与验证

Web Admin 提供独立的 **OpenAI File ASR** 和 **Qwen File ASR** 模板；
Qwen 模板与 Custom 编辑器中的 `asr_qwen_http` 均选择 Filetrans。
自定义厂商可选择相同 profile。新增厂商预设不会改变普通聊天编辑器的默认协议。

OpenAI 文件预检检查模型列表，不发送音频。Qwen Filetrans 预检仅获取上传权限，不上传音频、
不宣称模型执行成功（`model_accessible=null`），显式请求 `model_access` 检查会被拒绝。
预检成功或 Ready 状态不等于转写成功。

```toml
[[spearlet.ai.backends]]
name = "qwen-filetrans"
provider_name = "qwen"
api_profile = "asr_qwen_http"
hosting = "remote"
base_url = "https://cn-beijing.maas.qianwenaiapi.com/api/v1"
model = "qwen-audio-3.0-asr-flash-filetrans"
credential_ref = "qwen-live"
ops = ["speech_to_text"]
transports = ["http"]
```

凭据引用必须存在于正常凭据配置中。
协议更名前，Filetrans 路径已通过 host API 完成真实 WAV 上传、任务执行和结果下载，
返回非空最终文本。这不代表长文件准确率或 Docker/浏览器部署验收完成。

```sh
cargo test --test file_asr_contract_tests --test file_asr_fd_tests --test qwen_asr_http_contract_tests
cargo test --lib file_transcription_abi
cargo test --no-default-features --features wasmedge --lib file_transcription_abi
SPEAR_RUN_LIVE_TESTS=1 cargo test --test file_asr_live_tests -- --nocapture --test-threads=1
```

Live tests 需要 `OPENAI_API_KEY` 和 `DASHSCOPE_API_KEY`。可选覆盖变量：
`FILE_ASR_OPENAI_BASE_URL`、`FILE_ASR_OPENAI_MODEL`、`FILE_ASR_QWEN_BASE_URL`、
`FILE_ASR_QWEN_MODEL`。显式请求 live tests 时，缺少凭据会失败；
普通测试不会访问付费服务。

另见[支持矩阵](../../backend-support-matrix-zh.md)与
[阶段状态](../../ai-backend-provider-model-design-zh.md)。
