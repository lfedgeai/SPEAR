# 对象安全删除与消费者跟踪设计

本文提出 SMS 对象生命周期管理的下一阶段设计，使 object 删除具备安全性、可解释性，并与 task 生命周期保持一致。

## 问题

当前对象模型已经允许 task executable 通过结构化 `object_key` 引用 object，但 object 删除仍然只检查：

- `ref_count > 0`
- `pinned = true`

这对 task 安全来说还不够，因为：

- task 可能已经引用了 object，但 object 的 `ref_count` 仍然是 `0`
- 删除该 object 后，task 只会在之后的运行时或 readiness 校验里才暴露故障
- 运维人员当前看不到“到底哪些 task 正在依赖这个 object”

因此当前模型更像“先删除，再在事后发现损坏”，而目标模型应该是“先评估影响，再阻断或显式 override”。

## 当前状态

当前仓库已经落地了面向 `task_executable` consumer 的 Phase 2：

- `DELETE /admin/api/objects/{key}` 在权威 consumer store 里仍有活跃 consumer 时会拒绝删除
- `GET /admin/api/objects/{key}` 现在返回 `active_consumer_count`、`blocking_delete` 和 `consumer_kinds`
- `GET /admin/api/objects/{key}/consumers` 现在从持久化 consumer store 读取，而不是扫描 task 快照
- task register / update / delete 生命周期现在会自动维护 consumer records
- HTTP gateway 和 Web Admin 现在复用 runtime 注入的同一份 repository，而不是再按配置创建第二份 store
- Web Admin 增加 `Used By` 区域，并在存在活跃 task consumer 时禁用删除

剩余的后续工作是把同一模型扩展到 task executable 之外的新 consumer 类型。

## 目标

该设计应当：

1. 阻止删除仍被有效 task 配置引用的 object
2. 展示哪些 task 与 execution 正在依赖该 object
3. 让 object 生命周期与 task 生命周期保持一致
4. 避免把业务引用语义与存储保留语义混在一起
5. 为未来更多 consumer kind 留出扩展空间

## 非目标

这一阶段不做：

- 重做完整 object catalog key 格式
- 删除 `ref_count` 或 `pinned`
- 在删除 object 时自动级联删除 task
- 一次性解决 execution artifact 的全部 GC 策略

## 设计原则

### 1. 消费者关系是一等模型

Object 使用关系应该由显式 consumer record 表达，而不是靠字符串约定或临时扫描推断。

### 2. 业务引用与存储保留不是一回事

业务引用回答的是“谁依赖这个 object”。

存储保留回答的是“这些字节是否还应该保留”。

两者相关但不相同，因此不应强行压成同一个计数器。

### 3. 安全删除应当是默认行为

只要 object 仍存在活跃 consumer，普通删除就必须返回结构化冲突。

### 4. 影响范围必须可见

运维人员应该在删除前看到 object 的 consumers，而不是等 task 变成 blocked 之后才知道。

## 建议模型

### Object 元数据

继续保留现有 object 元数据，例如：

- `key`
- `classification`
- `state`
- `ref_count`
- `pinned`

### Object Consumer Record

新增由 SMS 维护的权威关系记录：

```text
ObjectConsumerRecord
- object_key
- consumer_kind
- consumer_id
- consumer_display_name
- consumer_status
- task_id (optional)
- execution_id (optional)
- created_at_ms
- updated_at_ms
```

### Consumer Kind

初始支持：

- `task_executable`
- `execution_artifact`

未来可以继续增加，而不需要重做删除协议。

### Consumer Status

推荐状态：

- `active`
- `releasing`
- `released`

对于删除校验来说，只有 `active` 会阻止普通删除。

## 生命周期规则

### 创建 Task

当 task 创建时写入 executable object 引用：

- 创建一条 `task_executable` consumer record
- 状态保持为 `active`

### 更新 Task

当 task executable 发生变化时：

- 把旧 consumer 标记为 `released`
- 创建或激活新的 consumer

### 删除 Task

当 task 删除开始时：

- 只要 task 逻辑上仍存在，就继续保持 consumer 为 `active`

