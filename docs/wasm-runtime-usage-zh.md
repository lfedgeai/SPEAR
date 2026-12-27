# WASM 运行时使用说明

## 概述
Spearlet 的 WASM 运行时在实例创建阶段需要合法的 WASM 二进制模块字节。若模块字节不合法（例如缺失 WASM 魔数），将返回 `InvalidConfiguration` 并拒绝创建实例。

如果需要了解 `WasmEdge` 与 `Wasmi` 的双后端演进方向、编译期后端选择策略，以及后续 coroutine / budget 驱动执行的设计，请参考：

- [wasm-dual-engine-runtime-design-zh.md](./wasm-dual-engine-runtime-design-zh.md)
- [wasm-dual-engine-runtime-roadmap-zh.md](./wasm-dual-engine-runtime-roadmap-zh.md)

## 生命周期约定
- `create_instance`：下载模块字节、校验 WASM 魔数、加载模块并创建实例句柄
- `start_instance`：将实例推进到可服务状态；在启用 `wasmedge` feature 时启动 WASM worker，在启用 `wasmi` feature 时不再为每个实例启动专用 worker
- `stop_instance`：发送 Stop 控制请求并等待确认，确保 worker 退出

## 后端选择

- WASM backend 通过编译 feature 单选：
  - `cargo build --features wasmedge`
  - `cargo build --no-default-features --features wasmi`
- 同时启用 `wasmedge` 与 `wasmi` 会触发编译错误
- 两者都不启用也会触发编译错误

## 实例化要求
- 实例配置必须能解析到模块字节：通过 `InstanceConfig.artifact.location` 指向的 URI 下载得到（该字段由任务的 `executable.uri` 在 artifact/materialize 阶段转换而来）
- 模块字节必须以 WASM 魔数开头：`00 61 73 6d`（`\0asm`）
- 非法或空内容将导致 `create_instance` 报错

## 与任务注册集成
- 注册任务时建议使用 `executable` 字段描述可执行：
```json
{
  "name": "hello-wasm",
  "priority": "normal",
  "endpoint": "",
  "version": "1.0.0",
  "capabilities": ["wasm"],
  "metadata": {},
  "config": {},
  "executable": {
    "type": "wasm",
    "reference": {
      "kind": "object",
      "object_key": "<object_key>"
    },
    "name": "hello.wasm",
    "args": [],
    "env": {}
  }
}
```
- 运行时将在 `create_instance` 中根据 artifact 的 `location` 下载内容，并在加载前校验 WASM 魔数；随后创建 WASM 实例句柄。
- 在启用 `wasmedge` feature 时，`start_instance` 会启动 WASM worker（用于接收并执行后续的函数调用请求）。

## `wasmi` 当前实现边界

- `wasmi` 当前已接入最小可用执行路径，不依赖 per-instance 的阻塞 worker 线程。
- `wasmi` 当前已经接入 runtime 内部的 budget / fuel loop：
  - 通过 `fuel_limit` 控制单次执行总 fuel 预算
  - 默认 `WasmConfig` 现在会把 `fuel_limit` 设为 `0`，因此长时间运行任务默认不会再被有限的 total fuel budget 截断，除非部署侧显式重新配置
  - 当 `fuel_limit: 0` 时，表示本次执行不设 total fuel 上限；但 slice 调度、timeout 检查和 resumable step 安全上限仍然生效
  - `max_resume_steps: 0` 现在表示 resumable slice 次数不设上限，而且这也是默认值，因为长时间运行任务默认就应该保持可恢复
  - task 侧的 `execution_timeout_ms` 现在也默认是 `0`，因此 Wasmi 只会在调用方显式传入非零 `timeout_ms` 时才安装 deadline
  - 运行时按 fuel slice 推进执行，并在 `OutOfFuel` 后恢复
  - 在 slice 边界检查 timeout，因此长时间纯 guest 计算也具备更细粒度的调度点
- 在启用 fuel metering 时，运行时现在会显式使用 `CompilationMode::Eager` 构建 Wasmi engine，让 lazy translation 的 fuel 在执行切片开始前完成计费，避免首次使用时出现 translation 特有的 `required_fuel` 尖峰并把可恢复执行过早打成失败。
- `wasmi` 目前仅支持零参数导出函数，返回值支持：
  - `()`
  - `i32`
  - `i64`
