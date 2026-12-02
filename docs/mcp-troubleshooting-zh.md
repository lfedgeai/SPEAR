# MCP 排错指南

本文解释为什么模型可能会返回类似内容：

> “我无法访问外部文件或系统，包括你提到的 MCP filesystem tools”

以及如何在 Spear 中确认 MCP 工具是否真的可用。

## 这段返回代表什么

这段内容是一个普通的模型回复（finish_reason = "stop"），并不是 MCP 执行报错。
多数情况下，这意味着发给 OpenAI 的请求里没有携带任何可调用的 `tools`，模型自然无法调用 MCP。

## 当前实现中 MCP 工具如何注入

当前 MCP 工具的注入与执行只发生在 **cchat host API 的自动 tool-call 循环**里：

- 注入工具：`cchat_inject_mcp_tools`，见 [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
- 执行工具：`cchat_exec_mcp_tool`，见 [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
- MCP registry 同步（从 SMS 拉取）：见 [registry_sync.rs](../src/spearlet/mcp/registry_sync.rs)

如果你走的是另一条调用链（不是 cchat auto tool-call），MCP 工具可能根本不会被挂到请求里。

## 必需的 session 参数

MCP 工具注入受 chat session 的 MCP 参数控制：

- `mcp.enabled`：bool，必须为 `true`
- `mcp.server_ids`：string 数组，必须包含 server id（例如 `"fs"`）

这些参数的来源（当前代码）：

- WASM/Guest 通过 `cchat_ctl_set_param` 写入会话级参数，见 [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
- WASM/Guest 也可以在设置 `mcp.server_ids` 之前，通过 `cchat_ctl(GET_AVAILABLE_MCP_SERVERS)` 查看当前 task/session 可用的 MCP servers
- Host 在创建会话时通过 `cchat_create` → `cchat_apply_task_mcp_defaults` 应用 task 缺省值，见 [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)
任何一个缺失，都会导致 MCP 工具不注入，模型就会像“没有工具”一样回答。

补充：在当前实现中，如果 task 配置了 `Task.config` 的 MCP 策略，`cchat_create` 会自动写入 `mcp.enabled` / `mcp.server_ids` 等缺省值，你未必需要手工 set_param。

## 你应该看到的 tool 名字形态

为满足上游 provider 对 `function.name` 的长度限制，注入到 OpenAI 的 tool name 现在改为较短的对外别名：

- 注入后的 tool name 形态：`mcp_<server_slug>_<tool_slug>_<hash>`
- 运行时会通过一次请求内的本地 catalog，把这个别名还原回真实的 `(server_id, tool_name)`
- 路由解析仍兼容旧形态：
  - `mcp__...__...`（历史编码形态）
  - `mcp.<server_id>.<tool_name>`（兼容 dot 形态）

见 [policy.rs](../src/spearlet/mcp/policy.rs)（`present_openai_mcp_tools`、`resolve_mcp_tool_target`、`parse_namespaced_mcp_tool_name`）。

## 症状："connection isn't active in this session"

如果某个 MCP server 需要先 `connect` / `select`，后续工具才能读数据，那么这类报错通常说明丢失的是 session 状态，而不只是某个单独 tool 调用失败。

当前运行时行为：

- Spear 会在单次 chat/tool 循环内，为每个 `server_id` 维护一个 request-scoped MCP transport session
- `tools/list` 与之后的 `tools/call` 会复用同一个 session
- 只有在 host call 完成后才会关闭该 session

如果修复后仍然看到这个症状，建议继续检查：

- 出问题的几个 tool 是否确实路由到了同一个 `server_id`
- server 自身是否会在两次调用之间主动失效 active connection
- 当前 chat loop 是否被重新开始，因为新的请求作用域本来就会创建新的 MCP session

## 症状：websocket 以 1005 断开，且 Spearlet 重启

如果连接一个启用了 MCP 的 endpoint 后，websocket 立即断开（例如 code `1005`），根因也可能不是 MCP server 本身，而是 host 侧 chat bridge 在写出第一条回复前就崩溃了。

当前运行时的正确预期是：

- 同步的 cchat host call 可能运行在已经激活的 Tokio worker 线程上
- host 侧 MCP 辅助逻辑必须通过 runtime-safe 的阻塞桥接重新进入异步逻辑
- 如果在该 worker 线程上直接调用 `Handle::block_on(...)`，就可能触发 `Cannot start a runtime from within a runtime` panic

这种情况下，外部通常会看到：

- 上游 execution stream 先断开
- SMS 随后断开 endpoint websocket
- Spearlet 重启，reconcile 再为该 task 补起 replacement instance

相关 host 桥接逻辑见 [util.rs](../src/spearlet/execution/host_api/util.rs)。

## 症状：endpoint 不再崩溃，但 MCP tool 无法注入或执行

如果 endpoint 已经不再 crash，但 MCP 看起来“不可用”，需要继续检查 cchat 路径里是否还残留了不止一层的 sync-to-async 桥接。

正确的运行时形态应该是：

- `cchat` 自身是同步入口，可以在最外层通过一次 host bridge 进入异步逻辑
- `RequestScopedClient` 与 request-scoped MCP helper 在该桥接内部应保持异步到底
- 像 MCP `list_tools` / `call_tool` 这样的 helper 不应再额外套一层内部 `block_on(...)`
- MCP timeout 与输出上限的 fallback 常量现在统一收口在 `src/spearlet/mcp/budgets.rs`

否则常见表现会变成：

- MCP tool 注入结果为空
- MCP tool 执行没有真正开始，或者在嵌套阻塞桥接后静默卡住

相关 request-scoped MCP 路径见 [cchat.rs](../src/spearlet/execution/host_api/cchat.rs)。

## 常见根因

1. **params 没有开启 MCP**（缺少 `mcp.enabled` / `mcp.server_ids`）
2. **SMS registry 里没有 server**（SMS 没有加载 `--mcp-dir` / `SMS_MCP_DIR`，或目录为空）
3. **Spearlet 没有成功启动 MCP registry 同步**（未连上 SMS 或 SMS 没提供 registry）
3. **server_id 不匹配**（registry 里找不到对应 server）
4. **所选 server 没有可暴露工具**（MCP server 自己返回了空的 `tools/list`）
5. **list_tools 超时/失败**，导致拿到的工具列表为空
6. **task policy 拒绝**：task 未启用 MCP 或你试图设置超出 task allowed 的 server_ids（会被 hostcall 拒绝）
7. **Node MCP server 报 EPIPE**：host 侧超时/取消后关闭了 stdio，MCP server 再写回响应就会触发（常见于 `tools/list` 很慢时）
8. **host 桥接触发嵌套 runtime panic**：同步 host 代码用不安全的 `block_on` 去跑 MCP 异步逻辑，导致 endpoint websocket 断开并触发 Spearlet 重启
9. **cchat MCP helper 里仍残留嵌套同步桥接**：外层 cchat bridge 修好了，但 MCP helper 内部仍继续 `block_on`，导致 MCP 注入/执行链路本身无法正确推进

## 建议检查点

- 响应里是否包含 `choices[0].message.tool_calls`？
  - 如果没有，一般代表工具未附加（或模型没有选择发起 tool_call）。
- Spearlet 的 registry sync 日志：
  - `MCP registry watch start failed`
  - `MCP registry watch ended`
  - 这些通常指向 SMS 连通性或 MCP registry 服务问题。
- session server 选择：
  - `mcp.server_ids` 必须包含你期望使用的 MCP server。
