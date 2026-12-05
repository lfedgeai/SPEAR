# Core MCP Mailbox Design

## Overview

This document defines a built-in `core` MCP provider and its first builtin capability, `mailbox`.

The goal is to provide a simple, durable, and non-hack asynchronous message mechanism for communication between agents. The capability must be:

- Built into the system rather than implemented as an external MCP server
- Always available and not disable-able
- Architecturally separate from user-managed MCP registry records
- Backed by a central durable store so messages can flow across agents, instances, and nodes
- Small in scope for v1, while keeping clean extension points for future builtin capabilities

This design builds on the existing MCP integration and SMS event/KV infrastructure. See related documents:

- [MCP Integration Architecture](./mcp-integration-architecture-en.md)
- [MCP Task Subset Design](./mcp-task-subset-design-en.md)
- [Runtime Communication Analysis](./runtime-communication-analysis-en.md)
- [Unified KV Architecture](./unified-kv-architecture-en.md)

## Design Goals

- Expose a built-in MCP provider with `server_id = core`
- Keep builtin MCP separate from the external MCP registry model
- Provide a mailbox capability for async inter-agent information passing
- Minimize moving parts and avoid speculative abstractions
- Keep module boundaries small and maintainable
- Preserve existing external MCP behavior
- Allow new builtin capabilities to be added later under `core`

## Non-Goals

- No full email product semantics
- No attachments in v1
- No threads or reply trees in v1
- No multi-recipient send in v1
- No complex ACL system in v1
- No push subscription or live streaming in v1
- No dependency on process-runtime direct socket messaging for mailbox durability

## Why `core` Must Be Built-In

The existing MCP registry is a user-manageable external-server registry. Its current record model describes transport-backed servers such as stdio and streamable HTTP. That model is correct for external MCP servers, but it is the wrong abstraction for system-native capabilities.

If `core` were inserted as a special registry record, the codebase would need special-case behavior in multiple layers:

- registry write and delete paths
- admin API and UI
- task policy filtering
- runtime tool injection
- disable/delete protection rules

That approach would couple unrelated concepts and create long-term maintenance debt.

Instead, `core` should be modeled as a built-in MCP provider that is composed into runtime MCP resolution, while external MCP servers continue to use the current registry-based path.

## High-Level Architecture

There are two MCP sources:

1. External MCP servers
   - Backed by the existing SMS MCP registry
   - Managed by registry sync and task/session policy
2. Built-in MCP providers
   - Constructed inside spearlet/runtime
   - Not represented as registry records
   - Always available when the runtime supports builtin MCP

For v1, there is one built-in provider:

- `core`

And one builtin capability under `core`:

- `mailbox`

The mailbox data itself is stored centrally in SMS through a mailbox service and KV-backed repository.

## Architectural Decision Summary

- `core` is always available
- `core` is not stored in MCP registry
- `core` is not disable-able through `mcp.enabled`
- `core` is not filtered by task `allowed_server_ids`
- `core` does not appear in registry-backed MCP discovery APIs because it is runtime-injected
- `mailbox` state is persisted centrally in SMS
- spearlet only hosts MCP presentation and dispatch
- SMS owns mailbox durability and query/update semantics

## Module Layout

Recommended new modules:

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

Optional integration touchpoints:

```text
src/spearlet/mcp/policy.rs
src/spearlet/execution/host_api/cchat.rs
src/spearlet/execution/host_api/core.rs
src/sms/service.rs
src/sms/grpc_server.rs
```

## Responsibilities By Layer

### spearlet builtin MCP layer

- Publish builtin MCP tool schemas
- Dispatch builtin MCP tool calls
- Resolve current agent identity and default mailbox
- Merge builtin tools with external MCP tools

### SMS mailbox layer

- Persist mailbox messages
- Read mailbox state and message lists
- Mark messages as read
- Maintain unread counts
- Optionally publish mailbox events later if the product needs push behavior

### shared contract layer

- Define mailbox gRPC/proto contract
- Define request and response schemas used by builtin MCP

## Core Interfaces

### Builtin MCP Provider Trait

This trait gives a minimal runtime boundary for builtin MCP providers.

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

The runtime should resolve tools from two sources:

- external MCP registry snapshot
- builtin provider registry

Suggested abstraction:

```rust
pub struct CompositeMcpCatalog {
    builtin: Arc<BuiltinMcpRegistry>,
    external: Arc<McpRegistrySyncService>,
}
```

