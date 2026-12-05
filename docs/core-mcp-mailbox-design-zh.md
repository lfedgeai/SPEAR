# Core MCP Mailbox 设计

## 概述

本文定义一个系统内建的 `core` MCP provider，以及它的第一个 builtin capability: `mailbox`。

目标是提供一个简单、持久化、非 hack 的异步消息机制，用于不同 agent 之间传递信息。这个能力必须满足以下要求：

- 它是系统内建能力，而不是一个外部 MCP server
- 它始终可用，不能被 disable
- 它在架构上与用户管理的 MCP registry record 分离
- 它由中央持久化存储支撑，从而支持跨 agent、跨实例、跨节点传递消息
- v1 范围尽量小，但要保留清晰的扩展点，便于未来继续增加 builtin capability

这个设计建立在现有 MCP 集成路径与 SMS 的 event/KV 基础设施之上。相关文档可参考：

- [MCP Integration Architecture](./mcp-integration-architecture-zh.md)
- [MCP Task Subset Design](./mcp-task-subset-design-zh.md)
- [Runtime Communication Analysis](./runtime-communication-analysis-zh.md)
- [Unified KV Architecture](./unified-kv-architecture-zh.md)

## 设计目标

- 暴露一个内建 MCP provider，`server_id = core`
- 让 builtin MCP 与外部 MCP registry 模型彻底分离
- 提供一个 mailbox capability 用于 agent 间异步传递信息
- 尽量减少组件数量，避免过度设计
- 模块边界尽量小且易维护
- 不破坏现有外部 MCP 行为
- 后续可以在 `core` 下继续增加新的 builtin capability

## 非目标

- v1 不做完整邮件产品语义
- v1 不做附件
- v1 不做 thread 或 reply tree
- v1 不做一封邮件多收件人
- v1 不做复杂 ACL 系统
- v1 不做推送订阅或实时流式通知
- v1 不依赖 process-runtime 的直连 socket 消息通道作为 mailbox 的持久化主路径

## 为什么 `core` 必须做成内建能力

现有 MCP registry 的本质是一个“用户可管理的外部 server 注册中心”。它的 record 模型当前描述的是带 transport 的外部 server，例如 stdio 和 streamable HTTP。这套模型很适合外部 MCP server，但并不适合系统原生能力。

如果把 `core` 伪装成一条特殊的 registry record，代码库里会出现大量跨层 special case：

- registry 写入和删除路径
- admin API 与 UI
- task policy 过滤
- runtime tool 注入
- disable/delete 保护规则

这种方式会把不相关的概念耦合在一起，长期会造成明显的维护负担。

因此更合理的方式是：把 `core` 建模成一个 built-in MCP provider，在 runtime 的 MCP 解析链路中组合进去；而外部 MCP server 继续走现有 registry-based path。

## 高层架构

系统里存在两类 MCP 来源：

1. 外部 MCP servers
   - 由现有 SMS MCP registry 支撑
   - 受 registry sync 与 task/session policy 管控
2. 内建 MCP providers
   - 在 spearlet/runtime 内部构造
   - 不映射成 registry records
   - 只要 runtime 支持 builtin MCP，它们就始终可用

对 v1 而言，只有一个 built-in provider：

- `core`

`core` 下只有一个 builtin capability：

- `mailbox`

mailbox 的数据本身则通过 SMS 中的 mailbox service 与 KV-backed repository 做中央持久化。

## 架构决策摘要

- `core` 始终可用
- `core` 不存储在 MCP registry 中
- `core` 不受 `mcp.enabled` 影响
- `core` 不受 task `allowed_server_ids` 过滤
- `core` 不会出现在基于 registry 的 MCP discovery API 中，因为它是运行时注入的 builtin provider
- `mailbox` 状态统一持久化到 SMS
- spearlet 只负责 MCP 的展示与调用分发
- SMS 负责 mailbox 的持久化与查询/更新语义

## 模块布局

推荐新增模块：

```text
src/spearlet/mcp/builtin/mod.rs
src/spearlet/mcp/builtin/provider.rs
src/spearlet/mcp/builtin/core.rs
src/spearlet/mcp/builtin/mailbox.rs

proto/sms/mailbox.proto

src/sms/mailbox/model.rs
src/sms/mailbox/repository_kv.rs
src/sms/mailbox/service.rs
src/sms/mailbox/mod.rs
```

可能需要接入的集成点：