当 task 删除真正 finalize 完成后：

- 把对应 consumer 标记为 `released`

这与当前 task 删除模型保持一致，因为 task cleanup 可能要等到 runtime 状态完全 reconcile 后才算真正完成。

### Execution Artifact

Execution artifact 在初期仍可以继续使用 `ref_count` 与基于分类的清理逻辑。

如果后续确有需要，再迁移到同一套 consumer 模型。

## 删除策略

### 默认删除

`DELETE /admin/api/objects/{key}` 应当：

1. 读取 object metadata
2. 读取 active consumer records
3. 若存在 active consumers，则拒绝删除
4. 若 object 被 pinned，则拒绝删除
5. 只有在 object 没有 active consumers 且未 pinned 时才真正删除

### 冲突响应

推荐失败结构：

```json
{
  "success": false,
  "error": "OBJECT_IN_USE",
  "message": "object is still referenced by active consumers",
  "consumers": [
    {
      "kind": "task_executable",
      "consumer_id": "task-123",
      "task_id": "task-123",
      "consumer_status": "active",
      "task_status": "running",
      "active_instances": 1,
      "running_executions": 1
    }
  ]
}
```

### Force Delete

第一阶段不建议提供。

如果后续要加，应该满足：

- 仅 admin 可用
- 需要显式 `force=true`
- 必须写审计日志
- 如果 running execution 直接依赖该 object，仍然拒绝删除

## API 增量

### 查询 Object Consumers

- `GET /admin/api/objects/{key}/consumers`

当前响应形态：

```json
{
  "key": "obj-1",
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

### 扩展 Object Detail

`GET /admin/api/objects/{key}` 现在已经包含一个轻量摘要：

- `active_consumer_count`
- `blocking_delete`
- `consumer_kinds`

完整 consumers 列表仍保留在独立 endpoint。

## UI 设计

### Object Detail

增加 `Used By` 区域，展示：

- consumer kind
- task 名称或 task ID
- task 状态
- 可用时的 endpoint

### Delete Dialog

删除前弹窗应展示：

- 当前是否被阻断
- 有多少 consumers
- 会影响哪些 task

### 页面跳转

增加双向跳转：

- object detail -> task detail
- task detail -> referenced object detail

## 为什么不能只靠 `ref_count`

只依赖 `ref_count` 太弱，因为它不能可靠回答：

- 哪个 task 正在使用这个 object
- 这条引用是否仍然有效
- 这次影响到底只是 retention 问题，还是业务语义上的破坏

更合理的做法是保留 `ref_count` 负责 retention，同时用显式 consumer record 负责业务安全。

## 迁移计划

### Phase 1：安全止血

- 删除前扫描当前 task 是否引用 `object_key`
- 只要存在引用就阻断删除
- 返回结构化冲突和阻断 task 列表
- 在管理端详情和 `Used By` UI 中暴露扫描结果

状态：已实现。

### Phase 2：一等 Consumer Store

- 增加持久化 object consumer records
- 在 task create / update / status change / delete finalization 时自动维护
- 用权威 consumer store 替换按需 task 扫描
- 保持 `GET /admin/api/objects/{key}/consumers` 由这些 records 驱动
- 保留 released history，但只有 active records 会阻断删除

状态：已针对 `task_executable` consumers 实现。

### Phase 3：高级生命周期控制

- 增加 object 删除尝试的审计日志
- 考虑 soft-delete 或 archived 状态
- 视需要增加受保护的 admin override

## 推荐方向

最干净的设计是：

- 显式 object consumer records
- task 生命周期自动维护 `task_executable` consumer
- object 删除被 active consumers 阻断
- UI 永远能展示“这个 object 正在被谁使用”

这样可以让控制面的行为更可预测，也避免 task 断裂只在 object 被删之后才出现。

## 相关文档

- [object-storage-admin-api-zh.md](./object-storage-admin-api-zh.md)
- [object-storage-frontend-design-zh.md](./object-storage-frontend-design-zh.md)
- [rustfs-object-storage-design-zh.md](./rustfs-object-storage-design-zh.md)