- `wasmi` 当前支持的 `spear` import 子集为：
  - `time_now_ms`
  - `wall_time_s`
  - `random_i64`
  - `random_bytes`
  - `log`
  - `sleep_ms`
  - `user_stream_open`
  - `user_stream_read`
  - `user_stream_write`
  - `user_stream_close`
  - `user_stream_ctl_open`
  - `user_stream_ctl_read`
  - `spear_epoll_create`
  - `spear_epoll_ctl`
  - `spear_epoll_wait`
  - `spear_epoll_close`
  - `spear_fd_ctl`
  - `rtasr_create`
  - `rtasr_ctl`
  - `rtasr_write`
  - `rtasr_read`
  - `rtasr_close`
  - `mic_create`
  - `mic_ctl`
  - `mic_read`
  - `mic_close`
  - `cchat_create`
  - `cchat_write_msg`
  - `cchat_write_json_msg`
  - `cchat_write_fn`
  - `cchat_ctl`
  - `cchat_send`
  - `cchat_recv`
  - `cchat_close`
- 若模块声明了其他 `spear` imports，或声明了当前运行时未允许的非 `spear` imports，实例创建阶段会在 ABI 预检中直接失败。
- `wasmedge` 与 `wasmi` 当前都已经接入最小可用的 WASI preview1，并共同受 `wasm.execution.enable_wasi`、`wasi_allowed_dirs`、`wasi_env_vars` 控制。
- WasmEdge 会将每个允许访问的宿主目录解析为真实路径，同时保留配置中的 guest 名称。例如 macOS 的 `/tmp` 在 guest 中仍为 `/tmp`，但宿主绑定到 `/private/tmp`。既有的 WasmEdge `guest:host` 映射也会保留；普通目录路径仍是两个引擎通用的配置方式。
- 不存在的目录、普通文件、失效链接和无法用 WasmEdge 映射格式表达的路径，会在预检或 worker 启动时返回配置错误。运行时还会验证原生预打开句柄是否创建，不能仅凭模块创建成功判断目录绑定成功。不会自动创建目录，也不影响 ProjectFS。
- `wasmi` 额外支持 `wasm.execution.wasi_stdio_mode`，当前可选：
  - `inherit`：继承宿主进程 `stdout/stderr`
  - `capture`：将 WASI `fd_write` 输出回灌到现有 wasm log / archive 链路
  - `discard`：丢弃 guest `stdout/stderr`
- `wasmi` 这条构建路径现在会把 `wasi-common` 限定在 `sync` 子集，因此不会再仅为了 stdio capture helper 就把 `wasmtime` 一并拉入依赖图。
- 当前 `wasmi` 的 WASI 能力优先覆盖最小 preview1 接线和基础上下文配置；更细粒度的参数/stdio 策略仍可后续继续扩展。
- `wasmi` 当前仍未把内部 `yield` / `resume` 状态外化到上层调度器。
- `wasmi` 现在已经支持 `cchat_send` 的 `AUTO_TOOL_CALL` 路径，但 guest 需要导出函数表，名称需为 `__indirect_function_table` 或 `table`，以便 runtime 按 `fn_offset` 回调 tool。
- `cchat_write_fn` 在 `wasmi` 中不仅可以注册 tool 元数据，也可以配合共享的 auto-tool loop 实际执行 guest tool callback。

## 当前代码边界

- 共享编排仍然位于：
  - `src/spearlet/execution/runtime/wasm.rs`
- 共享 ABI 语义层已拆分到：
  - `src/spearlet/execution/runtime/wasm/shared_host_abi.rs`
- 共享 host ABI 能力面与通用 precheck 规则已拆分到：
  - `src/spearlet/execution/runtime/wasm/host_abi_surface.rs`
- 共享的公开 hostcall registry 与对齐策略已拆分到：
  - `src/spearlet/execution/runtime/wasm/hostcall_registry.rs`
- `wasmedge` backend 已拆分到：
  - `src/spearlet/execution/runtime/wasm/backends/wasmedge.rs`
- `wasmedge` 专属 hostcall/binding 实现现在位于：
  - `src/spearlet/execution/runtime/wasm/backends/wasmedge_hostcalls_impl.rs`
