# 对象存储管理台 API

本文档说明当前 SMS Web Admin 为对象域提供的管理台接口。

这组接口是对象系统前端化改造的第一阶段实现，目标是：

- 让前端围绕 `Objects` 域工作
- 提供独立于旧 `files` 页面语义的管理台接口
- 在底层对象后端尚未完全重构前，先通过兼容层复用现有文件存储

## 设计定位

当前这组 API 是“对象管理台兼容层”，而不是最终版对象服务协议。

当前特征：

- 路径使用 `/admin/api/objects*`
- 返回模型已经对齐前端对象域
- 底层仍复用现有文件存储目录
- `key` 当前等于兼容层文件 ID
- `state/ref_count/pinned` 目前提供的是兼容默认值
- 每个对象现在都会携带稳定的 `classification` 元数据，因此即使底层继续复用同一 blob backend，也能把上传对象与 execution artifacts 分层

## 路由

### 列出对象

- `GET /admin/api/objects`

查询参数：

- `prefix`
- `source`
- `kind`
- `usage`
- `executable_type`
- `limit`
- `page_token`

响应示例：

```json
{
  "items": [
    {
      "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
      "name": "tool.wasm",
      "size": 12345,
      "updated_at": 1756656000,
      "state": "ready",
      "ref_count": 1,
      "pinned": false,
      "classification": {
        "source": "user_uploaded",
        "kind": "executable_wasm",
        "task_executable_types": ["wasm"]
      }
    }
  ],
  "total_count": 1,
  "next_page_token": null
}
```

### 获取对象 metadata

- `GET /admin/api/objects/{key}`

响应示例：

```json
{
  "found": true,
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "size": 12345,
  "state": "ready",
  "ref_count": 1,
  "pinned": false,
  "active_consumer_count": 1,
  "blocking_delete": true,
  "consumer_kinds": ["task_executable"],
  "name": "tool.wasm",
  "created_at": 1756656000,
  "updated_at": 1756656000,
  "classification": {
    "source": "user_uploaded",
    "kind": "executable_wasm",
    "task_executable_types": ["wasm"]
  }
}
```

这个轻量删除影响摘要当前由权威 object-consumer store 支撑。完整的 consumer 列表仍然通过下面的独立接口返回。

### 获取对象 Consumers

- `GET /admin/api/objects/{key}/consumers`

响应示例：

```json
{
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "active_consumer_count": 1,
  "blocking_delete": true,
  "consumers": [
    {
      "kind": "task_executable",
      "consumer_id": "task-123",
      "consumer_display_name": "demo-task",
      "consumer_status": "active",
      "task_id": "task-123",
      "task_name": "demo-task",
      "task_status": "active",
      "endpoint": "demo-endpoint"
    }
  ]
}
```

### 下载对象内容

- `GET /admin/api/objects/{key}/content`

返回对象二进制内容。

### 上传对象

- `POST /admin/api/objects`

请求体：

- 直接上传二进制内容
- 可通过 header 传递：
  - `Content-Type`
  - `x-file-name`
- 管理台上传路径会把 WASM 文件分类为 `executable_wasm`，其它文件分类为 `generic_file`

响应示例：

```json
{
  "success": true,
  "id": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "name": "tool.wasm",
  "uri": "object://8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d"
}
```

### 删除对象

- `DELETE /admin/api/objects/{key}`

响应示例：

```json
{
  "success": true
}
```

删除规则：

- `ref_count > 0` 时拒绝删除
- `pinned = true` 时拒绝删除
- 只要仍有活跃 task consumer 引用该对象，就拒绝删除
- 拒绝时返回 `error = "OBJECT_IN_USE"` 以及阻断的 consumer 列表

### Retain 对象

- `POST /admin/api/objects/{key}/retain`

响应示例：

```json
{
  "success": true,
  "key": "8d4b8f8d-0f33-4f82-a8e0-5b4e0f8b6f1d",
  "ref_count": 1,
  "pinned": false,
  "state": "ready"
}
```

### Release 对象

- `POST /admin/api/objects/{key}/release`

当引用计数已经为 `0` 时会返回失败消息。

### Pin 对象

- `POST /admin/api/objects/{key}/pin`

### Unpin 对象

- `POST /admin/api/objects/{key}/unpin`

### 获取对象存储状态

- `GET /admin/api/object-storage/status`

响应示例：

```json
{
  "backend": "local-fs-blobstore",
  "healthy": true,
  "message": "OpenDAL LocalFS content with authoritative KV metadata"
}
```

## 当前接口边界

当前对象管理台接口已经收敛为：

- `/admin/api/objects*` 是新的前端对象域接口
- 一个 `KvBlobStore` 实现共同生命周期，LocalFS 和 RustFS 内容均由 OpenDAL 访问

RPC、HTTP Gateway 与 Admin 共享此实例及其权威 KV metadata。
切换内容后端不需要重写 API handler。

## 当前限制

当前实现仍有以下限制：

- 对象键为规范 UUID，任务页面提交结构化对象引用。
- `retain/release/pin/unpin` 在 KV 中原子持久化，活跃消费者同样阻止删除。
- 列表保留精确总数及 offset 语义，但拒绝超过 1000 的 limit。
- 单 SMS 生命周期协调不支持多个 SMS 并发写者。
- 不导入旧 sidecar，首次激活要求内容与 metadata 命名空间均为空。

## 后续演进

先在代表性负载下测量原生缓存/RSS 与冷列表延迟，再决定是否引入额外
缓存或查询索引。参见 [Objects 存储](objects-storage-zh.md)。

## 相关文档

- [object-storage-frontend-design-zh.md](./object-storage-frontend-design-zh.md)
- [rustfs-object-storage-design-zh.md](./rustfs-object-storage-design-zh.md)
- [object-safe-deletion-design-zh.md](./object-safe-deletion-design-zh.md)
- [web-admin-ui-guide-zh.md](./web-admin-ui-guide-zh.md)
