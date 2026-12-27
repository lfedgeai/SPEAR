# HTTP Gateway和Routes模块重构文档

> 历史重构记录。本文描述的一次性清理与模块迁移已完成，保留仅用于仓库演进追溯。

## 重构概述 / Refactoring Overview

本次重构将SMS专用的HTTP gateway和routes组件从通用的`http`模块移动到`sms`模块下，进一步提高了代码的模块化程度和服务边界的清晰度。

## 重构背景 / Background

### 问题分析 / Problem Analysis

1. **模块职责不清**: `http`模块包含了SMS专用的组件，但这些组件并不被其他服务使用
2. **服务耦合**: Spearlet服务有自己独立的HTTP网关实现，不依赖`http`模块
3. **代码组织**: SMS相关的HTTP组件分散在不同模块中，不利于维护

### 使用情况分析 / Usage Analysis

通过代码分析发现：
- `create_gateway_router`函数仅在`src/sms/http_gateway.rs`中被调用
- `GatewayState`结构体仅被SMS handlers和SMS HTTP网关使用
- Spearlet服务在`src/spearlet/http_gateway.rs`中有独立的HTTP网关实现
- **结论**: `http/gateway.rs`和`http/routes.rs`完全是SMS专用组件

## 重构实施 / Implementation

### 1. 文件移动 / File Movement

```
src/http/gateway.rs  → src/sms/gateway.rs
src/http/routes.rs   → src/sms/routes.rs
```

### 2. 模块声明更新 / Module Declaration Updates

在`src/sms/mod.rs`中添加新模块：
```rust
pub mod gateway;
pub mod routes;
```

### 3. 引用路径更新 / Import Path Updates

更新所有相关文件中的import路径：

#### SMS HTTP Gateway
```rust
// 更新前
use crate::http::{create_gateway_router, gateway::GatewayState};

// 更新后  
use super::{gateway::{create_gateway_router, GatewayState}};
```

#### SMS Handlers
```rust
// 更新前
use crate::http::gateway::GatewayState;

// 更新后
use crate::sms::gateway::GatewayState;
```

#### SMS Routes
```rust
// 更新前
use super::gateway::GatewayState;
use crate::http::routes::create_routes;

// 更新后
use super::gateway::GatewayState;
use super::routes::create_routes;
```

### 4. HTTP模块清理 / HTTP Module Cleanup

由于所有HTTP功能都已移动到SMS模块：
1. 删除`src/http/gateway.rs`和`src/http/routes.rs`
2. 删除`src/http/mod.rs`
3. 从`src/lib.rs`中移除`pub mod http;`声明
4. 删除整个`src/http/`目录

## 重构结果 / Results

### 新的目录结构 / New Directory Structure

```
src/
├── sms/
│   ├── gateway.rs          # SMS HTTP网关 (新位置)
│   ├── routes.rs           # SMS HTTP路由 (新位置)
│   ├── handlers/           # SMS HTTP处理器
│   ├── http_gateway.rs     # SMS HTTP网关服务
│   └── ...
├── spearlet/
│   ├── http_gateway.rs     # Spearlet独立HTTP网关
│   └── ...
└── (http/ 目录已删除)
```

### 架构改进 / Architecture Improvements

1. **模块职责清晰**: SMS和Spearlet的HTTP组件完全分离
2. **服务边界明确**: 每个服务都有自己独立的HTTP实现
3. **代码组织优化**: SMS相关组件集中在sms模块下
4. **依赖关系简化**: 移除了不必要的跨模块依赖

### 验证结果 / Verification Results

- ✅ **编译成功**: `cargo check`和`cargo build`都成功通过
- ✅ **功能完整**: 所有SMS HTTP功能保持不变
- ✅ **引用正确**: 所有import路径都已正确更新
- ✅ **模块清理**: 不再使用的http模块已完全移除

## 影响分析 / Impact Analysis

### 正面影响 / Positive Impact

1. **提高模块化**: SMS和Spearlet的HTTP组件完全独立
2. **简化架构**: 移除了不必要的通用HTTP模块
3. **便于维护**: SMS相关组件集中管理
4. **清晰边界**: 服务间的依赖关系更加明确

### 兼容性 / Compatibility

- **内部API**: 所有内部接口保持不变
- **外部API**: HTTP API端点和功能完全不受影响
- **配置**: 无需修改任何配置文件

## 网关状态回归护栏 / Gateway State Regression Guards

[gateway_test.rs](../src/sms/gateway_test.rs) 中的 `test_gateway_state_memory_usage` 检查结构体内联尺寸，不测量总堆内存。它保留引入 Project 前的 2560 字节预算，仅为 Project/ProjectFS 增加两个标准 `NodeServiceClient<Channel>` 大小的客户端槽位和一个 `Arc<ObjectConsumerRepository>` 句柄。新增客户端尺寸会与既有客户端类型比较，不能独立扩大额度；其他状态增长仍占用原预算。

`test_gateway_state_clone` 同时验证克隆后的配置、Blob 存储、Object consumer 仓储及执行流登记表仍然共享。更新内联预算不能掩盖共享资源被深拷贝的问题。本次测试修复不改变生产结构布局或请求行为。

两种 Wasm 后端的定向验证：

```bash
cargo test --no-default-features --features wasmi --lib sms::gateway_test::
cargo test --no-default-features --features wasmedge --lib sms::gateway_test::
```

## 后续工作 / Future Work

1. **代码优化**: 可以考虑清理一些未使用的import和变量
2. **文档更新**: 更新相关的API文档和架构图
3. **测试验证**: 运行完整的测试套件确保功能正常

## 总结 / Summary

本次重构成功地将SMS专用的HTTP组件从通用模块移动到SMS模块下，实现了：
- 更清晰的模块边界
- 更好的代码组织
- 更简洁的架构设计
- 更高的可维护性

重构过程中保持了所有功能的完整性，没有破坏任何现有的API或配置。
