# WASM 双引擎运行时实现路线图（WasmEdge + Wasmi）

## 目标

这份路线图服务于一个明确目标：

- 保持 `RuntimeType::Wasm` 和现有上层调用链基本不变
- 把当前 `wasmedge` 实现从共享逻辑中解耦出来
- 新增 `wasmi` backend
- 让 `wasmi` 在不依赖专用阻塞线程的前提下，具备更强的执行时间控制与后续 coroutine 调度扩展能力

设计背景请参考：

- [wasm-dual-engine-runtime-design-zh.md](./wasm-dual-engine-runtime-design-zh.md)
- [wasm-runtime-usage-zh.md](./wasm-runtime-usage-zh.md)
- [wasm-execution-termination-design-zh.md](./wasm-execution-termination-design-zh.md)

## 总体原则

- 先做结构解耦，再接入新 backend。
- 先保证行为兼容，再引入新的调度能力。
- 先跑通最小 `wasmi` 路径，再逐步做 fuel/budget 驱动。
- 每个 phase 都应有清晰的退出条件和可验证测试。

## Phase 0：现状收敛与基线补齐

### 目标

在正式重构前，把当前 `wasmedge` 路径的行为基线固定下来，避免后续重构时“行为漂移但没人意识到”。

### 工作项

- 盘点现有 `wasm.rs` 中哪些逻辑属于共享层，哪些逻辑属于 `wasmedge` 私有层。
- 盘点当前 mock 行为：
  - mock 导出函数列表
  - 非 `wasmedge` feature 下的 mock execute
  - 未真实接线的 payload / context
- 梳理现有 `wasmedge_hostcalls_impl.rs`：
  - 共享语义
  - WasmEdge import 绑定
  - termination guard
- 补一组最小行为测试，覆盖当前上线依赖的主路径。

### 交付物

- 一份共享职责与 backend 职责拆分清单
- 当前 `wasmedge` 路径的契约测试基线

### 完成标准

- 能明确回答每个函数是 “共享逻辑” 还是 “WasmEdge 私有逻辑”
- 有最小回归测试保障后续重构

## Phase 1：结构重构，不改变对外行为

### 目标

把当前 `wasm.rs` 改造成可承载多 backend 的结构，但对上层仍然表现为一个 `WasmRuntime`。

### 工作项

- 把 `src/spearlet/execution/runtime/wasm.rs` 拆成目录模块。
- 引入内部 `WasmBackend` trait。
- 引入共享模块层：
  - artifact 下载
  - 模块哈希
  - 模块缓存
  - 入口函数选择
  - 基础 ABI 预检
- 引入共享实例壳层：
  - 统一 state
  - 统一 stats
  - 统一 runtime handle 外壳
- 把现有 `wasmedge` 代码迁移到 `backends/wasmedge.rs`。
- 保持 `RuntimeFactory -> RuntimeType::Wasm -> WasmRuntime` 不变。

### 建议不要做的事

- 不在这一阶段接 `wasmi`
- 不在这一阶段改调度器
- 不在这一阶段修改任务协议

### 测试

- 当前所有已有测试继续通过
- 新增结构重构后的契约测试：
  - create / start / execute / stop
  - timeout / termination
  - lifecycle 事件

### 完成标准

- `wasmi` 现在是默认 backend
- 外部调用方不需要修改
- `wasm.rs` 不再承载全部细节

## Phase 2：引入编译期 backend 选择

### 目标

把 backend 选择正式从 “实现偶然耦合” 收敛为 “编译期显式决策”。

### 工作项

- 新增 `wasmi` feature。
- 保持 `wasmedge` 为默认 feature。
- 新增编译期约束：
  - 同时启用 `wasmedge` 和 `wasmi` 时编译失败
  - 两者都未启用时编译失败
- 在 `WasmRuntime::new()` 内部按 feature 初始化 backend。
- 在文档、CI、构建脚本中增加双 backend 构建矩阵。

### 输出行为

- `cargo build`：默认构建 `wasmi`
- `cargo build --no-default-features --features wasmi`：构建 `wasmi`

### 测试

- CI 至少增加两套编译校验：
  - default / `wasmi`
  - `--no-default-features --features wasmi`

### 完成标准

- backend 选择行为完全显式
- 文档、构建命令、CI 行为一致

## Phase 3：实现最小可用 `wasmi` backend

### 目标

先让 `wasmi` 路径具备与当前 runtime 对齐的最小生命周期能力。

### 最小能力集

- `create_instance`
- `start_instance`
- `execute`
- `stop_instance`
- 基本 host ABI 绑定
- 统一错误映射

### 关键决策

- 这一阶段先不追求完整 coroutine 调度。
- 这一阶段先保持 “单实例单执行” 语义，避免同时引入过多变量。
- 这一阶段 `Runtime::execute` 仍然返回最终结果，不向上暴露 `yield`。

### 工作项

- 新增 `backends/wasmi.rs`。
- 建立 Wasmi 的 engine / store / linker 初始化逻辑。
- 把共享 host ABI 接到 Wasmi 的 linker。
- 把 `ExecutionContext` 转成 `WasmExecutionRequest`。
- 实现最小执行通路：
  - 选择入口函数
  - 执行
  - 取回结果
  - 映射错误
- 打通 termination / archive writer / lifecycle sender。

### 测试

- 用最小 hello-world / hostcall / invalid-module 三类 wasm 做集成测试。
- 验证和 `wasmedge` 一致的错误类别：
  - 入口不存在
  - 模块非法
  - ABI 不兼容