```text
src/spearlet/mcp/policy.rs
src/spearlet/execution/host_api/cchat.rs
src/spearlet/execution/host_api/core.rs
src/sms/service.rs
src/sms/grpc_server.rs
```

## 分层职责

### spearlet builtin MCP 层

- 发布 builtin MCP tool schema
- 分发 builtin MCP tool call
- 解析当前 agent 身份与默认 mailbox
- 把 builtin tools 与 external MCP tools 合并

### SMS mailbox 层

- 持久化 mailbox 消息
- 读取 mailbox 状态与消息列表
- 标记消息为已读
- 维护 unread count
- 如果未来产品需要 push 行为，再按需发布 mailbox events

### shared contract 层

- 定义 mailbox 的 gRPC/proto contract
- 定义 builtin MCP 使用的 request/response schema

## 核心接口

### Builtin MCP Provider Trait

这个 trait 提供 builtin MCP provider 的最小 runtime 边界。

```rust
/// Builtin MCP provider abstraction.
/// 内建 MCP provider 抽象。
#[async_trait]
pub trait BuiltinMcpProvider: Send + Sync {
    /// Stable server id such as `core`.
    /// 稳定的 server id，例如 `core`。
    fn server_id(&self) -> &'static str;

    /// Human-readable display name.
    /// 人类可读的展示名称。
    fn display_name(&self) -> &'static str;

    /// List builtin tools exposed by this provider.
    /// 列出该 provider 暴露的内建工具。
    async fn list_tools(&self) -> Vec<McpPresentedTool>;

    /// Execute one builtin tool call.
    /// 执行一次内建工具调用。
    async fn call_tool(
        &self,
        ctx: BuiltinToolContext,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<McpToolCallResult, McpToolError>;
}
```

### Composite MCP Catalog

runtime 应该从两个来源解析工具：

- external MCP registry snapshot
- builtin provider registry

建议抽象如下：

```rust
pub struct CompositeMcpCatalog {
    builtin: Arc<BuiltinMcpRegistry>,
    external: Arc<McpRegistrySyncService>,
}
```

它负责：

- 列出当前 session 可用的全部工具
- 保持命名空间与冲突处理规则一致
- 把 tool call 分发到 builtin 或 external 目标

## Builtin `core` Provider

`CoreBuiltinProvider` 用来承载系统原生 MCP 能力。

推荐内部结构：

```rust
pub struct CoreBuiltinProvider {
    mailbox: Arc<MailboxBuiltinDomain>,
}
```

建议它暴露如下 namespaced tool name：

- `mailbox.get_state`
- `mailbox.list_messages`
- `mailbox.get_message`
- `mailbox.mark_read`
- `mailbox.send`

这样可以保持 `core` 命名空间整洁，并便于未来扩展：

- `core.mailbox.*`
- `core.notifications.*`
- `core.context.*`

v1 只实现 `mailbox`。

## Mailbox 产品模型

mailbox capability 的行为类似一个极简邮箱：

- agent 可以检查是否存在新邮件
- agent 可以检查是否存在未读邮件
- agent 可以列出消息
- agent 可以查看某条消息的完整内容
- agent 可以把某条消息标记为已读
- agent 可以向另一个 mailbox 发送消息

这个设计有意保持非对称：

- `get_state` 和 `list_messages` 适合廉价轮询
- `get_message` 只在需要时拉取完整正文
- `mark_read` 是显式且幂等的

## Mailbox 身份模型

mailbox id 是带稳定约定的字符串。

推荐 v1 格式：

- `agent/{instance_id}`
- `task/{task_id}`
- `system/{name}`

默认行为：

- 如果没有显式提供 mailbox id，runtime 默认解析当前 agent mailbox，即 `agent/{instance_id}`
- 发送消息时必须显式指定目标 mailbox

这样可以让第一版行为确定、清晰且易推导。

## Mailbox 目标校验策略

不同 mailbox 前缀不应共用完全相同的投递语义。

推荐规则：

- `agent/{instance_id}`：发送前检查 `instance` 是否存在；不要求其当前在线或 active
- `task/{task_id}`：发送前检查 `task` 是否存在；不要求其当前处于 active
- `system/{name}`：v1 先要求 `name` 非空并保留稳定命名空间；不依赖运行态 instance，后续可再演进为显式注册制

这样可以兼顾两类需求：

