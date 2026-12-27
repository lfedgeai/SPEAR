# WASM 双引擎运行时设计（WasmEdge + Wasmi）

## 背景

当前 `RuntimeType::Wasm` 只有一个公开运行时入口，但其内部实现基本等价于 “`WasmRuntime` + `wasmedge` worker 线程”：

- 对外接口稳定：`RuntimeFactory` 仍然只按 `RuntimeType::Wasm` 创建一个运行时。
- 对内实现耦合：模块加载、host ABI、实例状态、执行流程、线程模型都集中在 `src/spearlet/execution/runtime/wasm.rs`。
- `wasmedge` 路径依赖独立 worker 线程执行 guest，这与其当前同步阻塞执行模型有关。
- 现有实现已经具备统一的 host API、termination registry、archive writer、instance lifecycle 事件，这些都是可复用资产。

现在需要在保留现有接口形状的前提下增加 `wasmi` 支持，并利用 `wasmi` 更适合解释执行、fuel/budget 控制、可恢复执行的特点，为后续 “WASM coroutine 调度” 打基础。

## 设计目标

- 保持外部接口尽量不变：
  - 保留 `RuntimeType::Wasm`
  - 保留 `RuntimeFactory -> WasmRuntime`
  - 保留 `Runtime` trait、`TaskInstance`、`ExecutionContext` 主调用链
- 将引擎差异收敛在 `WasmRuntime` 内部，而不是把 `wasmedge` / `wasmi` 分散到上层调度器。
- `wasmedge` 继续保留现有 “独立 worker 线程” 模式。
- `wasmi` 不再强制使用专用线程模型，而是允许在运行时内部按 budget 分片推进执行。
- 编译期选择后端，而不是运行期动态切换，保证二进制边界清晰、依赖可控、行为可预测。
- 为后续扩展预留空间：
  - 后续可增加统一的执行分片调度
  - 后续可增加更多 WASM backend
  - 后续可增加更真实的模块导出解析、参数桥接、资源限制

## 非目标

- 本次设计不修改 `RuntimeType`，不引入 `RuntimeType::Wasmi` 或 `RuntimeType::WasmEdge`。
- 本次设计不要求一次性完成完整 coroutine 调度器。
- 本次设计不要求 `wasmedge` 与 `wasmi` 同时编入一个二进制并在运行时切换。
- 本次设计不改变现有任务注册格式。

## 关键结论

### 1. 对外仍然只有一个 `WasmRuntime`

这是最重要的兼容性约束。

- 上层 `RuntimeFactory` 仍然在 `RuntimeType::Wasm` 分支创建 `WasmRuntime`。
- `TaskExecutionManager`、`InstanceScheduler`、`FunctionService` 不需要知道底层到底是 `wasmedge` 还是 `wasmi`。
- 运行时后端选择只在 `WasmRuntime::new()` 的内部完成。

这样可以把本次变更收敛为 “WASM runtime 内部重构 + backend 扩展”，而不是全局接口改造。

### 2. 编译期只启用一个 WASM backend

建议明确采用 “编译期单选” 策略：

- 默认继续启用 `wasmi`
- 新增 `wasmi` feature
- 若同时启用 `wasmedge` 和 `wasmi`，编译失败
- 若两个都未启用，编译失败

推荐形式：

```toml
[features]
default = ["wasmi"]
wasmedge = ["dep:wasmedge-sdk", "dep:wasmedge-sys"]
wasmi = ["dep:wasmi"]
```

并在 WASM runtime 模块中加上显式约束：

```rust
#[cfg(all(feature = "wasmedge", feature = "wasmi"))]
compile_error!("Enable only one WASM backend feature at a time");

#[cfg(not(any(feature = "wasmedge", feature = "wasmi")))]
compile_error!("Enable one WASM backend feature: `wasmedge` or `wasmi`");
```

这样做的原因：

- 避免二进制里同时携带两套 engine 依赖和不必要复杂度。
- 避免 “两个 feature 同时启用时到底选哪个” 的隐式优先级。
- 让测试矩阵、发布矩阵、问题定位都更简单。