### 完成标准

- `wasmi` 版本的二进制能稳定创建、启动、执行、停止实例
- 共享 host ABI 能在 `wasmi` 下工作
- 基本测试稳定通过

## Phase 4：引入 `wasmi` 的 budget 驱动执行

### 目标

让 `wasmi` 不只是“能执行”，而是真正具备宿主可控执行时间片的能力。

### 工作项

- 新增 `WasmExecutionBudget`：
  - `deadline`
  - `fuel_slice`
  - `max_wall_time_slice`
- 在 `wasmi` backend 中开启 fuel 计量。
- 用内部 drive loop 推进执行：
  1. 分配 fuel slice
  2. 推进一步
  3. 检查是否完成 / yield / timeout / terminate
  4. 决定 refuel、继续或退出
- 把 termination 检查从单纯 hostcall 边界扩展到 slice 边界。

### 这一阶段的收益

- 宿主可控制单次推进时间
- 可在内部实现更公平的执行策略
- 为后续 coroutine 调度提供必要基础

### 测试

- fuel slice 耗尽后能恢复
- deadline 到期能终止
- 长时间纯 guest 计算不再完全依赖 hostcall 才有调度点

### 完成标准

- `wasmi` 的执行时间片由宿主控制
- timeout 行为比当前 `wasmedge` 路径更细粒度

## Phase 5：抽象共享 ABI 绑定与 memory bridge

### 目标

消除 host ABI 代码中 “共享逻辑和引擎绑定混在一起” 的问题。

### 工作项

- 把 hostcall 语义和引擎绑定分开。
- 新增共享 memory bridge trait。
- 将以下逻辑共享化：
  - 字节读取 / 写入
  - errno 映射
  - termination guard
  - archive/log 写入
- 将以下逻辑 backend 化：
  - import module 注册
  - linker 函数注册
  - caller / memory API 细节

### 测试

- 同一套 hostcall 契约测试在两个 backend 下都通过
- 读写 guest memory 的边界错误行为一致

### 完成标准

- 增加一个新 backend 时，重写绑定层即可复用大多数 host ABI 逻辑

## Phase 6：把内部 yield 能力接到调度器

### 目标

当 `wasmi` 内部已经具备 `yield` / `resume` 能力后，再逐步把它接入更高层调度。

### 说明

这一步是后续增强，不建议与 `wasmi` 最小接入放在同一轮完成。

### 可能方向

- 为 `WasmRuntime` 增加内部 runnable queue
- 为单实例引入多个可恢复 execution 单元
- 在 scheduler 层感知实例内部的可恢复任务数
- 将 `Blocked` 与 stream / epoll 事件对接

### 风险

- 这一步会真正触碰 `TaskExecutionManager` 和 `InstanceScheduler` 的语义边界
- 一旦过早开展，容易把本次 backend 接入变成一次大范围架构改造

### 完成标准

- 一个实例内可以承载多个可恢复执行单元
- 调度公平性和超时控制明显优于当前模型

## 建议的测试矩阵

### 单元测试

- 模块解析
- 入口函数选择
- 错误映射
- backend feature 约束
- host memory bridge

### 契约测试

- 相同输入在 `wasmedge` / `wasmi` 下返回一致的语义错误
- 相同 termination / destroy 语义在两个 backend 下表现一致

### 集成测试

- artifact 下载
- stream / epoll hostcalls
- archive log flush
- FunctionService 主调用链

### CI 维度

- `default`
- `--no-default-features --features wasmi`

## 风险与应对

### 风险 1：`wasmi` 接入时顺手改太多上层逻辑

应对：

- 严格遵守 phase 边界
- phase 3 只做最小可用 backend

### 风险 2：共享层抽象不足，导致 host ABI 再次复制

应对：

- 把 ABI 语义层和引擎绑定层拆开
- 尽早建立 memory bridge

### 风险 3：为了兼容 `wasmedge`，把 `wasmi` 强行做成线程 worker 模型

应对：

- 明确 `wasmi` 的设计目标是 budget 驱动，不是复制 `wasmedge`
- phase 3 先接入，phase 4 再显式做 budget 驱动

### 风险 4：测试只验证 “能跑通”，没有验证语义一致性

应对：

- 必须建立共享契约测试
- 明确验证错误类别、termination 语义、实例销毁语义

## 推荐里程碑

### 里程碑 A：结构完成

- 完成 phase 1 和 phase 2
- 代码结构已支持双 backend
- 现在默认使用 `wasmi`

### 里程碑 B：`wasmi` 可用

- 完成 phase 3
- `wasmi` 可以独立构建并执行最小样例

### 里程碑 C：`wasmi` 可控

- 完成 phase 4 和 phase 5
- `wasmi` 具备真正的时间片控制与共享 ABI 抽象

### 里程碑 D：调度增强

- 完成 phase 6
- 可进一步支持 coroutine / cooperative scheduling

## 最终建议

最推荐的落地顺序是：

1. 先重构结构，让 `wasmedge` 成为一个清晰 backend
2. 再把 backend 选择收敛成编译期单选
3. 然后实现最小可用 `wasmi`
4. 最后再把 `wasmi` 升级为 budget 驱动和 coroutine 基础设施

这样做的优势是：

- 风险最可控
- 每一步都可测试
- 不会在第一轮就把现有稳定调用链推翻
- `wasmi` 的价值可以逐步释放，而不是被 `wasmedge` 的线程模型拖住