- 避免把消息投递到明显错误或已失效的目标
- 保留 mailbox 作为异步、解耦通信通道的价值，而不是把它退化成“必须在线才能发送”的实时通道

不推荐在 v1 做“目标必须 active 才能发送”的强约束，否则 `mailbox` 将失去对离线 agent、待调度 task 和系统异步处理流的支持价值。

## Mailbox 生命周期策略

推荐按 mailbox 类型定义不同的生命周期：

- `agent/{instance_id}`：短生命周期 mailbox，面向运行态 agent
- `task/{task_id}`：中生命周期 mailbox，面向 task 域内协作
- `system/{name}`：长生命周期 mailbox，面向稳定的系统级逻辑角色

推荐删除语义：

- 删除 `instance` 时，不要立刻硬删 `agent/{instance_id}` mailbox，而是先标记为 orphaned
- 删除 `task` 时，不要立刻硬删 `task/{task_id}` mailbox，而是先标记为 orphaned
- `system/{name}` 不跟随运行态资源删除自动清理，而是单独受 retention 或 quota 策略管理

推荐 orphaned 语义：

- orphaned mailbox 拒绝新的投递
- orphaned mailbox 仍允许读取、导出和审计
- orphaned mailbox 在 retention 到期后由后台 GC 清理

这种两阶段策略比“运行态删除即物理删除 mailbox”更稳妥：

- 能保留短期排障与审计窗口
- 能降低并发删除与并发发送的 race 风险
- 能保持 mailbox 语义简单，不把删除流程和通信流程强耦合

## 数据模型

### Mailbox State

```rust
pub struct MailboxState {
    pub mailbox_id: String,
    pub latest_seq: u64,
    pub unread_count: u64,
    pub updated_at_ms: u64,
}
```

### Mail Message

```rust
pub struct MailMessage {
    pub message_id: String,
    pub mailbox_id: String,
    pub seq: u64,
    pub subject: String,
    pub body: String,
    pub sender_id: String,
    pub sender_label: Option<String>,
    pub created_at_ms: u64,
    pub read_at_ms: Option<u64>,
    pub metadata: std::collections::HashMap<String, String>,
}
```

### Message Reference

```rust
pub struct MessageRef {
    pub message_id: String,
    pub mailbox_id: String,
    pub seq: u64,
}
```

## 时间语义与排序

`MailMessage.created_at_ms` 是 mailbox 的标准时间字段。

推荐排序规则：

- 同一个 mailbox 内默认按 newest-first 返回消息
- v1 可以继续使用 `seq desc` 作为读取顺序，因为 `seq` 在单 mailbox 内与写入时间保持单调一致
- 对外文档语义应明确为“按创建时间倒序返回”，而不是只暴露内部 `seq` 语义

推荐扩展方向：

- 为 `list_messages` 增加显式排序参数，例如 `created_at_ms asc|desc`
- 如果未来需要跨 mailbox 的系统级时间排序，应额外建设时间索引，而不是依赖当前 mailbox 内局部键序

## 为什么这些字段已经足够

- `latest_seq` 可以让“是否有新邮件”判断又便宜又稳定
- `unread_count` 可以让“是否存在未读”判断变成 O(1)
- `read_at_ms` 足够支撑 v1 的 clean read model
- `metadata` 给未来扩展留空间，而不会让顶层 schema 膨胀
- `message_id` 支持直接查找与幂等 API

如果 mailbox 规模在合理范围内，v1 不需要再额外增加 unread-only 二级索引。

这些字段也足够支撑基础生命周期治理：

- `created_at_ms` 可以驱动消息级 TTL 清理
- `updated_at_ms` 可以帮助识别长期未活动的 mailbox
- `latest_seq` 与 `message_id` 可以帮助 GC 在清理和审计之间保持一致语义

## KV 存储模型

推荐 KV key：

```text
mailbox:state:{mailbox_id}
mailbox:message:{mailbox_id}:{seq_padded}
mailbox:message_ref:{message_id}
```

推荐 value 语义：

- `mailbox:state:*` 存 mailbox 聚合状态
- `mailbox:message:*` 存完整消息记录
- `mailbox:message_ref:*` 把 message id 映射到 mailbox id 与 seq

`seq_padded` 应该保证字典序可排序，例如：

```text
00000000000000000123
```

这样在现有 KV 抽象上就可以直接保留扫描顺序。

如果要支持后续的生命周期治理，推荐再预留以下可选键空间：

