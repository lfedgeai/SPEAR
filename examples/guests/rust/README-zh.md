# WASM-Rust 示例

本目录包含以 Rust 为主的 WASM 示例；这类示例直接使用 Rust guest SDK，而不是通过 Boa JS runner 间接执行。

这些示例共享的 `user stream` / `SSF` / `RTASR` 辅助逻辑现已迁入 SDK 高层 crate `sdk/rust/crates/spear-wasm-helper`。

## 示例列表

- `user_stream_chat_completion`：模块化的交互式文本对话示例，在 `stream_id=1` 上读取用户提交文本，调用下游 Chat Completion，再将回复写回同一文本流
  - 源码：`./user_stream_chat_completion/src/main.rs`
  - 产物：`../../../target/guest-examples/rust/user_stream_chat_completion.wasm`
- `user_stream_live_caption`：基于 `spear-wasm`、`spear-ssf` 以及 Rust 版 RTASR / user-stream hostcall wrapper 实现的模块化实时字幕示例
  - 源码：`./user_stream_live_caption/src/main.rs`
  - 产物：`../../../target/guest-examples/rust/user_stream_live_caption.wasm`
- `user_stream_voice_chat`：模块化的语音对话示例，在 `stream_id=2` 上完成 RTASR 转写，再将下游 Chat Completion 结果写回 `stream_id=1`
  - 源码：`./user_stream_voice_chat/src/main.rs`
  - 产物：`../../../target/guest-examples/rust/user_stream_voice_chat.wasm`

## 构建

在仓库根目录执行：

```bash
make samples-rust
```

如果要同时构建全部 sample 家族：

```bash
make guest-examples
```

## 设计说明

- 通过 Rust guest SDK 的 `epoll` wrapper 实现事件循环，因此不需要 busy sleep loop，也更容易阅读。
- 将 sample 专属编排保留在各自 sample 中，同时把共享的 `stream` 与协议辅助逻辑抽到 `sdk/rust/crates/spear-wasm-helper`，便于扩展且不过度抽象。
- 同时把共享的 RTASR 会话骨架抽到 `spear-wasm-helper`，让各 sample 自己的 `rtasr_session.rs` 只保留策略差异。
- `user_stream_chat_completion` 当前行为与 JS 版文本对话示例保持一致：
  - `stream_id=1` 同时承载文本输入与文本输出
  - 通过 `CTRL(open text)` 完成握手后发送帮助文本
  - 支持 `/model`、`/model <name>` 与 `/exit`
  - 维护一份有界的内存 transcript，保存最近的 `user` / `assistant` 往返，因此下一轮请求会保留上下文，但不会无限增长
  - 使用 Rust SDK 的高层默认发送 helper，因此普通 chat 路径保持不变，而已注册 tools 会自动启用 `AUTO_TOOL_CALL`
  - 会把无效模型选择等结构化 backend 错误重新写回文本流，而不是把它们吞成空 assistant 回复
- `user_stream_live_caption` 当前行为与 live caption 主链路保持一致：
  - `stream_id=1` 用于字幕输出
  - `stream_id=2` 用于语音上行
  - `server_vad` 使用 `silence_ms=600`
  - 每次 `rtasr.write` 前大约聚合 `240ms` PCM
  - 兼容 `conversation.item.input_audio_transcription.*` 事件名
- `user_stream_voice_chat` 当前行为与 voice chat 主链路保持一致：
  - `stream_id=2` 上送语音，再由 RTASR 完成转写
  - 收到 voice COMMIT 后再 flush RTASR
  - 将最终 transcript 与下游 Chat Completion 回复写回 `stream_id=1`
  - 也复用同一套高层默认发送 helper，因此后续若注册 tools，可自动执行而不必改动普通 chat 路径
  - 也会把下游 chat 的结构化错误写回 `stream_id=1`，从而让无效模型或路由失败对用户可见
