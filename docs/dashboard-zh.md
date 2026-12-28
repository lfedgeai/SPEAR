# 全局 Dashboard

## 页面展示

沿用现有 Web Admin 框架，提供六张资源卡片（Instances、Nodes、Projects、
Tasks、Objects、MCP）、两张 SVG 环形图、运行时关注事项与 MCP 目录构成。
布局随可用宽度调整，复用现有主题；文字、数量、百分比与可访问图表描述
共同表达状态，不只依赖颜色。页面活跃时每 15 秒刷新，也支持手动刷新。

任务页展示活跃实例。展开图例中的任一终止分类，可检查持久化记录，
即使心跳已过期也可查看。每条记录显示最后心跳，并链接到现有实例详情页。

节点图表反映 SMS 注册表的状态，不代表 Spearlet 已收到应答。注册、更新、删除节点
及心跳恢复时，SMS 先释放注册表写锁，再核对任务分配。排查注册超时后，应在
Spearlet 日志中确认先出现 `Successfully registered with SMS`，随后出现
`Heartbeat ACK`（debug 级别），而不只看页面是否在线。

## 数据源与失败语义

`GET /admin/api/dashboard` 复用现有管理端认证中间件。
BFF 并行读取六个数据源，每个数据源独立设置五秒超时：

| 字段 | 权威数据源 |
| --- | --- |
| `instances` | ExecutionIndexService 的 `GetInstanceOverview`，读取持久化实例记录 |
| `nodes` | NodeService 的完整注册节点快照 |
| `projects` | ProjectService 的全局 `total_count`，包含子项目 |
| `tasks` | TaskService 的全局 `total_count` |
| `objects` | 共享 BlobStore 的 `total_count`，不包含 ProjectFS |
| `mcp.external` | 外部 MCP 注册目录，排除保留的内建 ID |
| `mcp.builtin` | 共享内建能力描述符 |

可能失败的数据源采用 `{data, error}`。成功的空资源集合返回真实零值；
错误或超时返回 `data: null` 与通用错误，详细诊断保留在服务端日志。
一个数据源失败不会抹掉其他成功结果。外部 MCP 不可用时仍显示真实内建
数量，但总数未知。目录数量表示配置，不代表连接健康或 Task 授权。

缺失计数显示横线；图表明确区分加载中、不可用和真实零值的灰色空环。
不估算状态分布，也不把数据缺失当成健康证据。整次刷新失败时保留最后
成功快照，并明确提示数据可能过期。

## 健康口径

- 实例分类互斥：健康（心跳有效的 Running + Idle）、心跳过期的 Running/Idle、
  心跳有效的终止中、心跳过期的终止中、未知。不计入已终止记录。
  心跳过期不等于确认终止，也不改变持久化状态。
- `GET /admin/api/dashboard/terminations?stale=true` 查询心跳过期的终止记录；
  `false` 查询心跳有效的终止记录。将 `next` 作为下一页的 `after`（每页 20 条，
  按实例 ID 排序）。计数与分页复用同一分类规则，每次请求独立采样，不冻结快照。
- 实例心跳缺失、非正数或位于未来时为 Unknown。新鲜度复用实例索引
  阈值，恰好等于阈值仍有效。
- 节点分为 Online、Offline、Maintenance、Unknown。Online/active
  要求心跳为正数、不在未来，且未超过 `heartbeat_timeout`。在线节点
  心跳过期归为 Offline；Maintenance 独立保留。
- 这是控制面存活状态，不是应用就绪探针或执行成功率。关注事项覆盖
  心跳过期实例、离线节点及未知状态。

## 架构与限制

分类及阈值由服务端负责。前端拆分为传输、计数校验、图表和详情模块，
不引入图表依赖。`sampled_at_ms` 是聚合开始时间；各源独立采样，不是
全局事务快照，请求期间数据可能变化。

实例查询扫描现有持久化索引，包含执行派生投影。匹配执行已终止的投影
会被排除，但不修改存储记录。该查询不直接探测每个 worker。
即使只查询总数，现有列表实现也可能扫描完整目录。当前不引入统计缓存
或新存储索引，大规模部署负载仍需测量。

## 验证

测试覆盖分类边界、未知时间戳及枚举、终止记录排除、数据源错误及超时、
真实 HTTP 到 gRPC 聚合、API 认证及取消、加载、真实零值、部分失败、
刷新过期提示和不完整分布。测试夹具与生产资源隔离。

参见 [Web Admin 概览](web-admin-overview-zh.md)。