- `wasmi` backend 已拆分到：
  - `src/spearlet/execution/runtime/wasm/backends/wasmi.rs`
- 当前模块边界原则是：
  - `wasm.rs` 负责共享数据结构、`Runtime` trait 接线、实例生命周期编排
  - `wasm/backends/mod.rs` 负责“编译期选中 backend”的统一 facade 分发，尽量避免在 `wasm.rs` 主路径里散落 backend 级 `cfg`
  - `shared_host_abi.rs` 负责已共享的 hostcall 语义、termination 文案、guest memory 抽象
- `hostcall_registry.rs` 负责公开 `spear` hostcall 的单一真相源，以及 `BothRequired` / `WasmiOnly` / `WasmEdgeOnly` 这类 backend 对齐契约
  - `host_abi_surface.rs` 负责基于 registry 构建共享的 `spear` import 能力面、WASI gate 规则与通用 precheck 文案
  - backend 模块负责各自的执行模型、引擎专属接线，以及仍然不可避免的引擎级预检细节
  - `wasmedge_hostcalls_impl.rs` 现在直接作为 WasmEdge backend 旁边的实现文件存在，不再额外保留一层纯转发 wrapper
  - `wasmedge_hostcalls_impl.rs` 承载的是具体 WasmEdge binding 细节，而不是通用 wasm hostcall 语义层
  - backend 专属测试也应尽量与 backend 模块共址，例如 `wasm/backends/tests_wasmedge.rs` 与 `wasm/backends/tests_wasmi.rs`，避免再把大量 backend 测试塞回 `wasm.rs`

## 当前已共享的 ABI 语义

- `wasmedge` 与 `wasmi` 当前已经共享以下 hostcall 语义实现：
  - `time_now_ms`
  - `wall_time_s`
  - `random_i64`
  - `random_bytes`
  - `sleep_ms`
  - `log`
  - `user_stream_read`
  - `user_stream_write`
  - `user_stream_ctl_read`
  - `spear_epoll_wait`
  - `spear_fd_ctl`
  - `rtasr_ctl`
  - `rtasr_write`
  - `rtasr_read`
  - `mic_ctl`
  - `mic_read`
  - `cchat_write_msg`
  - `cchat_write_json_msg`
  - `cchat_write_fn`
  - `cchat_ctl`
  - `cchat_send`（含共享的 auto-tool arena 编排）
  - `cchat_recv`
- 当前共享层还提供：
  - guest memory 读取抽象
  - guest memory 写入与 `out_ptr/out_len_ptr` 返回协议
  - guest string / JSON 读取 helper
  - termination request 文案格式化