```text
mailbox:lifecycle:{mailbox_id}
mailbox:send_dedupe:{sender_id}:{mailbox_id}:{idempotency_key}
```

其中：

- `mailbox:lifecycle:*` 可记录 `mailbox_type`、`orphaned_at_ms`、`retention_until_ms` 等治理字段
- `mailbox:send_dedupe:*` 用于 send 幂等，且应在 mailbox GC 时一并清理

## Repository 结构

推荐 repository interface：

```rust
#[async_trait]
pub trait MailboxRepository: Send + Sync {
    async fn get_state(&self, mailbox_id: &str) -> Result<MailboxState, SmsError>;
    async fn list_messages(
        &self,
        mailbox_id: &str,
        unread_only: bool,
        cursor: Option<u64>,
        limit: usize,
    ) -> Result<Vec<MailMessage>, SmsError>;
    async fn get_message(&self, message_id: &str) -> Result<Option<MailMessage>, SmsError>;
    async fn append_message(
        &self,
        mailbox_id: &str,
        draft: MailDraft,
    ) -> Result<MailMessage, SmsError>;
    async fn mark_read(&self, message_id: &str, read_at_ms: u64) -> Result<MailMessage, SmsError>;
}
```

repository 应保持“以存储为中心”的职责边界。参数校验、默认值处理与幂等策略应放在 service 层，而不是塞进 repository。

## Service 结构

推荐 service interface：

```rust
#[async_trait]
pub trait MailboxService: Send + Sync {
    async fn get_state(&self, req: GetMailboxStateRequest) -> Result<GetMailboxStateResponse, SmsError>;
    async fn list_messages(
        &self,
        req: ListMailboxMessagesRequest,
    ) -> Result<ListMailboxMessagesResponse, SmsError>;
    async fn get_message(
        &self,
        req: GetMailboxMessageRequest,
    ) -> Result<GetMailboxMessageResponse, SmsError>;
    async fn mark_read(
        &self,
        req: MarkMailboxMessageReadRequest,
    ) -> Result<MarkMailboxMessageReadResponse, SmsError>;
    async fn send_message(
        &self,
        req: SendMailboxMessageRequest,
    ) -> Result<SendMailboxMessageResponse, SmsError>;
}
```

service 的职责：

- 归一化 mailbox id
- 校验 limit 与 cursor
- 为 send 执行幂等策略
- 正确维护聚合状态
- 为 builtin MCP consumer 定义稳定的响应结构
- 对 `agent/task/system` mailbox 执行对应的目标存在性或注册校验
- 在 send 路径拒绝向 orphaned mailbox 继续投递

## Retention 与 GC

推荐由 SMS 后台定时任务统一执行 mailbox 生命周期治理。

推荐最小策略：

- 按消息级 TTL 清理过期消息，而不是只看 mailbox 级最后更新时间
- 当 mailbox 中所有消息都被清理且 mailbox 已 orphaned 时，再删除 mailbox state
- mailbox 删除时一并清理关联 `message_ref` 与 `send_dedupe` 记录

推荐默认 retention 方向：

- `agent/{instance_id}`：短 retention
- `task/{task_id}`：中等 retention
- `system/{name}`：长 retention 或按 mailbox 单独配置

推荐后台流程：

1. 扫描 mailbox lifecycle/state
2. 判断 mailbox 是否处于 active 或 orphaned 状态
3. 删除超过 TTL 的消息记录
4. 重算 mailbox 聚合状态
5. 若 mailbox 已 orphaned 且为空，则删除其 state、lifecycle 与 dedupe 记录

这使得 mailbox 既能支持异步协作，也能在系统侧逐步回收不再需要的数据。

## MCP Tool Contract

### `mailbox.get_state`

用途：

- 做廉价的 mailbox 轮询

输入：

```json
{
  "mailbox_id": "agent/instance-1",
  "since_seq": 42
}
```

输出：

```json
{
  "mailbox_id": "agent/instance-1",
  "latest_seq": 45,
  "unread_count": 2,
  "has_unread": true,
  "has_new": true
}
```

规则：

- `mailbox_id` 可选，默认使用当前 agent mailbox
- 如果提供了 `since_seq`，则 `has_new = latest_seq > since_seq`

### `mailbox.list_messages`

用途：

- 列出消息摘要，而不是一次性拉取完整正文

输入：

```json
{
  "mailbox_id": "agent/instance-1",
  "unread_only": true,
  "cursor": 45,
  "limit": 20
}
```

