# Spear Hostcall API: Chat Completion 部分

## 概述

这个部分描述了 Spear 项目中 WASM hostcall 的 Chat Completion API 设计。该 API 采用 syscall-like 抽象，基于文件描述符 (fd) 进行操作，支持增量构建 OpenAI Chat Completion 请求，包括消息添加、函数工具注册（带 offset 用于 WASM 调用）、参数设置、发送请求和接收响应。设计参考 Linux syscall（如 create, write, send, recv, ctl, close），以实现高效、状态化的 API 调用。

API 支持自动工具调用：当响应包含 tool_calls 时，host 可以根据注册的 fn_offset 回调 WASM guest 的函数，处理参数并整合结果。

## 返回内容

- `cchat_recv` 返回模型响应 JSON（建议返回 OpenAI 原始响应结构，包含 `choices`、`usage` 等字段）。
- 为便于排障与 backend 侧信息观测，宿主可能会在响应 JSON 顶层附带两个元数据对象：
  - `_spear`：由 Spear 注入的 runtime / routing truth，表示本次请求最终实际路由到的 backend；`_spear.model` 会优先使用真实 response model，其次才回退到请求模型。
  - `_backend`：由选中的 adapter 提供、再由 `cchat` 统一注入的结构化 backend 元数据，字段包括 `backend_name`、`provider_name`、`api_profile`、`model`、`endpoint`。其中 `model` 表示 adapter 能确定时，本次最终响应实际生效的 backend 模型。
- `cchat_ctl(..., CTL_GET_METRICS, ...)` 用于在启用 metrics 时读取使用量等指标（建议返回 `usage` 子对象 JSON）。

`provider_name` 和 `api_profile` 保留配置中的 backend 身份。例如，
`my-company-gateway / vllm` 即使复用共享 HTTP chat adapter，也保留这两个值。
`api_profile` 不是 Rust adapter 类名。Semantic、transport、error capture
工件与 Rust SDK `BackendDebugView` 使用相同字段名。
旧 `provider`、`adapter_kind` 不再输出，也不作为别名映射。
使用 SDK 字段的 guest 需要重新构建；这是 JSON/源码契约的破坏性变更，
不改变 hostcall ABI。直接构造且未配置厂商身份的 adapter 会省略该字段，
不会从协议推断厂商。
Capture 分层复用同一 backend 元数据投影。Adapter 提供结构化错误时，
其 `error.json` 只写入一次；通用 host 错误不能覆盖厂商/profile、错误码或
可重试标记。只有缺少 adapter 结构化错误时才使用通用工件。

## 函数签名

所有函数均为 extern "C"，参数兼容 WASM（i32, *const u8 等）。ABI 错误返回负 errno。

## 错误码

- `0`：成功
- `-EBADF`：fd 无效或已关闭
- `-EFAULT`：guest 内存无效
- `-ENOSPC`：输出缓冲区不足（会把需要的长度写回 `*len`）
- `-EINVAL`：参数或控制命令无效
- `-EIO`：内部错误
- `-EAGAIN`：非阻塞响应/metrics 尚未就绪
- `-ECANCELED`：execution scope 不再接收工作

### 版本与破坏性变更说明

为对齐通用 fd/epoll 子系统（支持 `-errno`、通用 `spear_fd_ctl`、以及 response fd 的可 poll 能力），允许对 `cchat_*` 做破坏性变更。

工程化规范见：

- [fd-epoll-subsystem-zh.md](./fd-epoll-subsystem-zh.md)

普通 send 现在返回 pending response FD。使用 `spear_fd_ctl` 控制 flags、读取 metrics，
通过 epoll `EPOLLIN` 等待就绪。不增加独立的 `cchat_send_async` 或旧错误码兼容层。
自动 guest 工具调用仍保留同步 ABI 行为。

破坏性变更的同步更新要求（必须）：

- 文档：本文件与 `chat-completion-en.md`
- C SDK 与样例：
  - `sdk/c/include/spear.h`
  - `examples/guests/c/chat_completion.c`
- Rust 测试：
  - `src/spearlet/execution/runtime/wasm.rs`（WAT 导入符号测试）
  - `src/spearlet/execution/host_api.rs`（cchat pipeline 单测）
  - `tests/wasm_openai_e2e_tests.rs`（如依赖具体语义）

### 1. cchat_create() -> i32
- **描述**：创建新的 chat completion 会话，返回 fd。
- **参数**：无。
- **返回**：fd (>0) 或错误码 (<0)。

### 2. cchat_write_msg(fd: i32, role: *const u8, role_len: usize, content: *const u8, content_len: usize) -> i32
- **描述**：向 messages 列表写入一条消息。
- **参数**：
  - fd: 会话描述符。
  - role: 角色字符串 (e.g., "user")。
  - role_len: 角色长度。
  - content: 内容字符串。
  - content_len: 内容长度。
- **返回**：0 (成功) 或错误码。