This object is responsible for:

- listing all available tools for the current session
- preserving namespacing and collision rules
- dispatching tool calls to builtin or external targets

## Builtin `core` Provider

`CoreBuiltinProvider` owns system-native MCP capabilities.

Recommended internal shape:

```rust
pub struct CoreBuiltinProvider {
    mailbox: Arc<MailboxBuiltinDomain>,
}
```

It should expose namespaced tool names:

- `mailbox.get_state`
- `mailbox.list_messages`
- `mailbox.get_message`
- `mailbox.mark_read`
- `mailbox.send`

This keeps the `core` namespace clean and future-proof:

- `core.mailbox.*`
- `core.notifications.*`
- `core.context.*`

Only `mailbox` is implemented in v1.

## Mailbox Product Model

The mailbox capability behaves like a very small email inbox:

- an agent can check whether new mail exists
- an agent can check whether unread mail exists
- an agent can list messages
- an agent can read one message in full
- an agent can mark a message as read
- an agent can send a message to another mailbox

The design is intentionally asymmetric:

- `get_state` and `list_messages` are optimized for cheap polling
- `get_message` fetches full content only when needed
- `mark_read` is explicit and idempotent

## Mailbox Identity Model

Mailbox ids are strings with stable conventions.

Recommended v1 formats:

- `agent/{instance_id}`
- `task/{task_id}`
- `system/{name}`

Default behavior:

- If no mailbox id is provided, the runtime resolves the current agent mailbox as `agent/{instance_id}`
- Sending always requires an explicit target mailbox

This keeps the first version deterministic and easy to reason about.

## Mailbox Target Validation Policy

Different mailbox prefixes should not share exactly the same delivery semantics.

Recommended rules:

- `agent/{instance_id}`: check that the `instance` exists before send; do not require it to be currently online or active
- `task/{task_id}`: check that the `task` exists before send; do not require it to be currently active
- `system/{name}`: in v1 only require a non-empty stable namespace; do not depend on runtime instance existence, and evolve to explicit registration later if needed

This preserves two important properties at the same time:

- messages do not get delivered to obviously invalid or retired targets
- mailbox remains an asynchronous and decoupled communication primitive instead of degrading into a real-time channel that requires live recipients

It is not recommended for v1 to require targets to be active before send, because that would remove support for offline agents, pending tasks, and asynchronous system flows.

## Mailbox Lifecycle Policy

Mailbox lifecycle should differ by mailbox type:

- `agent/{instance_id}`: short-lived mailbox for runtime agents
- `task/{task_id}`: medium-lived mailbox for task-domain collaboration
- `system/{name}`: long-lived mailbox for stable system roles

Recommended deletion semantics:

- when an `instance` is deleted, do not hard-delete `agent/{instance_id}` immediately; mark it as orphaned first
- when a `task` is deleted, do not hard-delete `task/{task_id}` immediately; mark it as orphaned first
- `system/{name}` should not be cleaned up automatically when runtime resources disappear; it should be managed by its own retention or quota policy

Recommended orphaned semantics:

- orphaned mailboxes reject new sends
- orphaned mailboxes still allow reading, export, and audit
- orphaned mailboxes are garbage-collected after retention expires

This two-phase model is safer than physically deleting the mailbox as soon as the runtime object disappears:

- it preserves a short debugging and audit window
- it reduces race conditions between delete and send
- it keeps mailbox semantics simple instead of tightly coupling deletion to communication

## Data Model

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

## Time Semantics and Ordering

`MailMessage.created_at_ms` is the canonical time field for mailbox messages.

Recommended ordering rules:

- within one mailbox, messages are returned newest-first by default
- v1 can continue to use `seq desc` as the physical read order because `seq` is monotonic with write time inside a single mailbox
- the public contract should describe the behavior as "ordered by creation time descending" rather than exposing raw internal `seq` semantics

Recommended extension path:

- add explicit ordering parameters to `list_messages`, such as `created_at_ms asc|desc`
- if global ordering across mailboxes is required later, introduce a dedicated time index instead of depending on the current per-mailbox key order

## Why These Fields Are Enough

- `latest_seq` makes incremental new-mail checks cheap and deterministic
- `unread_count` makes unread detection cheap
- `read_at_ms` is enough for a clean read model in v1
- `metadata` gives extension room without bloating the top-level schema
- `message_id` supports direct lookup and idempotent APIs