输出：

```json
{
  "mailbox_id": "agent/instance-1",
  "messages": [
    {
      "message_id": "msg_001",
      "seq": 45,
      "subject": "Task handoff summary",
      "sender_id": "agent/instance-2",
      "created_at_ms": 1760000000000,
      "read_at_ms": null,
      "metadata": {
        "task_id": "task-123"
      }
    }
  ],
  "next_cursor": 44
}
```

规则：

- 摘要列表不包含完整 `body`
- 顺序应为 newest-first

### `mailbox.get_message`

用途：

- 获取完整消息正文

输入：

```json
{
  "message_id": "msg_001"
}
```

输出：

```json
{
  "message": {
    "message_id": "msg_001",
    "mailbox_id": "agent/instance-1",
    "seq": 45,
    "subject": "Task handoff summary",
    "body": "The indexing phase is complete. Continue from revision 18.",
    "sender_id": "agent/instance-2",
    "sender_label": "planner",
    "created_at_ms": 1760000000000,
    "read_at_ms": null,
    "metadata": {
      "task_id": "task-123",
      "execution_id": "exec-456"
    }
  }
}
```

### `mailbox.mark_read`

用途：

- 显式将消息标记为已读

输入：

```json
{
  "message_id": "msg_001"
}
```

输出：

```json
{
  "ok": true,
  "message_id": "msg_001",
  "read_at_ms": 1760000000100
}
```

规则：

- 必须是幂等的
- 重复调用不能多次减少 unread count

### `mailbox.send`

用途：

- 向另一个 mailbox 发送异步消息

输入：

```json
{
  "to_mailbox_id": "agent/instance-1",
  "subject": "Task handoff summary",
  "body": "The indexing phase is complete. Continue from revision 18.",
  "metadata": {
    "task_id": "task-123",
    "execution_id": "exec-456"
  },
  "idempotency_key": "handoff-task-123-r18"
}
```

输出：

```json
{
  "message_id": "msg_001",
  "mailbox_id": "agent/instance-1",
  "seq": 45,
  "created_at_ms": 1760000000000
}
```

规则：

- sender identity 由 runtime context 派生，不直接信任模型输入
- `idempotency_key` 可选，但建议支持

## Proto 草案

建议的 `proto/sms/mailbox.proto` 草案如下：

