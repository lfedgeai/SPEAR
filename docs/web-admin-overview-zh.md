# 管理页面概览

本文概述 `spear-next` 当前版本的 Web 管理页面。

## 能力

- 独立端口（默认 `127.0.0.1:8081`），Axum 路由提供接口
- 节点列表（搜索、排序、分页）
- AI Backends 控制页（backend 定义与 placement）
- 共享 Credentials 控制页（供 AI Backends 与 MCP servers 复用的鉴权引用）
- AI Models 列表（只读聚合视图；区分 Local/Remote，并支持详情页）
- AI Backends 页面内置 `Backends` / `Model Views` 双视图切换
- 统一的 task 创建入口：`Create`
  - 先进入 task template picker
  - 选中模板后进入带默认值的精简 task 创建表单
  - 偏专家向的 `Custom` 放在 picker 的 `Advanced` 分组下，并且进入后默认展开高级字段
- 统一的 backend 创建入口：`Add Backend`
  - 先进入 template picker
  - template picker 按 `Chat` / `ASR` / `Realtime ASR` / `Advanced` 分组
  - `Chat` 分组现在按 `OpenAI API`、`DeepSeek API`、`TokenRhythm API`、`Qwen API`、`Other OpenAI Compatible`、`Ollama Endpoint` 的顺序展示
  - 常用模板打开精简向导
  - `Custom Backend` 才打开完整编辑器
  - 完整编辑器中的 `provider` 只表示 canonical family；`DeepSeek/TokenRhythm/Other OpenAI Compatible` 这类名称只停留在模板层
- backend 详情页面板：
  - placements
  - node status
  - read model views
- MCP server 管理
  - 通过同一个 transport-aware 弹窗创建 `Local Command`（`stdio`）与 `Remote HTTP`（`streamable_http`）两类 server
  - 新建 MCP 草稿默认选中 `Remote HTTP`，让更常见的托管 server 路径开箱即用，无需先切 transport
- `TokenRhythm API` 精简模板
  - 根据公开的 `/v1/chat/completions` endpoint 形态，默认预填 `base_url = https://tokenrhythm.studio/v1`
  - 继续通过 `credential_ref` 复用标准 OpenAI-compatible Bearer Token 鉴权流
- Execution History 页面
  - execution detail 页面现在支持对终态运行执行 `Delete history`，会永久删除归档记录、日志、captures 与 artifacts
  - history 表格行也提供删除动作，运维人员无需逐个打开详情页就能清理 archive 条目
- [全局 Dashboard](dashboard-zh.md)：六张资源卡片、实例和节点健康图、
  关注事项及 MCP 目录计数；不可用数据绝不补零
- SSE 流 `GET /admin/api/nodes/stream`
  - 测试友好：`?once=true` 返回单次快照事件后结束
- 主题切换（暗/亮）
- 可选鉴权：`SMS_WEB_ADMIN_TOKEN`（Bearer Token）

## 配置

- 启用：`--enable-web-admin`
- 地址：`--web-admin-addr 0.0.0.0:8081`
- 环境变量：`SMS_ENABLE_WEB_ADMIN`、`SMS_WEB_ADMIN_ADDR`

## 实现说明

- 前端通过内嵌静态资源目录 `assets/admin/` 提供，其中包含稳定入口资源（`index.html`、`main.js`、`main.css`）以及按需功能使用的 hash chunk 文件
- 前端源码位于 `web-admin/`，构建后覆盖输出到 `assets/admin/*`
- UI 采用 Radix primitives + Tailwind（shadcn/ui 风格），以企业控制台风为主
- SSE 通过 `CancellationToken` 支持优雅关闭
- `Add Backend` 的 guided templates 现在由集中式模板注册表驱动：
  - 场景分组
  - 最小字段 schema（字段类型、必填性、默认值来源）
  - placement 策略
  - payload 构造策略注册表
- 为了避免 `backendTemplates.ts` 继续膨胀，guided 能力已经拆为相邻工具模块：
  - `guidedTemplateSchema.ts`
  - `guidedTemplateStrategies.ts`
- task 创建现在也沿着相同方向模块化：
  - `taskTemplates.ts` 负责 executable 模板元信息与来源选项
  - `taskTemplateStrategies.ts` 负责默认表单状态与创建 payload 组装
- MCP server 管理也沿用同样的模块化方向：
  - `src/api/mcp.ts` 负责把后端 transport 枚举归一化为前端易用的字符串
  - `features/mcp/mcpTransport.ts` 负责 transport 标签与 target 展示格式
- Dashboard 当前保持为轻量概览页，不提供可插拔 widget 系统
- 需要在重新打开时恢复干净草稿状态的对话框，会通过重建表单主体来重置状态，而不是依赖同步 `useEffect` 回填 state
- 不是 React 组件的页面级共享辅助函数会拆到相邻的 `*.ts` 工具模块中，以保持 Fast Refresh lint 规则兼容
- Raw JSON 面板与 JSON/文本预览块现在统一复用一个基于轻量 CodeMirror viewer 的 structured preview 组件，因此即使底层存的是单行 JSON，详情页和 execution capture 预览里也会一致地完成 pretty-print 与语法高亮展示；较长的 artifact preview 会保留自身 scrollbar，而不是把 viewer 内容裁掉