No additional index is required in v1 for unread-only listing if mailbox sizes are expected to stay moderate.

These fields are also enough for basic lifecycle management:

- `created_at_ms` can drive message-level TTL cleanup
- `updated_at_ms` helps identify mailboxes that have been inactive for a long time
- `latest_seq` and `message_id` help GC keep cleanup and audit semantics consistent

## KV Storage Model

Recommended KV keys:

```text
mailbox:state:{mailbox_id}
mailbox:message:{mailbox_id}:{seq_padded}
mailbox:message_ref:{message_id}
```

Recommended value semantics:

- `mailbox:state:*` stores mailbox aggregates
- `mailbox:message:*` stores the full message record
- `mailbox:message_ref:*` resolves message id to mailbox id and sequence

`seq_padded` should be lexicographically sortable, for example:

```text
00000000000000000123
```

This preserves range scan order using the current KV abstraction.

To support future lifecycle management, it is recommended to reserve these optional key families as well:

```text
mailbox:lifecycle:{mailbox_id}
mailbox:send_dedupe:{sender_id}:{mailbox_id}:{idempotency_key}
```

Where:

- `mailbox:lifecycle:*` can store governance fields such as `mailbox_type`, `orphaned_at_ms`, and `retention_until_ms`
- `mailbox:send_dedupe:*` supports idempotent send and should be cleaned up together with mailbox GC

## Repository Shape

Recommended repository interface:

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

The repository should stay storage-centric. Validation, defaults, and idempotency policy belong in the service layer.

## Service Shape

Recommended service interface:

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

Service responsibilities:

- normalize mailbox ids
- validate limits and cursor values
- enforce idempotency for send
- maintain aggregate state correctly
- define response shape for builtin MCP consumers
- enforce target existence or registration checks for `agent/task/system` mailboxes
- reject new sends to orphaned mailboxes in the send path

## Retention and GC

Mailbox lifecycle management should be handled by a background SMS task.

Recommended minimum policy:

- clean up expired messages by message-level TTL instead of only looking at mailbox-level last update time
- once all messages are gone and the mailbox is orphaned, delete mailbox state as well
- when a mailbox is deleted, also remove related `message_ref` and `send_dedupe` records

Recommended default retention direction:

- `agent/{instance_id}`: short retention
- `task/{task_id}`: medium retention
- `system/{name}`: long retention or mailbox-specific retention

Recommended background flow:

1. scan mailbox lifecycle and state records
2. determine whether each mailbox is active or orphaned
3. delete messages older than TTL
4. recompute mailbox aggregate state
5. if the mailbox is orphaned and empty, delete its state, lifecycle, and dedupe records

This allows mailbox to support asynchronous collaboration while still reclaiming old data from the system side in a controlled way.

## MCP Tool Contract

### `mailbox.get_state`

Purpose:

- cheap mailbox polling

Input:

```json
{
  "mailbox_id": "agent/instance-1",
  "since_seq": 42
}
```

Output:

```json
{
  "mailbox_id": "agent/instance-1",
  "latest_seq": 45,
  "unread_count": 2,
  "has_unread": true,
  "has_new": true
}
```

Rules:

- `mailbox_id` is optional and defaults to the current agent mailbox
- `has_new = latest_seq > since_seq` when `since_seq` is provided

### `mailbox.list_messages`

Purpose:

- list message summaries without full body fetch

Input:

```json
{
  "mailbox_id": "agent/instance-1",
  "unread_only": true,
  "cursor": 45,
  "limit": 20
}
```

Output:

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

Rules:

- summaries do not include full `body`
- order should be newest-first

### `mailbox.get_message`

Purpose:

- fetch full message content

Input:

```json
{
  "message_id": "msg_001"
}
```

Output:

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

Purpose:

- explicitly mark a message as read

Input:

```json
{
  "message_id": "msg_001"
}
```

Output:

```json
{
  "ok": true,
  "message_id": "msg_001",
  "read_at_ms": 1760000000100
}
```

Rules:

- must be idempotent
- repeated calls must not decrement unread counts multiple times

### `mailbox.send`

Purpose:

- send an async message to another mailbox

Input:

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

Output:

```json
{
  "message_id": "msg_001",
  "mailbox_id": "agent/instance-1",
  "seq": 45,
  "created_at_ms": 1760000000000
}
```

Rules:

- sender identity is derived from runtime context rather than trusted directly from model input
- `idempotency_key` is optional but recommended