```proto
syntax = "proto3";

package sms;

// Mailbox aggregate state / 邮箱聚合状态
message MailboxState {
  string mailbox_id = 1;       // Stable mailbox id / 稳定邮箱 ID
  uint64 latest_seq = 2;       // Latest message sequence / 最新消息序号
  uint64 unread_count = 3;     // Unread message count / 未读消息数量
  uint64 updated_at_ms = 4;    // Last update timestamp / 最后更新时间
}

// Mailbox message / 邮件消息
message MailMessage {
  string message_id = 1;                     // Unique message id / 唯一消息 ID
  string mailbox_id = 2;                    // Owning mailbox id / 所属邮箱 ID
  uint64 seq = 3;                           // Mailbox-local sequence / 邮箱内序号
  string subject = 4;                       // Subject / 主题
  string body = 5;                          // Body / 正文
  string sender_id = 6;                     // Sender identity / 发送方标识
  optional string sender_label = 7;         // Sender label / 发送方标签
  uint64 created_at_ms = 8;                 // Creation timestamp / 创建时间
  optional uint64 read_at_ms = 9;           // Read timestamp / 已读时间
  map<string, string> metadata = 10;        // Extensible metadata / 可扩展元数据
}

// Get mailbox state request / 获取邮箱状态请求
message GetMailboxStateRequest {
  string mailbox_id = 1;                    // Target mailbox / 目标邮箱
  optional uint64 since_seq = 2;            // Optional new-mail cursor / 可选新邮件游标
}

// Get mailbox state response / 获取邮箱状态响应
message GetMailboxStateResponse {
  MailboxState state = 1;                   // Aggregate mailbox state / 聚合邮箱状态
  bool has_unread = 2;                      // Whether unread mail exists / 是否存在未读邮件
  bool has_new = 3;                         // Whether new mail exists / 是否存在新邮件
}

// List mailbox messages request / 列出邮箱消息请求
message ListMailboxMessagesRequest {
  string mailbox_id = 1;                    // Target mailbox / 目标邮箱
  bool unread_only = 2;                     // Only unread messages / 仅未读消息
  optional uint64 cursor = 3;               // Pagination cursor / 分页游标
  uint32 limit = 4;                         // Page size / 分页大小
}

// Message summary / 消息摘要
message MailMessageSummary {
  string message_id = 1;                    // Unique message id / 唯一消息 ID
  uint64 seq = 2;                           // Mailbox-local sequence / 邮箱内序号
  string subject = 3;                       // Subject / 主题
  string sender_id = 4;                     // Sender identity / 发送方标识
  optional string sender_label = 5;         // Sender label / 发送方标签
  uint64 created_at_ms = 6;                 // Creation timestamp / 创建时间
  optional uint64 read_at_ms = 7;           // Read timestamp / 已读时间
  map<string, string> metadata = 8;         // Extensible metadata / 可扩展元数据
}

// List mailbox messages response / 列出邮箱消息响应
message ListMailboxMessagesResponse {
  string mailbox_id = 1;                    // Target mailbox / 目标邮箱
  repeated MailMessageSummary messages = 2; // Message summaries / 消息摘要列表
  optional uint64 next_cursor = 3;          // Next page cursor / 下一页游标
}

// Get mailbox message request / 获取消息详情请求
message GetMailboxMessageRequest {
  string message_id = 1;                    // Unique message id / 唯一消息 ID
}

// Get mailbox message response / 获取消息详情响应
message GetMailboxMessageResponse {
  MailMessage message = 1;                  // Full message / 完整消息
}

// Mark mailbox message read request / 标记消息已读请求
message MarkMailboxMessageReadRequest {
  string message_id = 1;                    // Unique message id / 唯一消息 ID
}

// Mark mailbox message read response / 标记消息已读响应
message MarkMailboxMessageReadResponse {
  bool ok = 1;                              // Whether the update succeeded / 是否成功
  string message_id = 2;                    // Unique message id / 唯一消息 ID
  optional uint64 read_at_ms = 3;           // Effective read timestamp / 生效的已读时间
}

// Send mailbox message request / 发送消息请求
message SendMailboxMessageRequest {
  string to_mailbox_id = 1;                 // Receiver mailbox / 接收方邮箱
  string subject = 2;                       // Subject / 主题
  string body = 3;                          // Body / 正文
  map<string, string> metadata = 4;         // Extensible metadata / 可扩展元数据
  optional string idempotency_key = 5;      // Optional idempotency key / 可选幂等键
  string sender_id = 6;                     // Derived sender id / 派生的发送方 ID
  optional string sender_label = 7;         // Derived sender label / 派生的发送方标签
}

// Send mailbox message response / 发送消息响应
message SendMailboxMessageResponse {
  string message_id = 1;                    // Unique message id / 唯一消息 ID
  string mailbox_id = 2;                    // Receiver mailbox / 接收方邮箱
  uint64 seq = 3;                           // Assigned mailbox sequence / 分配的邮箱序号
  uint64 created_at_ms = 4;                 // Creation timestamp / 创建时间
}

// Mailbox service / 邮箱服务
service MailboxService {
  rpc GetMailboxState(GetMailboxStateRequest) returns (GetMailboxStateResponse);
  rpc ListMailboxMessages(ListMailboxMessagesRequest) returns (ListMailboxMessagesResponse);
  rpc GetMailboxMessage(GetMailboxMessageRequest) returns (GetMailboxMessageResponse);
  rpc MarkMailboxMessageRead(MarkMailboxMessageReadRequest) returns (MarkMailboxMessageReadResponse);
  rpc SendMailboxMessage(SendMailboxMessageRequest) returns (SendMailboxMessageResponse);
}
```

## 幂等策略

v1 中只有 `send` 需要显式幂等支持。

建议规则：

- 如果提供了 `idempotency_key`，则按 sender + target mailbox + idempotency key 存一条 dedupe record
- 重试时直接返回已存在的 message 结果

建议 key：

```text
mailbox:send_dedupe:{sender_id}:{mailbox_id}:{idempotency_key}
```

这已经足够处理 retry 行为，不需要引入更复杂的通用 command framework。

## Runtime 集成方案

### Tool listing path

当 runtime 为 chat session 准备 MCP tools 时：

1. 加载 builtin providers
2. 列出 builtin tools
3. 根据当前 registry snapshot 与 policy 加载 external MCP tools
4. 将两者合并成一个 presented tool catalog

### Tool execution path

