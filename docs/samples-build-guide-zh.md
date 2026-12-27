# WASM Guest 示例构建指南

运行 `make guest-examples`（或 `make samples`）进行本地构建。无需编译即可上传试用[随仓二进制](../examples/guests/prebuilt/)。`make check-guest-prebuilt` 重新构建并逐字节比较；编译器版本或嵌入路径也可能导致差异。只有 `make refresh-guest-prebuilt` 才会将构建结果复制到随仓目录。检查或更新完整集合时请使用默认构建配置。

## 目录结构
- 源码：`examples/guests/c/hello.c`
- 源码：`examples/guests/c/chat_completion.c`（Chat Completions 示例）
- 源码：`examples/guests/c/mic_rtasr.c`（实时麦克风→实时ASR示例）
- 源码：`examples/guests/c/user_stream_echo.c`（双向 user stream echo 示例）
- 源码：`examples/guests/c/user_stream_voice_chat.c`（Console 按住说话：语音→转写→对话 示例）
- 源码：`examples/guests/c/user_stream_live_caption.c`（Console 语音上行→RTASR 增量字幕 示例）
- 源码：`examples/guests/js/chat_completion/src/main.rs`（Boa JS runner 编译为 WASM；内部执行 `entry.mjs` → Chat Completion）
- 源码：`examples/guests/js/chat_completion_tool_sum/src/main.rs`（Boa JS runner 编译为 WASM；内部执行 `entry.mjs` → tool calling）
- 源码：`examples/guests/js/router_filter_keyword/src/main.rs`（Boa JS runner 编译为 WASM；内部执行 `entry.mjs` → Router 关键词过滤）
- 源码：`examples/guests/js/user_stream_echo/src/main.rs`（Boa JS runner 编译为 WASM；内部执行 `entry.mjs` → 双向 user stream echo）
- 源码：`examples/guests/js/user_stream_chat_completion/src/main.rs`（Boa JS runner 编译为 WASM；内部执行 `entry.mjs` → user stream 用户输入 → Chat Completion）
- 源码：`examples/guests/js/user_stream_live_caption/src/main.rs`（Boa JS runner 编译为 WASM；内部执行 `entry.mjs` → 语音上行 → RTASR 实时字幕）
- 源码：`examples/guests/js/user_stream_voice_chat/src/main.rs`（Boa JS runner 编译为 WASM；内部执行 `entry.mjs` → 语音上行 → RTASR 转写 → Chat Completion）
- 源码：`examples/guests/rust/user_stream_chat_completion/src/main.rs`（Rust guest SDK 编译为 WASM；运行模块化、epoll 驱动且带有界多轮 transcript 重放的交互式文本对话状态机）
- 源码：`examples/guests/rust/user_stream_live_caption/src/main.rs`（Rust guest SDK 编译为 WASM；运行模块化、epoll 驱动的实时字幕状态机）
- 源码：`examples/guests/rust/user_stream_voice_chat/src/main.rs`（Rust guest SDK 编译为 WASM；运行模块化、epoll 驱动的语音对话状态机）
- 共享 SDK helper crate：`sdk/rust/crates/spear-wasm-helper/src/lib.rs`（承载 Rust-first 示例共享的 user stream 状态、SSF 解析、RTASR 事件解析，以及 RTASR 基础会话骨架）
- 产物：`target/guest-examples/hello.wasm`
  - WASM-JS 产物：`target/guest-examples/js/js-*.wasm`
  - WASM-Rust 产物：`target/guest-examples/rust/*.wasm`

## mic_rtasr 示例运行前提

- 需要宿主二进制启用 `mic-device`（否则 `source=device` 会失败）
- 需要宿主配置可用的 realtime ASR backend（例如 `rt_asr_openai_ws`）以及对应 API Key
- 默认使用 backend 名称 `openai-realtime-asr`，可在构建时通过 `-DSP_RTASR_BACKEND=\"...\"` 覆盖

说明：`mic_rtasr` 示例默认使用 `server_vad` 做分段（按静音切分）。

