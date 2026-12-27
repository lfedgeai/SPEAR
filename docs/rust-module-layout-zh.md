# Rust 模块目录

[English version](./rust-module-layout-en.md)

## 约定

手写源码和测试使用 Rust 标准文件模块解析。`#[path = "..."]` 是合法的 Rust 功能，但在目录可以直接表达模块归属时，额外的路径覆盖会隐藏这种关系。

- 定义于 `owner.rs` 的模块通过 `mod child;` 声明子模块，子模块放在 `owner/child.rs`。既有的 `owner/mod.rs` 结构同样合法，无需全仓转换。
- 私有单元测试仍作为被测模块的子模块，通常用 `#[cfg(test)] mod tests;` 声明，存放于 `owner/tests.rs`。不要为了调整测试位置而扩大生产代码可见性。
- 集成测试通过 `tests/common/mod.rs` 共享夹具。使用方声明 `mod common;` 并导入需要的夹具，例如 `use common::file_asr as fixture;`。由于各集成测试二进制仅使用部分夹具，允许共享夹具 helper 未被使用。
- 保留 feature 与 target 条件。`#[cfg(feature = "wasmedge")]` 及 SDK 的 `#[cfg(target_arch = "wasm32")]` 表达支持的构建配置，不是文件路径覆盖。

## 清理结果

移除了既有的全部 17 处显式模块路径属性。13 个文件仅迁移位置，内容保持不变；4 个集成测试目标改为通过 `common` 导入既有共享 ASR 夹具。

调整后的归属示例：

- [Manager 测试](../src/spearlet/execution/manager/tests.rs)属于 `manager::tests`。
- [Wasmi 生命周期](../src/spearlet/execution/runtime/wasm/backends/wasmi/lifecycle.rs)属于 `wasmi::lifecycle`。
- [Hostcall 契约](../src/spearlet/execution/runtime/wasm/backends/tests_hostcall_contracts.rs)的子测试集放在同名 `tests_hostcall_contracts/` 目录下。
- [RustFS 范围测试](../src/sms/blob_store_rustfs/range_tests.rs)仍是 RustFS 适配器的私有子模块。

模块名、可见性、feature 条件、生产行为及测试断言均保持不变，既有测试过滤条件继续有效。本次仅清理目录组织，不引入新的运行时抽象，也不改变公共 API。

## 验证

同时检查 Wasmi 与 WasmEdge 配置，因为条件编译可能隐藏缺失的子模块。运行既有 manager、实时预检、chat invocation、websocket、task scope、Wasm hostcall 及 RustFS 适配器测试；执行 ASR HTTP/FD 集成契约，并仅编译显式启用的 live 测试目标，不访问外部服务。不为了文件迁移而新增重复既有断言的行为测试。

本次清理验证通过 102 项定向 Wasmi/RustFS 单测、38 项 WasmEdge 后端测试及 20 项 ASR 集成测试（8 项 HTTP 契约、6 项 FD 契约、6 项 Qwen HTTP 契约）。部分后端无关测试在两个引擎下重复执行，因此这些数字是执行次数，不是去重覆盖数。`cargo test --locked --test file_asr_live_tests --no-run` 也通过，未执行真实外部服务测试。源码扫描未发现剩余显式模块路径属性或已迁移文件的旧引用，更新后的文档链接均有效。本次未运行全量 `make test`。