当发生 tool call 时：

1. 先解析目标属于 builtin 还是 external MCP
2. 如果是 builtin，则分发给 `BuiltinMcpProvider`
3. 如果是 external，则继续使用现有 transport-backed MCP client path

这样可以让整个改动面保持尽可能小。

## 所需 Runtime Context

builtin mailbox 调用需要使用 runtime 派生出的可信上下文，而不是依赖模型输入：

- 当前 `instance_id`
- 如果存在，则当前 `task_id`
- 如果需要，则当前 node 或 execution 标识

建议上下文对象：

```rust
pub struct BuiltinToolContext {
    pub instance_id: String,
    pub task_id: Option<String>,
    pub execution_id: Option<String>,
}
```

这个上下文用于派生：

- 默认 mailbox id
- sender identity
- 可选 metadata 补充信息

## 排序与分页

建议排序规则：

- `list_messages` 使用 newest-first

建议分页游标：

- 直接使用 `seq` 作为 cursor

cursor 规则：

- `cursor = N` 表示列出 `seq < N` 的消息

这样 v1 不需要引入 opaque pagination state。

## 失败语义

- 对不存在的 mailbox 调 `get_state` 时，返回 empty state，而不是 error
- 对不存在的 mailbox 调 `list_messages` 时，返回空列表
- 对未知 `message_id` 调 `get_message` 时，返回 not found
- 对未知 `message_id` 调 `mark_read` 时，返回 not found
- 对已经已读的消息再次 `mark_read` 时，返回 success，并携带原始 `read_at_ms`

这些规则可以让 MCP contract 更稳定，也更适合模型消费。

## 安全与信任模型

- sender identity 必须由 runtime 派生，而不是直接信任用户或模型输入
- mailbox id 是逻辑产品标识，不是文件系统路径
- `metadata` 在 v1 中保持小型、string-based
- `subject` 与 `body` 的最大长度应该在 service 层做限制
- mailbox RPC 应作为内部服务调用，而不是面向匿名外部暴露

## 为什么不直接使用 Process Messaging

runtime 的 process communication layer 适合执行面的协调，但它不是 mailbox 语义的正确 source of truth。

mailbox 需要：

- durability
- replayability
- cross-node visibility
- stable aggregate state

这些特性与 SMS 的 KV/service pattern 更匹配，而不是 process-local socket。

## 建议测试计划

最小测试集合：

- 即使 external MCP 被 disable，builtin `core` tools 仍然可见
- 对一个新 mailbox 调 `mailbox.get_state` 会返回 empty state
- `send -> list -> get -> mark_read` 闭环可用
- `mark_read` 是幂等的
- unread count 只在第一次 read 时变化
- `since_seq` 能正确反映 `has_new`
- 消息排序为 newest-first
- 分页 cursor 稳定
- 同一个 dedupe key 的 send 会返回同一条消息

建议测试落点：

- spearlet builtin MCP 单测
- SMS mailbox repository 单测
- SMS mailbox service 单测
- 一条聚焦的 builtin MCP 到 SMS mailbox 流程集成测试

## 分阶段实施计划

### Phase 1

- 增加 mailbox proto
- 增加 SMS mailbox repository 与 service
- 增加 builtin MCP provider 基础设施
- 增加 `core` provider
- 增加 mailbox tool schema 与 dispatch

### Phase 2

- 将 builtin `core` 接入 MCP tool listing 与 execution path
- 为 builtin visibility 与 mailbox end-to-end lifecycle 增加测试

### Phase 3

- 补全文档与 metrics
- 如果未来产品确实需要 push delivery，再考虑增加 mailbox events

## 未来扩展点

这个设计刻意为后续扩展留出空间，但不把这些复杂度提前引入 v1：

- `mailbox.delete`
- `mailbox.archive`
- conversation grouping
- 通过 artifact reference 支持附件
- 通过 unified event bus 提供 mailbox events
- 在 `core` 下继续增加 builtin capability

这些都不是初版实现所必需的。

## 最终建议

将 `core` 实现为 built-in MCP provider，并将 `mailbox` 实现为它的第一个 builtin domain，底层由 SMS mailbox service 做持久化支撑。

这个方案能保持架构整洁：

- external MCP 继续保持“外部、可配置”
- 系统原生能力保持“内部、始终可用”
- mailbox 拥有 durability 与跨 agent 可见性
- runtime 仍然模块化，后续扩展成本低