建议配置方式：

- Spearlet 配置示例：`config/spearlet/config.toml`（包含 realtime ASR backend 示例）
- 运行前设置环境变量：`OPENAI_REALTIME_API_KEY`

运行方式：构建 `target/guest-examples/mic_rtasr.wasm` 后，将其作为 WASM 可执行文件上传并创建任务运行（具体上传/创建任务流程见 `docs/api-usage-guide-zh.md`）。

## chat_completion 示例

- 默认使用 `SP_MODEL`（默认 `gpt-4o-mini`）作为请求模型
- 可选：构建时定义 `SP_ROUTE_OLLAMA_GEMMA3`，会将 `model` 切换为 `SP_OLLAMA_GEMMA3_MODEL`（默认 `gemma3:1b`）
- 响应 JSON 会附带 `_spear.backend`（最终路由到的 backend 名称）与 `_spear.model`（请求模型）；示例会打印 `debug_backend=...`

## 构建命令
- 运行：`make guest-examples`
- 编译器优先级：
  - 优先使用 `zig`：`zig cc -target wasm32-wasi`
  - 备选 `clang`：需要设置 `WASI_SYSROOT` 指向 WASI SDK 的 sysroot

WASM-JS 示例：
- 通过 `cargo build --release --target wasm32-wasip1` 构建
- 可通过 Makefile 变量控制：
  - `BUILD_JS_SAMPLES=0` 跳过 WASM-JS 示例构建
  - `JS_SAMPLES="chat_completion chat_completion_tool_sum router_filter_keyword user_stream_echo user_stream_chat_completion user_stream_live_caption user_stream_voice_chat"` 指定要构建的示例列表
  - `JS_WASM_PREFIX="js-"` 配置 JS 产物文件名前缀（默认 `js-`）

WASM-Rust 示例：
- 通过 `cargo build --release --target wasm32-wasip1` 构建
- Rust chat 类 sample 现统一复用 `spear-wasm-helper::chat_response`，保证用户可见回复提取与未来 `tool_calls` 读取在各 sample 间保持一致
- 可通过 Makefile 变量控制：
  - `BUILD_RUST_SAMPLES=0` 跳过 WASM-Rust 示例构建
  - `RUST_SAMPLES="user_stream_chat_completion user_stream_live_caption user_stream_voice_chat"` 指定要构建的 Rust-first 示例列表
  - `SAMPLES_RUST_DIR="examples/guests/rust"` 指向 Rust-first 示例根目录

## clang 使用说明
- 环境变量：`WASI_SYSROOT=/opt/wasi-sdk/share/wasi-sysroot`（按实际路径）
- 命令会使用：`clang --target=wasm32-wasi --sysroot=$(WASI_SYSROOT)`
- 如未设置或未安装 SDK，会报错并提示安装 `zig` 或设置 `WASI_SYSROOT`

## 重要变更
- `make guest-examples` 会同时构建 WASM-C、WASM-JS 与 WASM-Rust 示例，产物统一写到 `target/guest-examples/` 下

## 语音 user stream 行为
- `stream_id=1` 是文本流，用于字幕输出、提交后的文本输入以及模型回复。
- `stream_id=2` 是语音上行流；运行时要求在发送 DATA/COMMIT 前先发 CTRL(OPEN)。
- 按住说话链路会先发送 `utterance_begin`，持续发送 PCM16LE DATA，松手时发送 voice COMMIT。
- `live_caption` 与 `voice_chat` 示例同时兼容 `input_audio_transcription.*` 和 `conversation.item.input_audio_transcription.*` 两套 RTASR 事件名。
- Rust 版 `live_caption` 在处理 Qwen 的 `Preview { text, stash }` 时，只追加
  已确认的 `text` 前缀；在最终 `Completed(transcript)` 事件到来时，会补写尚未
  输出的尾部，再提交整行字幕。
- Rust 版 `live_caption` 与 `voice_chat` 现在共享同一个
  `spear-wasm-helper::transcript_draft` helper，因此 OpenAI/Qwen 的 transcript
  归一化逻辑集中在一处维护，不再在两个 sample 里各自分叉。