### 3. cchat_write_fn(fd: i32, fn_offset: i32, fn_json: *const u8, json_len: usize) -> i32
- **描述**：向 tools 列表写入一个函数/工具定义，支持 WASM 回调。
- **参数**：
  - fd: 会话描述符。
  - fn_offset: WASM 函数表偏移/索引，用于回调。
  - fn_json: 函数描述 JSON (e.g., {"name": "get_weather", "parameters": {...}})。
  - json_len: JSON 长度。
- **返回**：0 (成功) 或错误码。
- **注意**：host 在 tool_calls 时，使用 offset 调用 guest 函数。

## 工具回调 ABI（建议）

为便于 host 通过 `fn_offset` 直接调用 WASM guest，建议 guest 提供统一的调用 ABI，例如：

```c
int tool_call(int args_ptr, int args_len, int out_ptr, int out_len_ptr);
```

- `args_ptr/args_len` 指向 UTF-8 的 `arguments` JSON 字符串。
- guest 将 tool 执行结果写入 `out_ptr`，并写回 `out_len_ptr`。
- 返回值为 0 表示成功，负值表示失败。

### 4. cchat_ctl(fd: i32, cmd: i32, arg_ptr: *mut u8, arg_len: *mut usize) -> i32
- **描述**：对 fd 进行控制操作（类似于 fcntl）。
- **参数**：
  - fd: 会话或响应描述符。
  - cmd: 命令码 (e.g., CTL_SET_PARAM = 1, CTL_GET_METRICS = 2)。
  - arg_ptr: 输入/输出缓冲区。
  - arg_len: 输入长度/输出实际长度。
- **返回**：set 操作返回 0；get 操作返回字节数 或错误码。
- **支持 cmd**：
  - CTL_SET_PARAM (1): 设置参数 (arg: JSON 如 {"key":"model", "value":"gpt-4"})。
  - CTL_GET_METRICS (2): 获取 metrics (arg: 输出缓冲区)。

### 5. cchat_send(fd: i32, flags: i32) -> i32
- **描述**：发送请求，返回 response_fd。
- **参数**：
  - fd: 会话描述符。
  - flags: 位标志 (bit 0: enable metrics, bit 1: enable auto tool call)。
- **返回**：response_fd (>0) 或错误码。
- **注意**：如果启用 auto tool call，host 自动处理 tool_calls，回调 guest 函数，并可能循环发送。
- **契约**：如果请求本身没有声明任何 tools，但 backend 仍返回 `tool_calls`，Spear 现在会返回 `error.code = "unexpected_tool_calls"`，而不是静默把响应当成一个未完成的 assistant turn。
- **界面兜底**：console 风格聊天在遇到只返回 tool_calls 且没有 assistant 文本的 turn 时，会展示明确提示，避免用户只看到空白气泡。
- **响应元数据**：成功的 JSON 响应可能同时包含 `_spear` 与 `_backend`。前者表达 Spear 的稳定 runtime 元信息，后者表达 backend/provider 真实返回相关的结构化元数据，并统一收敛到一个可扩展的顶层对象。

#### 普通发送生命周期

未启用 auto tool call 时，send 捕获 messages、tools、params、engine 和 MCP registry 快照，
返回 pending response FD，不等待网络 I/O。并发发送使用独立快照；
后续写入或关闭 session 不改变已接收的工作。
MCP 工具发现、路由、模型 I/O 与归档持久化均在同一被跟踪任务中执行。

配置的 `timeout_ms` 从提交开始覆盖上述工作。请求级 MCP session 在成功、失败、
取消或超时后均执行清理，整个清理过程使用独立的两秒预算。
清理保留初始化期间收到的 session ID，但远端删除是 best-effort，
不能取消已经提交的厂商请求。

完成时先发布缓存字节和可选 metrics，再通知 `EPOLLIN`（错误 JSON 还设置 `EPOLLERR`）。
关闭响应 FD 会取消对应工作并唤醒阻塞读取。
执行清理关闭响应 FD，并拒绝新 send，直到下一次执行开始。
参见[实施状态](../../ai-async-invocation-proposal-zh.md)。

#### 自动工具生命周期

`AUTO_TOOL_CALL` 仅在 MCP 开启、Task 允许且 Session 选中时包含内建 `core`，
与外部 MCP 相同。新建 Task 默认选择 core。
Mailbox 工具需要可信实例 ID；ProjectFS 工具需要可信 Task 和 execution ID，
文件权限在调用时校验。内建工具在宿主执行，不需要 guest 回调或 tool arena。

发现接口将内建与外部能力合并到 `servers`，提供 `kind`、`is_selected` 和 `is_available`。
Rust 的 `send_default()` / `send_with_defaults()` 及 JS/Boa 高层聊天 API，
在 MCP 开启时使用该统一选择，或根据 guest 工具启用自动调用。显式底层 `send(0)` 保持单轮语义，
不注入内建工具。参见 [MCP 边界](../../mcp-task-subset-design-zh.md)。