## 推荐模块拆分

建议把当前单文件 `wasm.rs` 拆成目录模块，职责按 “共享逻辑 / backend 逻辑” 分层：

```text
src/spearlet/execution/runtime/wasm/
├── mod.rs
├── config.rs
├── instance.rs
├── engine.rs
├── abi/
│   ├── mod.rs
│   ├── hostcalls.rs
│   ├── memory.rs
│   └── bridge.rs
└── backends/
    ├── mod.rs
    ├── wasmedge.rs
    └── wasmi.rs
```

各模块职责建议如下：

- `mod.rs`
  - 暴露 `WasmRuntime`
  - 组织共享流程
  - 在编译期选择 backend
- `config.rs`
  - 保存引擎无关的 `WasmConfig`
  - 只保留真正被共享逻辑消费的字段
  - backend 特有调优项再按子结构拆开
- `instance.rs`
  - 统一 `WasmModuleHandle`
  - 统一 `WasmInstanceState`
  - 统一 `WasmExecutionStats`
  - 统一 runtime 级 metrics 结构
- `engine.rs`
  - 定义 backend 抽象 trait
  - 定义统一执行返回值和状态转换
- `abi/*`
  - 共享 `SpearHostApi`
  - 共享 termination 检查
  - 共享 archive/log 写入
  - 适配不同引擎的 memory 读写和 host function 注册形式
- `backends/wasmedge.rs`
  - 保留 worker 线程模型
  - 封装 WasmEdge 专有实例启动与执行逻辑
- `backends/wasmi.rs`
  - 封装 Wasmi 引擎、store、linker、fuel/budget、resumable execution

## 核心抽象

### 1. `WasmRuntime` 变为 facade

新的 `WasmRuntime` 不再直接持有大量 engine 细节，而是持有：

- 共享配置
- 模块缓存
- lifecycle sender
- archive writer
- 一个 backend 实例

示意：

```rust
pub struct WasmRuntime {
    config: WasmConfig,
    runtime_config: RuntimeConfig,
    module_cache: Arc<Mutex<HashMap<String, SharedModuleArtifact>>>,
    backend: Arc<dyn WasmBackend>,
    instance_lifecycle_sender: Arc<RwLock<Option<...>>>,
    archive_writer: Arc<RwLock<Option<Arc<dyn ExecutionArchiveWriter>>>>,
}
```

`WasmRuntime` 负责：

- artifact 下载
- 模块缓存
- 共享配置解析
- 调用链对接 `Runtime` trait
- 统一日志、生命周期、错误映射

`WasmRuntime` 不负责：

- 某个 backend 的 VM 实例细节
- 某个 backend 的 host function 绑定细节
- 某个 backend 的执行推进策略

### 2. 引入 `WasmBackend` trait

建议新增内部 trait，例如：

```rust
#[async_trait]
pub trait WasmBackend: Send + Sync {
    fn kind(&self) -> WasmBackendKind;

    async fn validate_module(&self, module: &SharedModuleArtifact) -> ExecutionResult<ModuleMetadata>;

    async fn create_instance(
        &self,
        instance_config: &InstanceConfig,
        module: Arc<SharedModuleArtifact>,
        shared: Arc<WasmSharedContext>,
    ) -> ExecutionResult<WasmBackendInstance>;

    async fn start_instance(
        &self,
        instance: &WasmBackendInstance,
    ) -> ExecutionResult<()>;

    async fn stop_instance(
        &self,
        instance: &WasmBackendInstance,
    ) -> ExecutionResult<()>;

    async fn execute(
        &self,
        instance: &WasmBackendInstance,
        request: WasmExecutionRequest,
    ) -> ExecutionResult<WasmExecutionOutput>;
}
```

其中：

- `SharedModuleArtifact` 表示 backend 无关的模块字节和元数据。
- `ModuleMetadata` 表示共享导出信息、入口信息、能力信息。
- `WasmBackendInstance` 是 backend 私有句柄的统一壳。
- `WasmExecutionRequest` 是执行入参的标准化结构。
- `WasmExecutionOutput` 是执行结果、统计、调度状态的标准化结构。