- 当前 `cchat` 的宿主编排与 arena bridge 已经下沉到共享层；`cchat_write_msg` 与 `cchat_write_json_msg` 这类 message 写入入口也复用了共享 memory bridge，backend 仍只保留各自的 guest callback / function-table 调用桥。
- `epoll_wait` 与 `fd_ctl` 的 guest-memory bridge 也已下沉到共享层；`epoll_create/ctl/close` 仍保持为很薄的 backend 接线。
- `rtasr_ctl/read/write` 与 `mic_ctl/read` 的 guest-memory bridge 也已下沉到共享层；`create/close` 仍保持为很薄的 backend 接线。
- `rtasr` 的 host 侧连接解析也开始收敛为显式 transport plan：runtime 先解析连接规格，再把 provider 返回的 websocket plan 交给执行层；`Connected` 状态现在会在真实 websocket 握手成功后再进入，而不是在启动后台任务时提前置位。
- `rtasr` 的 readiness / `poll_mask` 计算现在也开始收敛为单一来源，避免 websocket 执行层继续散落复制 `IN/OUT/ERR/HUP` 规则。
- backend 侧还会各自显式声明“自己实际注册了哪些 hostcall”，并通过测试校验它们与 `hostcall_registry.rs` 中要求双 backend 对齐的能力面一致；这样若某个 hostcall 只在一边实现，测试会直接失败。
- `wasmi` backend 现在还额外通过一个轻量的 `register_wasmi_hostcall!` 宏统一 `func_wrap + 错误映射` 样板，让 hostcall 名字与实际注册点贴得更近，但不会引入过重的元编程层。
- `wasmedge` backend 现在也通过轻量的 `register_wasmedge_hostcall!` 宏统一 `with_func + 错误映射` 样板，减少导入构建路径里的重复注册噪音，同时保留 `guarded!` 这类 backend 本地差异。
- `wasmi` 与 `wasmedge` backend 现在都进一步把“测试用显式注册名单”和“实际注册调用”收敛到各自的 backend-local 单一列表中；parity test 读取的名字面来自同一份列表，而不是另一份独立手写常量。
- parity test 现在会按 `hostcall_registry.rs` 里的 `support_policy` 为当前 backend 推导“应该实现哪些 hostcall”，并在失败时直接带出具体 hostcall 与策略标签，例如 `both_required`、`wasmi_only`、`wasmedge_only`。
- 现在 host API 主路径已经完全从显式 host execution scope 解析 `execution_id`：`wasmi` 直接把它绑定在 execution-local 的 `DefaultHostApi` 上，`wasmedge` 则在长生命周期 import object 上按每次 invoke 更新共享 scope，并在 invoke 结束后通过作用域守卫自动清理，避免 execution 上下文残留。
- 若仓库内集成测试或其他 backend-specialized 调用方需要直接构建带显式 scope 的 WasmEdge host 绑定，入口现在收敛为 `runtime::wasm::wasmedge::WasmEdgeHostBindings`：它把 import object 与共享 execution scope 统一封装到一个对象里，而不是继续暴露额外的 `build_*_with_*` 变体。
- Wasmi 内部的 fuel 驱动逻辑现在已拆成“启动首个 resumable quantum”和“恢复单个 quantum”两层 helper；当前外部行为仍保持一次执行内同步推进，但这层 continuation 骨架已经为后续 cooperative scheduler 接线预留了边界。
- 只要启用了 fuel metering，Wasmi 执行现在也会显式切到 eager compilation，这与 Wasmi 上游针对 resumable fuel accounting 的建议保持一致，避免把首次 lazy translation 的成本记到当前执行分片上。
- 当 `fuel_limit` 被配置为 `0` 时，Wasmi 现在会把 total fuel budget 视为无限，而不是退化成最小的一点 fuel；运行时指标会把它暴露为 `fuel_remaining: null` 和 `fuel_budget_unlimited: true`。
- `max_resume_steps` 现在也成为 `security_config` 的一部分；`0` 会保持无限 resumable slice，而任何正数都可以重新启用有限的 slice 次数上限，供仍然需要这层护栏的部署显式配置。
- 更复杂的流式 IO 状态机、websocket/设备交互等逻辑仍保留在各自的 host_api 模块中。

## Testing
- `make test` 现在会显式复用 `test-wasmedge` 与 `test-wasmi` 这两个 backend 目标：当未显式指定 `FEATURES` 时，它会先跑 `test-wasmedge` 的 Rust 测试，再跑 `test-wasmi` 的 Rust 测试，最后只执行一轮 `web-admin` 与 `web-console` 测试，避免前端测试重复。
- 若显式传入 `FEATURES=...`，`make test` 会按当前 `WASM_BACKEND` 只选择对应 backend 的 Rust 测试路径；例如 `make test WASM_BACKEND=wasmi FEATURES=rocksdb` 会真正走 `wasmi` 的 feature 组合，而不是退回默认 backend。
- Wasm user-stream echo 集成测试现在会等待 execution 级 stream hub 真正 ready，而不是依赖固定 sleep，因此去掉了 WasmEdge 路径上容易受调度时序影响的偶发失败。
- Phase 5 现在还新增并扩展了一组 backend-neutral 的 hostcall 契约测试，位置在 `backends/tests_hostcall_contracts.rs`；它会让同一份 guest 模块走真实选中的 backend 执行路径，目前已覆盖共享 `log`、非法指针 errno、`user_stream_write`、`user_stream_read`、`buffer too small` errno 传播、`spear_epoll_wait` / `spear_fd_ctl` 的副作用一致性，以及 `cchat` 的 send/recv 主路径与 JSON / buffer 边界错误路径。
- 这组 backend-neutral hostcall 契约测试现在还会关闭未使用的 WASI 接线，并在负路径断言期间串行化并静音 WasmEdge 的预期 stderr 输出，因此 `make test` 不会再为实际通过的测试刷出误导性的 `Bind guest directory failed` 或越界访存噪音。