AUTO_TOOL_CALL 保留同步 guest ABI，但模型请求、MCP 发现/执行及归档由一个异步编排器 await。
借用的 guest 回调保持在调用 VM 的线程，不放进后台任务。同一任务作用域跟踪这类
inline 工作，并在完成、取消、超时或 panic 后等待有界 MCP 清理。

`timeout_ms` 覆盖整次调用，不再对每个模型轮次重置。取消在异步等待及回调之间生效，
不能强制中断正在执行的同步 guest 函数。清理最多额外消耗两秒。

下一批全部工具调用必须符合剩余 `max_total_tool_calls` 预算，才开始执行任何回调。
完整轮次结束后，一次提交 assistant 工具调用消息及全部对应结果。
取消可能留下已执行的外部副作用，但不会在聊天历史中留下半轮工具调用；
不执行自动重试或回滚。`max_iterations` 仍限制模型轮次数，MCP 输出上限保留合法 UTF-8 前缀。

### 6. cchat_recv(response_fd: i32, out_buf: *mut u8, buf_len: *mut usize) -> i32
- **描述**：从 response_fd 接收响应结果 (JSON)。
- **参数**：
  - response_fd: 响应描述符。
  - out_buf: 输出缓冲区。
  - buf_len: 输入 max len / 输出 actual len。
- **返回**：接收字节数 或错误码。
- **就绪语义**：默认等待；设置 `O_NONBLOCK` 时，未完成返回 `-EAGAIN`。
  完成后可重复读取缓存，不再请求模型；通过 `spear_fd_ctl` 读取尚未就绪的 metrics
  也返回 `-EAGAIN`。

### 7. cchat_close(fd: i32) -> i32
- **描述**：关闭 fd 或 response_fd，释放资源。
- **参数**：fd。
- **返回**：0 (成功) 或错误码。

## 使用示例

### C 示例
```c
#include <spear.h>

// 提供一段可写的 arena 供 tool 参数与输出使用
static uint8_t TOOL_ARENA[128 * 1024];

int32_t tool_call(int32_t args_ptr, int32_t args_len, int32_t out_ptr, int32_t out_len_ptr) {
  uint32_t cap = *(uint32_t *)(uintptr_t)out_len_ptr;
  const char *result = "{\"ok\":true}";
  uint32_t need = (uint32_t)strlen(result);
  if (cap < need) {
    *(uint32_t *)(uintptr_t)out_len_ptr = need;
    return -ENOSPC;
  }
  memcpy((void *)(uintptr_t)out_ptr, result, need);
  *(uint32_t *)(uintptr_t)out_len_ptr = need;
  return 0;
}

int fd = cchat_create();

char param_json[] = "{\"key\":\"model\", \"value\":\"gpt-4\"}";
size_t param_len = strlen(param_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, param_json, &param_len);

cchat_write_msg(fd, "user", strlen("user"), "Hello", strlen("Hello"));

char fn_json[] = "{\"name\":\"tool\", \"parameters\":{...}}";
cchat_write_fn(fd, 5 /* offset */, fn_json, strlen(fn_json));

// AUTO_TOOL_CALL 需要设置：tool_arena_ptr/tool_arena_len + max_total_tool_calls
char arena_ptr_json[128];
snprintf(arena_ptr_json, sizeof(arena_ptr_json),
         "{\"key\":\"tool_arena_ptr\",\"value\":%u}",
         (unsigned)(uintptr_t)TOOL_ARENA);
size_t arena_ptr_len = strlen(arena_ptr_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, arena_ptr_json, &arena_ptr_len);

char arena_len_json[128];
snprintf(arena_len_json, sizeof(arena_len_json),
         "{\"key\":\"tool_arena_len\",\"value\":%u}",
         (unsigned)sizeof(TOOL_ARENA));
size_t arena_len_len = strlen(arena_len_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, arena_len_json, &arena_len_len);

char max_calls_json[] = "{\"key\":\"max_total_tool_calls\",\"value\":8}";
size_t max_calls_len = strlen(max_calls_json);
cchat_ctl(fd, SPEAR_CCHAT_CTL_SET_PARAM, max_calls_json, &max_calls_len);

int resp_fd = cchat_send(fd, SPEAR_CCHAT_SEND_FLAG_ENABLE_METRICS | AUTO_TOOL_CALL);

char buf[4096];
size_t len = 4096;
cchat_recv(resp_fd, buf, &len); // buf 包含响应

cchat_close(fd);
cchat_close(resp_fd);
```

## 实现注意
- **内存管理**：WASM 侧负责分配 out_buf，host 写入。
- **工具调用**：guest 需导出函数表，host 通过 offset 调用。
- **错误处理**：负返回值为错误码，未来可添加 get_error 函数。
- **扩展**：支持 streaming 通过 ctl 设置 "stream": true。

文档版本：v1.0 (基于 2025-12-16 设计)。