## 推荐的数据边界

### 1. 共享模块层

模块加载应尽量共享，而不是让每个 backend 各自重新做同一套外围流程：

- artifact 下载
- 模块字节合法性校验
- 模块哈希
- 缓存 key 生成
- 导出函数信息抽取
- 基础 ABI 预检

建议把这些收敛成共享的 `SharedModuleArtifact`：

```rust
pub struct SharedModuleArtifact {
    pub module_id: String,
    pub bytes: Arc<[u8]>,
    pub hash: String,
    pub exported_functions: Vec<String>,
    pub default_entry: Option<String>,
}
```

当前 `exported_functions = ["main", "_start"]` 是 mock 行为，后续应改为真实解析；这个能力天然应该放在共享模块层，而不是分散在各个 backend。

### 2. backend 实例层

建议把 `TaskInstance.runtime_handle` 对应的实际内容变成统一壳对象：

```rust
pub struct WasmBackendInstance {
    pub backend_kind: WasmBackendKind,
    pub inner: WasmBackendInstanceInner,
    pub state: Arc<Mutex<WasmInstanceState>>,
    pub stats: Arc<Mutex<WasmExecutionStats>>,
}
```

其中 `inner` 按 feature 指向具体实现：

- `WasmBackendInstanceInner::WasmEdge(...)`
- `WasmBackendInstanceInner::Wasmi(...)`

这样上层仍然只看到一个 `TaskInstance`，但内部可以安全区分两类引擎句柄。

## 两类 backend 的职责划分

### `wasmedge` backend

`wasmedge` backend 继续沿用当前思路：

- 每个实例在 `start_instance` 时启动专用 worker
- guest 执行仍在 worker 线程中发生
- `execute` 只是把请求投递给 worker 并等待结果
- timeout、stop、instance destroy 继续沿用当前终止路径

这里的目标不是重写 `wasmedge`，而是把它从共享逻辑中剥离出来。

### `wasmi` backend

`wasmi` backend 的设计重点不应是 “模仿 `wasmedge` 再造一个 worker 线程版本”，而应是充分利用它更适合宿主可控执行的特点：

- 不为每个实例默认创建专用阻塞线程
- 以 fuel/budget 为最小推进单位执行
- 在运行时内部决定一次推进多少 fuel
- 当达到 budget、deadline 或 host 侧调度条件时，宿主可以决定继续、挂起或终止

换句话说，`wasmi` 路径的价值不是 “另一个可以跑 WASM 的 backend”，而是 “后续 coroutine 调度和公平调度的基础设施”。

## 执行模型设计

### 1. 保持当前 `Runtime::execute` 语义不变

为了不改上层接口，第一阶段仍然保持：

- `Runtime::execute` 接收一个 `ExecutionContext`
- `Runtime::execute` 返回最终的 `RuntimeExecutionResponse`

这意味着即使 `wasmi` 内部支持分片推进，对外也仍然可以表现为一次普通执行调用。

### 2. 在内部引入 “推进驱动器”

建议为 `wasmi` 预留内部驱动接口：

```rust
pub enum WasmDriveResult {
    Completed(Vec<u8>),
    Yielded(WasmContinuation),
    Blocked(WasmBlockedReason),
}
```

`wasmedge` backend 可以永远只返回 `Completed` 或 `Err`。

`wasmi` backend 则可以返回：

- `Completed`
- `Yielded`：本次 fuel slice 已用完，但执行状态可恢复
- `Blocked`：等待 host 事件、stream、epoll、外部调度信号

第一阶段里，`WasmRuntime::execute` 可以在一个内部 loop 中不断推进直到完成，因此对外仍然是同步结果。

第二阶段以后，才把 `Yielded` / `Blocked` 接到更高层的 runtime 调度器。

### 3. 统一 budget 结构

建议新增共享 budget 结构：