### 对象协议与配置来源

- 支持 `object` 下载协议：
  - `object://<host:port>/<object_key>`
  - `object://<object_key>`（将使用 `SpearletConfig.sms_http_addr` 作为 HTTP 网关地址）
- 运行时会构造：
  - `"/api/v1/objects/<object_key>/content"`
- 下载函数签名：

```rust
pub async fn fetch_sms_artifact(sms_http_addr: &str, path: &str) -> ExecutionResult<Vec<u8>>
```

* 配置在运行时初始化阶段由 FunctionService 注入：通过 `RuntimeConfig.spearlet_config` 传递完整 `SpearletConfig`，其中 `sms_http_addr` 用于 HTTP 下载，避免在运行时中读取环境变量。

## 错误行为
- 非合法 WASM 字节：实例创建立即返回错误，避免在执行阶段才发现问题
- 下载失败或校验失败：记录具体错误信息并返回 `RuntimeError` 或 `InvalidConfiguration`

## 最佳实践
- 提前在构建环节生成合法 WASM：
  - C：`zig cc -target wasm32-wasi`
  - Rust：`cargo build --release --target wasm32-wasip1`
- 对于通过 SMS 文件服务上传的模块，建议保留校验信息（`checksum_sha256`）
- 在集成测试中显式提供合法模块字节，以验证入口函数选择与执行路径

## 用户流（WebSocket <-> WASM）

Spearlet 支持将外部客户端的双向流式数据桥接到 WASM 实例，WASM 侧使用 fd/epoll 模型进行读写。

- WebSocket 端点：`GET /api/v1/executions/{execution_id}/streams/ws`
- 该端点现在仅作为 SMS 到 Spearlet 的内部桥接使用；公开 Console 入口统一走 `GET /e/{endpoint}/ws`
- 载荷：SSF v1 二进制帧（`SPST` magic）。详见：[wasm-user-stream-bridge-zh.md](./api/spear-hostcall/wasm-user-stream-bridge-zh.md)

### WASM hostcalls

- `user_stream_open(stream_id: i32, direction: i32) -> i32`
- `user_stream_read(fd: i32, out_ptr: i32, out_len_ptr: i32) -> i32`
- `user_stream_write(fd: i32, buf_ptr: i32, buf_len: i32) -> i32`
- `user_stream_close(fd: i32) -> i32`
- `user_stream_ctl_open() -> i32`
- `user_stream_ctl_read(fd: i32, out_ptr: i32, out_len_ptr: i32) -> i32`

direction 取值：

- `1`：输入（client -> guest）
- `2`：输出（guest -> client）
- `3`：双向

推荐用法：

- 使用 `spear_epoll_create/spear_epoll_ctl/spear_epoll_wait` 等待 `EPOLLIN/EPOLLOUT`。
- 将 `-EAGAIN` 视为背压，收到 epoll 就绪后再重试。
- 让 `EPOLLOUT` 采用按需订阅：只有存在待发送数据时才关注可写事件，队列 flush 为空后立刻切回 `EPOLLIN|EPOLLERR|EPOLLHUP`，这样 `epoll_wait` 才能真正阻塞，而不是在“始终可写”的 stream 上 busy loop。
- Rust 的 user-stream samples 现在都在文本输出路径上遵循这个模式，因此 chat completion、live caption、voice chat 在发送队列清空后都不会继续常驻订阅 `EPOLLOUT`。

stream 发现用法：

- 通过 `user_stream_ctl_open()` 创建一个控制 fd，并用 `EPOLLIN` 注册到 epoll。
- 控制 fd 可读时，调用 `user_stream_ctl_read()` 读取一个固定 8 字节事件：
  - `u32 stream_id`（小端）
  - `u32 kind`（小端），当前定义：
    - `1`：stream connected
    - `2`：session closed
- 拿到 `stream_id` 后，再调用 `user_stream_open(stream_id, direction)` 绑定该 stream 的数据 fd。
- 不再需要时，用 `user_stream_close(fd)` 关闭控制 fd。
- spearlet 侧的 WebSocket bridge 现在也会给 execution 线程一个很短的宽限期去创建 execution-local stream hub，再决定是否把首个入站 frame 判成 `ENOTCONN`，从而降低 instance 刚启动时 Console 立即连接带来的竞态。