## Proto Draft

Suggested `proto/sms/mailbox.proto` draft:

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

## Idempotency Strategy

Only `send` needs explicit idempotency support in v1.

Recommended rule:

- if `idempotency_key` is present, store a dedupe record keyed by sender + target mailbox + idempotency key
- repeated calls return the existing message result

Suggested key:

```text
mailbox:send_dedupe:{sender_id}:{mailbox_id}:{idempotency_key}
```

This is enough to handle retry behavior without introducing a generalized command framework.

## Runtime Integration Plan

### Tool listing path

When the runtime prepares MCP tools for a chat session:

1. load builtin providers
2. list builtin tools
3. load external MCP tools from current registry snapshot and policy
4. merge both sets into one presented tool catalog

### Tool execution path

When a tool call is requested:

1. resolve whether the target belongs to builtin or external MCP
2. if builtin, dispatch to `BuiltinMcpProvider`
3. if external, keep using the existing transport-backed MCP client path

This minimizes changes to the rest of the stack.

## Required Runtime Context

Builtin mailbox calls need trusted context derived from runtime, not from model input:

- current `instance_id`
- current `task_id` if present
- current node or execution identifiers if needed for metadata

Suggested context object:

```rust
pub struct BuiltinToolContext {
    pub instance_id: String,
    pub task_id: Option<String>,
    pub execution_id: Option<String>,
}
```

This context allows the builtin layer to derive:

- default mailbox id
- sender identity
- optional metadata enrichment

## Ordering and Pagination

Recommended ordering:

- newest-first for `list_messages`

Recommended cursor:

- use `seq` as the cursor

Cursor rule:

- `cursor = N` means list messages with `seq < N`

This avoids opaque pagination state for v1.

## Failure Semantics

- `get_state` on a missing mailbox returns an empty state rather than an error
- `list_messages` on a missing mailbox returns an empty list
- `get_message` on an unknown message id returns not found
- `mark_read` on an unknown message id returns not found
- `mark_read` on an already-read message returns success with the original `read_at_ms`

These rules keep the MCP contract stable and model-friendly.

## Security and Trust Model

- sender identity must be derived by the runtime, not accepted as trusted user-model input
- mailbox ids are logical product identifiers, not filesystem paths
- metadata should remain small and string-based in v1
- maximum subject/body lengths should be enforced in the service layer
- mailbox RPCs should be internal service calls rather than public anonymous endpoints

## Why Not Use Direct Process Messaging

The runtime process communication layer is useful for execution-plane coordination, but it is not the correct source of truth for mailbox semantics.

Mailbox requires:

- durability
- replayability
- cross-node visibility
- stable aggregate state

Those properties are already aligned with SMS KV/service patterns, not with process-local sockets.

## Suggested Test Plan

Minimum tests:

- builtin `core` tools are visible even when external MCP is disabled
- `mailbox.get_state` returns empty state for a new mailbox
- `send -> list -> get -> mark_read` works end-to-end
- `mark_read` is idempotent
- unread count changes correctly on first read only
- `since_seq` correctly reports `has_new`
- message ordering is newest-first
- pagination cursor is stable
- send idempotency returns the same message for the same dedupe key

Suggested test placement:

- spearlet builtin MCP unit tests
- SMS mailbox repository unit tests
- SMS mailbox service unit tests
- one focused integration test for builtin MCP to SMS mailbox flow

## Incremental Implementation Plan

### Phase 1

- add mailbox proto
- add SMS mailbox repository and service
- add builtin MCP provider infrastructure
- add `core` provider
- add mailbox tool schemas and dispatch

### Phase 2

- wire builtin `core` into MCP tool listing and execution path
- add tests for builtin visibility and end-to-end mailbox lifecycle

### Phase 3

- refine docs and metrics
- optionally add mailbox events if product push delivery is later required

## Future Extension Points

This design intentionally leaves room for later additions without polluting v1:

- `mailbox.delete`
- `mailbox.archive`
- conversation grouping
- attachments via artifact references
- mailbox events through the unified event bus
- additional builtin capabilities under `core`

None of these are required for the initial implementation.

## Final Recommendation

Implement `core` as a built-in MCP provider and `mailbox` as its first builtin domain backed by an SMS mailbox service.

This keeps the architecture clean:

- external MCP remains external and configurable
- system-native capability remains internal and always available
- mailbox gets durability and cross-agent visibility
- the runtime stays modular and easy to extend