```rust
pub struct WasmExecutionBudget {
    pub deadline: Instant,
    pub fuel_slice: u64,
    pub max_wall_time_slice: Duration,
}
```

其中：

- `deadline` 来源于 `ExecutionContext.timeout_ms`
- `fuel_slice` 控制单次推进步长
- `max_wall_time_slice` 控制宿主一次允许占用多久

对于 `wasmedge`：

- 可忽略 `fuel_slice`
- 继续使用既有 timeout / stop 语义

对于 `wasmi`：

- 每次只加有限 fuel
- fuel 耗尽后由宿主决定是否 refuel 并恢复执行
- 宿主可以在 slice 边界检查 termination、deadline、调度公平性

## Host ABI 设计

### 1. 共享 host 语义，不共享引擎绑定细节

现有 `wasmedge_hostcalls_impl.rs` 同时承担：

- hostcall 语义定义
- termination guard
- WasmEdge import 注册

建议拆开：

- 共享语义：
  - `SpearHostApi`
  - errno 语义
  - termination guard
  - log/archive 写入
  - stream / epoll / fd 子系统
- backend 绑定：
  - WasmEdge 的 import module 组装
  - Wasmi 的 linker / func_wrap 注册

这样未来新增 backend 时，只需要重写绑定层，而不是复制整份 hostcall 逻辑。

### 2. 统一 memory 访问桥接

`wasmedge` 和 `wasmi` 在 host function 中读取 guest memory 的 API 不同，因此建议增加共享 bridge trait：

```rust
pub trait WasmGuestMemory {
    fn read_bytes(&self, ptr: u32, len: u32) -> Result<Vec<u8>, HostAbiError>;
    fn write_bytes(&mut self, ptr: u32, bytes: &[u8]) -> Result<(), HostAbiError>;
    fn read_u32(&self, ptr: u32) -> Result<u32, HostAbiError>;
    fn write_u32(&mut self, ptr: u32, value: u32) -> Result<(), HostAbiError>;
}
```

共享 hostcall 语义仅依赖 `WasmGuestMemory`，不直接依赖某个具体引擎类型。

## 超时、终止与调度

### 1. 终止模型延续现有 registry 设计

这部分建议直接复用现有文档里的思路，参考：

- [wasm-execution-termination-design-zh.md](./wasm-execution-termination-design-zh.md)

保留：

- execution 级 termination
- instance 级 termination
- hostcall 入口统一 guard

### 2. `wasmi` 路径增加 slice 边界检查

相较于 `wasmedge` 主要在 hostcall 边界检查，`wasmi` 应增加第二类检查点：

- 每次 fuel slice 完成后
- 每次 resumable call 恢复前
- 每次 host 事件重新调度前

这样可以做到：

- 更细粒度的超时控制
- 更细粒度的公平调度
- 不依赖 guest 主动进入 hostcall 才有机会被调度

### 3. Phase 1 不强推上层调度器改造

虽然 `wasmi` 具备更强的宿主控制能力，但第一阶段建议不要改 `TaskExecutionManager` 接口，而是在 `WasmRuntime` 内部先做一个最小可用 loop：

1. 计算 deadline
2. 分配一个 fuel slice
3. 推进执行
4. 检查 terminate / timeout / blocked / completed
5. 未完成则继续

这样可以先完成 backend 切入，再逐步演进到真正的 coroutine scheduler。

## 配置策略

### 1. engine 选择不进入运行时配置

因为用户要求 “根据编译设置来选取”，所以不建议把 engine 放进 `RuntimeConfig.settings["wasm"]`。

不推荐：

```json
{ "engine": "wasmi" }
```

推荐：

- 编译 `--features wasmedge`
- 或编译 `--no-default-features --features wasmi`

原因：

- 避免运行期配置与二进制能力不一致
- 避免 “配置要求 wasmi，但当前二进制只编入 wasmedge” 的歧义
- 有利于发布和部署矩阵清晰

### 2. 保持 `WasmConfig` 以共享字段为主

建议把配置字段分成三层：

