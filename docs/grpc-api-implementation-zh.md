# SMS TaskService 的 gRPC API 实现

## 概述

本文档描述当前 SMS 的 gRPC 与 HTTP gateway 接口，覆盖 task 注册、查询、endpoint 解析与协调删除。

旧的独立 `ObjectRefService` 已不再属于当前 SMS 的活跃 API 面。task 的可执行来源现在直接在 `task.proto` 中通过 `TaskExecutableReference`、`TaskObjectReference` 与 `TaskUriReference` 建模。

## 架构

### 服务层架构

当前请求链路为：

```text
HTTP REST API（Gateway）
    ↓
HTTP 处理器
    ↓
gRPC TaskService
    ↓
Task 应用层 / 查询层
    ↓
基于 KV 的仓储与运行态协调
```

### 核心组件

1. **Proto 定义**（`proto/sms/`）
   - `task.proto`：task 生命周期、查询、endpoint 解析、readiness 与 executable reference
   - `project.proto` / `project_fs.proto`：相邻 project 领域，和 task transport 分离

2. **Task RPC 实现**（`src/sms/task_rpc.rs`）
   - 将 gRPC 请求适配到 task 应用流与查询流
   - 返回 `TaskView` 与 `TaskResolution` 读模型

3. **HTTP Gateway**（`src/sms/handlers/task.rs`、`src/sms/routes.rs`）
   - 把公共 JSON 请求转换为 `TaskService` RPC
   - 暴露当前 `/api/v1/tasks` REST 路由

## TaskService 实现

### 核心操作

#### Register Task
- **HTTP**：`POST /api/v1/tasks`
- **gRPC**：`RegisterTask(RegisterTaskRequest) -> RegisterTaskResponse`
- **功能**：创建带有 project 归属、endpoint、version、调度提示和可选 executable 元数据的 task 声明记录

#### List Tasks
- **HTTP**：`GET /api/v1/tasks`
- **gRPC**：`ListTasks(ListTasksRequest) -> ListTasksResponse`
- **响应结构**：`ListTasksResponse.items` 返回 `TaskView`，把声明态 `Task` 与派生 `TaskOperationalState` 绑定在一起
- **当前支持的 HTTP 过滤项**：
  - `project_id`
  - `status`
  - `priority`
  - `limit`
  - `offset`

#### Get Task
- **HTTP**：`GET /api/v1/tasks/{task_id}`
- **gRPC**：`GetTask(GetTaskRequest) -> GetTaskResponse`
- **响应结构**：`GetTaskResponse.item` 返回单个 `TaskView`
- **功能**：读取当前 task 声明信息以及派生的 readiness / operational state

#### Delete Task
- **HTTP**：`DELETE /api/v1/tasks/{task_id}`
- **gRPC**：`DeleteTask(DeleteTaskRequest) -> DeleteTaskResponse`
- **功能**：启动协调删除，停止新的路由，并在无需额外运行时清理时立即完成收尾

#### Complete Task Deletion
- **仅 gRPC**：`CompleteTaskDeletion(CompleteTaskDeletionRequest) -> CompleteTaskDeletionResponse`
- **功能**：当异步运行时清理稍后完成时，复用同一条 finalize 路径

#### Unregister Task
- **仅 gRPC**：`UnregisterTask(UnregisterTaskRequest) -> UnregisterTaskResponse`
- **功能**：把 task 从活跃注册中移除，不再使用旧的 stop/kill 执行模型

#### Resolve Endpoint
- **gRPC**：`ResolveEndpoint(ResolveEndpointRequest) -> ResolveEndpointResponse`
- **响应结构**：`matched` 加可选 `TaskResolution`
- **功能**：把 endpoint 解析为命中的 task 视图以及当前是否可路由的决策

### Task 状态与 Readiness

当前 task 声明态生命周期是“注册导向”的：

- `TASK_STATUS_UNKNOWN`：默认 / 未指定
- `TASK_STATUS_REGISTERED`：已注册
- `TASK_STATUS_ACTIVE`：活跃
- `TASK_STATUS_INACTIVE`：非活跃
- `TASK_STATUS_DELETING`：协调删除进行中

运行可用性通过 `TaskOperationalState` 中独立的 `TaskReadiness` 表达：

- `TASK_READINESS_UNKNOWN`
- `TASK_READINESS_READY`
- `TASK_READINESS_DEGRADED`
- `TASK_READINESS_BLOCKED`

这种拆分让长期存在的 task 所有权 / 生命周期，与依赖校验得出的运行就绪度保持分离。

## Executable Reference 模型

task 的可执行来源现在直接在 `task.proto` 中结构化表达：

- `TaskExecutableReference.object`：用结构化 object key 引用 SMS object
- `TaskExecutableReference.uri`：引用外部 URI 来源
- `TaskExecutable`：统一描述 executable type、source reference、checksum、args 与 env

当前 Task API 文档中不再有单独的 ObjectRef 传输层。

## HTTP Gateway 实现

### 当前路由

当前 gateway 路由为：

```text
POST   /api/v1/tasks
GET    /api/v1/tasks
GET    /api/v1/tasks/{task_id}
DELETE /api/v1/tasks/{task_id}
```

### HTTP 查询参数

当前 task 列表处理器接受：

```rust
#[derive(Debug, Deserialize)]
pub struct ListTasksParams {
    pub project_id: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub limit: Option<i32>,
    pub offset: Option<i32>,
}
```

### 错误处理

gateway 维持当前分层错误契约：

- gRPC 失败会映射为 HTTP 状态码
- 客户端接收到稳定的 JSON 错误结构
- handler 日志保留请求层和传输层可观测性

## 关键实现细节

### 过滤器处理

公共 handler 会先把可选过滤器转换为现有 `FilterState` 兼容形式，再构造 `ListTasksRequest`。

- 缺省过滤器表示“不做过滤”
- 状态解析使用公开的注册态词汇
- 优先级解析使用公开的优先级词汇

### 存储与读模型

task 传输层把声明态 task 持久化到共享的 KV 领域模型里，并对外暴露读模型而不是原始存储记录：

- `TaskView`：绑定 `Task` 与 `TaskOperationalState`
- `TaskResolution`：绑定命中的 `TaskView` 与 `routable`
- endpoint 解析与 task 列表使用同一套查询语义

## 测试重点

当前集成测试和单元测试主要覆盖：

- 注册、查询与删除流程
- endpoint 解析行为
- 协调删除期间的 task 状态对账
- HTTP 参数解析与 JSON 契约稳定性
- executable reference 从公共 HTTP 请求到 protobuf 请求的映射

## 结论

SMS 现在暴露的是 task-centric API surface。当前契约围绕注册、读模型、executable reference 与协调删除构建，而不是早期的 submit/stop/kill 与独立 ObjectRef 模型。