## 接口

- `GET /admin/api/nodes` → 返回 `uuid`、`name`、`ip_address`、`port`、`status`、`last_heartbeat`、`registered_at`
- `GET /admin/api/nodes/:uuid` → 返回节点与（可选）资源信息
- `GET /admin/api/stats` → 统计总数/在线/离线/最近 60s
- `GET /admin/api/dashboard` → 全局资源及健康统计，各数据源独立表达可用性
- `GET /admin/api/nodes/stream[?once=true]` → SSE 快照事件
- `GET /admin/api/ai-model-views` → 返回 unified read model 视角的 AI Models 聚合列表（按 provider/model/hosting 汇总，并包含 placement/runtime 视图）
- `GET /admin/api/ai-backends` → 返回 canonical AI backend 列表（控制面写入口对应资源）
- `GET /admin/api/ai-backend-placements` → 返回 AI backend placement 列表
- `GET /admin/api/ai-backend-statuses` → 返回节点侧 runtime 状态列表
- `GET /admin/api/ai-backend-statuses/{backend_id}` → 返回指定 backend 的节点侧 runtime 状态
- `GET /admin/api/ai-backend-assignments/{node_uuid}` → 返回某个节点上已物化的 assignment
- `GET /admin/api/credentials` → 返回由 AI backends 与 MCP servers 共享复用的 credential 注册表

### 历史接口（已下线）

- 以下旧 AI Models / model deployments / remote backends Web Admin 入口已下线：
- `/admin/api/ai-models`
- `/admin/api/nodes/:node_uuid/ai-models*`
- `/admin/api/ai/remote-backends*`

### 任务接口

- `GET /admin/api/tasks` → 返回任务列表，包含字段：
  - `task_id`、`name`、`description`、`status`、`priority`、`desired_replicas`、`scheduling_strategy`、`endpoint`、`version`

#### 创建与执行（两条链路）

Web Admin 将“创建任务（注册 Task）”与“执行任务（调度 + 运行）”拆为两步：

- 第一步：创建/注册任务
  - `POST /admin/api/tasks`
  - 请求体声明 task spec，而不是 task 所属节点
  - 当前最小调度相关字段为：
    - `desired_replicas`
    - `scheduling_strategy`（当前支持 `spread`）
- 第二步：触发执行（可选）
  - `POST /admin/api/invocations`
  - 只会在已有 ready replica 的 node 上发起执行；如果副本仍在收敛，会返回 warming up / no ready replicas

两种模式的差异：

- task 不再有 pinned node / owner node 语义：
  - `task` 表达 workload spec
  - `instance` 才绑定具体 `node_uuid`
  - 是否执行由 `POST /admin/api/invocations` 决定；UI 的 `Run after create` 会在创建成功后调用该接口；若 assignment 对应副本尚未 ready，则返回 warming up，由控制面/节点收敛后再重试

## Secret/Key 管理建议

如果后续在 Web Admin 增加“API key 配置”相关组件，建议将其设计为“secret 引用管理”，而不是在 UI 中录入与存储明文 key。

- UI/控制面管理：backend instance 与 `credential_ref`（或 `credential_refs`）的映射
- secret 值的落地：交由部署系统注入（Kubernetes Secret / Vault Agent / systemd drop-in）
- 可观测性：仅展示“是否存在/可用”（例如由 spearlet 心跳上报 `HAS_ENV:<ENV_NAME>=true`），不展示值
  - `executable_type`、`executable_reference`、`executable_name`
  - `registered_at`、`last_heartbeat`、`metadata`、`config`
  - `result_uris`、`last_result_uri`、`last_result_status`、`last_completed_at`、`last_result_metadata`
- `GET /admin/api/tasks/{task_id}` → 返回任务详情（字段同上）
- `POST /admin/api/tasks` → 创建任务
  - 请求体包含 `name`、`description`、`priority`、`desired_replicas`、`scheduling_strategy`、`endpoint`、`version`、`capabilities`、`metadata`、`config`、可选 `executable`

## 测试

- SSE 集成测试使用 `?once=true` 避免阻塞
- 前端已包含 Playwright UI 测试（`make test-ui`）
- Web Admin 与 SPEAR Console 现在都会通过 `frontend-test/jsdom-polyfills.ts` 这份共享前端 Vitest jsdom helper 接入几何 polyfill，例如 CodeMirror 依赖的 `Range` 回退逻辑会集中维护，而不会在两个应用里逐渐漂移

## 当前交互特征

- 长表单对话框统一采用视口内 modal 布局：
  - sticky header
  - 可滚动 body
  - 固定 footer 操作区
- `Create Task`、`Add Backend` 这类长表单已按区块分组，便于扫描与填写。

## 相关当前文档

- [web-admin-ui-guide-zh.md](./web-admin-ui-guide-zh.md) 说明具体操作流程
- [backend-support-matrix-zh.md](./backend-support-matrix-zh.md) 说明当前 backend 能力与创建矩阵
- [ai-backend-unified-control-plane-design-zh.md](./ai-backend-unified-control-plane-design-zh.md) 说明背后的控制面模型