- 共享字段
  - `max_module_size_bytes`
  - `max_execution_time_ms`
  - `max_memory_allocation`
  - `allowed_host_functions`
- `wasmedge` 专有字段
  - JIT / AOT / worker 相关
- `wasmi` 专有字段
  - `fuel_per_slice`
  - `max_resume_steps`
  - `fairness_yield_interval`

可采用如下结构：

```rust
pub struct WasmConfig {
    pub shared: WasmSharedConfig,
    pub wasmedge: WasmEdgeBackendConfig,
    pub wasmi: WasmiBackendConfig,
}
```

这样不会让一个 backend 的调优项污染另一个 backend。

## 错误与状态映射

建议统一一层 engine-neutral 的错误映射：

- backend 原始错误 -> `WasmBackendError`
- `WasmBackendError` -> `ExecutionError`

重点要统一的不是底层错误字符串，而是上层语义：

- 模块无效
- host ABI 不兼容
- timeout
- execution terminated
- instance destroyed
- function not found
- backend unavailable

这样上层日志、事件、completion 状态就不需要知道底层引擎种类。

## 测试策略

建议建立三层测试：

### 1. 共享契约测试

同一套测试在 `wasmedge` 与 `wasmi` 下都跑：

- 非法模块拒绝创建
- 缺失入口函数返回一致错误
- host ABI 缺失时创建失败
- execution termination 语义一致
- instance destroy 语义一致

### 2. backend 专项测试

`wasmedge`：

- worker 启停
- startup timeout
- channel closed / panic 行为

`wasmi`：

- fuel slice 耗尽后可恢复
- deadline 到期时终止
- blocked / yielded 状态正确

### 3. 集成测试

覆盖：

- `FunctionService -> TaskExecutionManager -> RuntimeManager -> WasmRuntime`
- 对象下载
- stream / epoll hostcalls
- 日志归档

## 迁移顺序建议

### Phase 1：先做结构重构，不改现有行为

- 把 `wasm.rs` 拆分为共享层和 `wasmedge` backend
- 现有测试全部继续通过
- 对外行为不变

### Phase 2：接入 `wasmi` 的最小可用执行路径

- 支持 create / start / execute / stop
- 先保持单实例单执行
- 先不把 `yield` 暴露到上层

### Phase 3：把 `wasmi` 执行升级为 budget 驱动

- 支持 fuel slice
- 支持 resumable / refuel
- 在内部 loop 中按 deadline 推进

### Phase 4：再考虑 coroutine scheduler 外化

- 把内部 `Yielded` / `Blocked` 接给更高层调度
- 支持一个实例承载多个可恢复执行单元

## 推荐实施边界

为了控制复杂度，本轮实现建议只承诺以下范围：

- 保持 `RuntimeType::Wasm` 不变
- 编译期单选 backend
- `wasmedge` 迁移到 backend 子模块
- 新增 `wasmi` backend
- 建立共享 ABI / memory bridge / error mapping
- 在文档和测试中明确两者的能力边界

不建议本轮同时做：

- 上层调度器重构
- 任务协议改造
- 多 backend 运行期热切换
- 大范围修改 `TaskInstance` / `InstanceScheduler` 的公开语义

## 结论

最稳妥、也最符合现有代码结构的方案是：

- **外部保持一个 `WasmRuntime`**
- **内部引入 `WasmBackend` 抽象**
- **`wasmedge` 保留 worker 线程语义**
- **`wasmi` 走 budget 驱动和可恢复执行语义**
- **backend 通过编译 feature 单选**

这样做可以同时满足四个目标：

- 不破坏现有接口
- 让 `wasmi` 真正发挥可调度价值
- 不把 `wasmedge` 的线程模型强行套到 `wasmi`
- 为后续 coroutine 调度留下干净演进路径

## 相关文档

- [wasm-runtime-usage-zh.md](./wasm-runtime-usage-zh.md)
- [wasm-execution-termination-design-zh.md](./wasm-execution-termination-design-zh.md)
- [task-execution-model-zh.md](./task-execution-model-zh.md)