- 当前 Console 默认配置为 `16000Hz`、单声道、`chunkMs=300`；JS 版 `live_caption` 使用 `server_vad` 且 `silence_ms=600`，并会先聚合约 `240ms` 的 PCM，再执行一次 `rtasr.writeAudio()`。
- Rust 版 `live_caption` 在协议行为上与之保持一致，但实现方式改为 Rust SDK `epoll` wrapper + 强类型模块拆分，而不是依赖 Boa JS runner。
- Rust WASM samples 现在会通过 `use spear_wasm::{println, eprintln};` 显式启用 SDK 提供的宏遮蔽能力，使 sample crate 内未限定路径的 `println!` / `eprintln!` 自动写入正式的 guest execution log 流。
- Rust WASM samples 也可以在需要显式表达日志级别时直接使用 `spear_wasm::{infoln, debugln, warnln, errorln}`，这样既能保持诊断语义清晰，也不需要再额外封装零散的自定义日志 helper。
- Rust WASM samples 现在会让面向用户的 `text_stream` 输出只保留转写/回复等业务内容；协议 warning 和 RTASR/Chat 失败会改为镜像到 guest execution logs，避免和用户可见文本混在一起。
- Rust 版 `live_caption` 现在会在 RTASR connect、clear、write、flush、read 或 transport 关闭失败时，把 RTASR `state` / `last_error` 镜像到 guest runtime log，便于 execution logs 直接保留 OpenAI websocket 连通性等上游错误原因。
- Rust 版 `live_caption` 现在还会把 control stream 关闭、stream hangup、voice 协议帧非法，以及在 RTASR 会话尚未建立前收到 DATA/COMMIT 等应用层诊断边界镜像到 execution logs，便于任务提前退出时也能看到更多失败上下文。
- Rust 版 `voice_chat` 在协议行为上与 JS 版保持一致：等待 voice COMMIT，完成 RTASR 转写，再调用下游 Chat Completion，并将结果写回 `stream_id=1`。

## Realtime ASR 排障说明
- 如果浏览器报 `websocket disconnected (code 1005): connection closed`，优先把它视为
  传输层症状，而不是先认定为字幕渲染问题。真正的失败原因应结合 `sms` /
  `spearlet` 日志或 backend status 来确认。
- 对基于 Qwen 的运行链路，必须确认 backend 是
  `provider=qwen` 且 `backend_kind=rt_asr_qwen_ws`。如果把同一个 endpoint
  误建成 `rt_asr_openai_ws`，sample 会在 RTASR connect 阶段失败，随后因为会话
  从未进入 ready 而丢弃后续的 voice DATA/COMMIT 帧。
- 如果 sample 提示没有可用的 realtime ASR backend，检查
  `GET /admin/api/ai-backend-statuses/{backend_id}`。目标 backend 必须进入
  `ready` 且 `available=true`；否则说明节点还没有发布可用的 runtime backend，
  执行层可能会退化为 `no candidate backend`。
- 对 Qwen transcript 来说，仅“连接成功”还不够。最终可见字幕需要把预览态的
  `text + stash` 事件与后续 `Completed(transcript)` 尾部拼接起来，这也是
  `live_caption` 和 `voice_chat` 都必须继续复用共享 `transcript_draft` helper 的原因。

## 与运行时集成
- 构建生成的 `hello.wasm` 可通过 SMS 文件服务上传后在任务注册中以 `executable.uri` 引用
- Spearlet WASM 运行时在实例创建阶段将校验模块字节格式，非法内容会报错
- 仓库里的 backend 测试现在还会直接校验 `examples/guests/prebuilt/**/*.wasm`，确认这些已编译 sample 产物能通过当前 backend 的 import/WASI precheck，并且导出运行时要求的入口符号；明确依赖 tool callback 的 sample 还会额外校验函数表导出。

## 示例源码
```c
int main() { return 0; }
```
