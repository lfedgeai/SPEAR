// Generated map supplement / 自动生成地图补充数据
const [atlasExtra,atlasDistricts,atlasExtraLinks] = [
 {
  "nodesvc": [
   "NodeService",
   "src/sms/services/node_service.rs",
   "登记节点、健康状态与节点查询。",
   "Node registration, health and queries."
  ],
  "resources": [
   "ResourceService",
   "src/sms/services/resource_service.rs",
   "维护并查询节点资源记录。",
   "Maintains node resource records."
  ],
  "assignments": [
   "TaskAssignmentService",
   "src/sms/services/task_assignment_service.rs",
   "维护 Task 的节点分配。",
   "Owns task-to-node assignment state."
  ],
  "assignrpc": [
   "task_assignment_rpc",
   "src/sms/task_assignment_rpc.rs",
   "提供分配查询与对账。",
   "Assignment queries and reconciliation."
  ],
  "planner": [
   "placement::planner",
   "src/sms/placement/planner.rs",
   "基于放置策略计算候选与计划。",
   "Computes candidates and placement plans."
  ],
  "artindex": [
   "ExecutionArtifactIndex",
   "src/sms/execution_artifacts.rs",
   "索引执行产物，正文由对象存储提供。",
   "Indexes execution artifacts backed by object storage."
  ],
  "logstore": [
   "execution_logs",
   "src/sms/execution_logs.rs",
   "按执行追加与读取日志。",
   "Appends and reads logs by execution."
  ],
  "delarchive": [
   "execution_archive_delete",
   "src/sms/execution_archive_delete.rs",
   "协调删除执行归档及其关联数据。",
   "Coordinates execution archive deletion."
  ],
  "orphan": [
   "orphan_instance_cleanup",
   "src/sms/orphan_instance_cleanup.rs",
   "根据 Task 与实例索引处理孤立实例。",
   "Handles orphaned instances using task and instance records."
  ],
  "runrec": [
   "running_execution_reconciler",
   "src/sms/running_execution_reconciler.rs",
   "对账运行中的执行及实例状态。",
   "Reconciles running executions and instance state."
  ],
  "settings": [
   "GlobalSettingsState",
   "src/sms/global_settings.rs",
   "持久化全局执行归档设置。",
   "Persists global execution archive settings."
  ],
  "streamrouter": [
   "ExecutionStreamRouter",
   "src/sms/stream_mux.rs",
   "维护执行流和客户端流的路由映射。",
   "Routes between execution and client streams."
  ],
  "sessionstore": [
   "SessionTriggerStore",
   "src/sms/session_trigger_store.rs",
   "保存和分页读取网关会话与触发记录。",
   "Retains and pages gateway session and trigger records."
  ],
  "nodehttp": [
   "HttpGateway · Spearlet",
   "src/spearlet/http_gateway.rs",
   "执行节点的 HTTP 适配层，不是 SMS Gateway。",
   "Node HTTP adapter, distinct from the SMS gateway."
  ],
  "instanceapi": [
   "InstanceServiceImpl",
   "src/spearlet/instance_service.rs",
   "节点实例服务的 RPC 实现。",
   "Node instance RPC implementation."
  ],
  "objectapi": [
   "ObjectServiceImpl",
   "src/spearlet/object_service.rs",
   "节点侧对象 RPC 实现。",
   "Node-side object RPC implementation."
  ],
  "materialize": [
   "task_materializer",
   "src/spearlet/execution/task_materializer.rs",
   "将 SMS Task 规格转换为执行侧对象。",
   "Materializes execution-side objects from SMS task specifications."
  ],
  "fetch": [
   "artifact_fetch",
   "src/spearlet/execution/artifact_fetch.rs",
   "获取执行所需产物。",
   "Fetches artifacts for execution."
  ],
  "archwriter": [
   "ExecutionArchiveWriter",
   "src/spearlet/execution/archive.rs",
   "执行侧日志与产物归档契约。",
   "Execution-side contract for archiving logs and artifacts."
  ],
  "discover": [
   "cchat_mcp",
   "src/spearlet/execution/host_api/cchat_mcp.rs",
   "按聊天请求发现工具，限制可见范围并清理请求级客户端。",
   "Discovers request-scoped tools and releases the scoped client."
  ],
  "mcppolicy": [
   "mcp::policy",
   "src/spearlet/mcp/policy.rs",
   "工具展示、目标解析与执行策略。",
   "Tool presentation, target resolution and execution policy."
  ],
  "mcpclient": [
   "RequestScopedClient",
   "src/spearlet/mcp/client/mod.rs",
   "按请求管理外部 MCP 连接。",
   "Owns external MCP clients for one request."
  ],
  "stdio": [
   "MCP stdio",
   "src/spearlet/mcp/client/stdio.rs",
   "子进程标准输入输出传输。",
   "Subprocess standard I/O transport."
  ],
  "mcphttp": [
   "MCP streamable HTTP",
   "src/spearlet/mcp/client/streamable_http.rs",
   "面向远程 MCP 服务的 HTTP 传输。",
   "HTTP transport for remote MCP servers."
  ],
  "asr": [
   "host_api::asr",
   "src/spearlet/execution/host_api/asr.rs",
   "语音识别宿主调用。",
   "Speech recognition host calls."
  ],
  "rtasr": [
   "host_api::rtasr",
   "src/spearlet/execution/host_api/rtasr.rs",
   "实时语音识别会话。",
   "Realtime speech recognition sessions."
  ],
  "userstream": [
   "host_api::user_stream",
   "src/spearlet/execution/host_api/user_stream.rs",
   "Guest 与用户之间的流式接口。",
   "Guest-facing user stream interface."
  ],
  "conn": [
   "useSpearConnection",
   "web-console/src/hooks/useSpearConnection.ts",
   "持有会话连接，过滤失效回调。",
   "Owns conversation connections and filters retired callbacks."
  ],
  "convos": [
   "useConversationStore",
   "web-console/src/hooks/useConversationStore.ts",
   "管理会话和消息历史。",
   "Owns conversations and message history."
  ],
  "wire": [
   "SpearStreamClient",
   "web-console/src/spearStream.ts",
   "处理 WebSocket 和 SSF 帧。",
   "Handles WebSocket connections and SSF frames."
  ],
  "voice": [
   "useVoiceController",
   "web-console/src/hooks/useVoiceController.ts",
   "协调麦克风采集与语音发送。",
   "Coordinates microphone capture and voice delivery."
  ],
  "capture": [
   "micCapture",
   "web-console/src/voice/micCapture.ts",
   "采集麦克风输入。",
   "Captures microphone input."
  ],
  "wasmlib": [
   "spear-wasm",
   "sdk/rust/crates/spear-wasm/src/lib.rs",
   "Rust Guest 的宿主调用封装。",
   "Rust guest wrappers around host calls."
  ],
  "syslib": [
   "spear-wasm-sys",
   "sdk/rust/crates/spear-wasm-sys/src/lib.rs",
   "原始 WASM 宿主导入声明。",
   "Raw WASM host import declarations."
  ],
  "ssflib": [
   "spear-ssf",
   "sdk/rust/crates/spear-ssf/src/lib.rs",
   "共享 SSF 帧格式。",
   "Shared SSF frame format."
  ],
  "helperlib": [
   "spear-wasm-helper",
   "sdk/rust/crates/spear-wasm-helper/src/lib.rs",
   "Guest 事件循环、流与实时识别辅助。",
   "Guest event-loop, streaming and realtime ASR helpers."
  ],
  "boa": [
   "spear-boa",
   "sdk/rust/crates/spear-boa/src/lib.rs",
   "为 JavaScript Guest 提供 Boa 绑定。",
   "Boa bindings for JavaScript guests."
  ],
  "bound": [
   "BoundListeners",
   "src/network/bound_listeners.rs",
   "在服务启动前绑定监听地址。",
   "Binds listener addresses before service startup."
  ],
  "ready": [
   "network::readiness",
   "src/network/readiness.rs",
   "检查内部 gRPC 服务是否就绪。",
   "Checks readiness of internal gRPC services."
  ],
  "kvfactory": [
   "DefaultKvStoreFactory",
   "src/storage/kv/factory.rs",
   "按配置创建可用的 KV 后端。",
   "Builds a configured KV backend."
  ],
  "memorykv": [
   "MemoryKvStore",
   "src/storage/kv/memory.rs",
   "进程内存 KV 后端。",
   "In-memory KV implementation."
  ],
  "rockskv": [
   "RocksDbKvStore",
   "src/storage/kv/rocksdb.rs",
   "启用 rocksdb feature 时可用的持久化后端。",
   "Persistent backend available with the rocksdb feature."
  ],
  "atomic": [
   "KvMutation / AtomicWriteError",
   "src/storage/kv/atomic.rs",
   "区分原子提交被拒绝与结果未知。",
   "Distinguishes rejected and unknown atomic writes."
  ],
  "opstate": [
   "KvTaskOperationalStateRepository",
   "src/sms/task_operational_state.rs",
   "保存 Task 运行状态，不代替 Task 当前记录。",
   "Stores operational state separately from the current task record."
  ],
  "mbrepo": [
   "KvMailboxRepository",
   "src/sms/mailbox/repository_kv.rs",
   "持久化邮箱、消息和发送去重信息。",
   "Persists mailboxes, messages and send deduplication."
  ],
  "legacygrant": [
   "Project Object grant retirement",
   "src/sms/project_files.rs",
   "撤销旧 Object 绑定并修复删除保护，不用于授权新的 ProjectFS 文件。",
   "Revokes legacy object bindings and repairs deletion protection; not the ProjectFS grant path."
  ],
  "scheduler": [
   "InstanceScheduler",
   "src/spearlet/execution/scheduler.rs",
   "为执行选择实例的调度策略。",
   "Instance scheduling policies for executions."
  ],
  "procconn": [
   "ConnectionManager",
   "src/spearlet/execution/communication/connection_manager.rs",
   "维护运行时通信连接。",
   "Manages runtime communication connections."
  ],
  "smswriter": [
   "SmsExecutionArchiveWriter",
   "src/spearlet/execution/sms_reporter.rs",
   "把执行归档写入 SMS。",
   "Writes execution archives to SMS."
  ],
  "rpc_AdminCredentialService": [
   "AdminCredentialService",
   "proto/sms/admin_credentials.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_AiBackendControlPlaneService": [
   "AiBackendControlPlaneService",
   "proto/sms/ai_backend_control_plane.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_BackendRegistryService": [
   "BackendRegistryService",
   "proto/sms/backend_registry.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_InstanceRegistryService": [
   "InstanceRegistryService",
   "proto/sms/execution.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ExecutionRegistryService": [
   "ExecutionRegistryService",
   "proto/sms/execution.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ExecutionIndexService": [
   "ExecutionIndexService",
   "proto/sms/execution.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ExecutionArtifactService": [
   "ExecutionArtifactService",
   "proto/sms/execution_artifact.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ExecutionLogIngestService": [
   "ExecutionLogIngestService",
   "proto/sms/execution_log_ingest.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_GlobalSettingsService": [
   "GlobalSettingsService",
   "proto/sms/global_settings.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_MailboxService": [
   "MailboxService",
   "proto/sms/mailbox.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_McpRegistryService": [
   "McpRegistryService",
   "proto/sms/mcp_registry.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_NodeService": [
   "NodeService",
   "proto/sms/node.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_PlacementService": [
   "PlacementService",
   "proto/sms/placement.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ProjectService": [
   "ProjectService",
   "proto/sms/project.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ProjectFileSystemService": [
   "ProjectFileSystemService",
   "proto/sms/project_fs.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_TaskService": [
   "TaskService",
   "proto/sms/task.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_TaskPlacementAssignmentService": [
   "TaskPlacementAssignmentService",
   "proto/sms/task_assignment.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_InvocationService": [
   "InvocationService",
   "proto/spearlet/function.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ExecutionService": [
   "ExecutionService",
   "proto/spearlet/function.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_InstanceService": [
   "InstanceService",
   "proto/spearlet/instance.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_ObjectService": [
   "ObjectService",
   "proto/spearlet/object.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "rpc_RouterFilterService": [
   "RouterFilterService",
   "proto/spearlet/router_filter.proto",
   "gRPC 服务契约；不是服务实现。",
   "gRPC contract, not its implementation."
  ],
  "page_DashboardPage": [
   "DashboardPage",
   "web-admin/src/features/dashboard/DashboardPage.tsx",
   "管理台路由：/",
   "Admin routes: /"
  ],
  "page_NodesPage": [
   "NodesPage",
   "web-admin/src/features/nodes/NodesPage.tsx",
   "管理台路由：/nodes",
   "Admin routes: /nodes"
  ],
  "page_NodeDetailPage": [
   "NodeDetailPage",
   "web-admin/src/features/nodes/NodeDetailPage.tsx",
   "管理台路由：/nodes/:uuid",
   "Admin routes: /nodes/:uuid"
  ],
  "page_TasksPage": [
   "TasksPage",
   "web-admin/src/features/tasks/TasksPage.tsx",
   "管理台路由：/tasks",
   "Admin routes: /tasks"
  ],
  "page_TaskDetailPage": [
   "TaskDetailPage",
   "web-admin/src/features/tasks/TaskDetailPage.tsx",
   "管理台路由：/tasks/:taskId",
   "Admin routes: /tasks/:taskId"
  ],
  "page_TaskInstancesPage": [
   "TaskInstancesPage",
   "web-admin/src/features/tasks/TaskInstancesPage.tsx",
   "管理台路由：/tasks/:taskId/instances",
   "Admin routes: /tasks/:taskId/instances"
  ],
  "page_InstanceDetailPage": [
   "InstanceDetailPage",
   "web-admin/src/features/instances/InstanceDetailPage.tsx",
   "管理台路由：/instances/:instanceId",
   "Admin routes: /instances/:instanceId"
  ],
  "page_ExecutionHistoryPage": [
   "ExecutionHistoryPage",
   "web-admin/src/features/executions/ExecutionHistoryPage.tsx",
   "管理台路由：/executions",
   "Admin routes: /executions"
  ],
  "page_ExecutionDetailPage": [
   "ExecutionDetailPage",
   "web-admin/src/features/executions/ExecutionDetailPage.tsx",
   "管理台路由：/executions/:executionId",
   "Admin routes: /executions/:executionId"
  ],
  "page_ObjectsPage": [
   "ObjectsPage",
   "web-admin/src/features/objects/ObjectsPage.tsx",
   "管理台路由：/objects",
   "Admin routes: /objects"
  ],
  "page_ObjectDetailPage": [
   "ObjectDetailPage",
   "web-admin/src/features/objects/ObjectDetailPage.tsx",
   "管理台路由：/objects/:key",
   "Admin routes: /objects/:key"
  ],
  "page_AiBackendDetailPage": [
   "AiBackendDetailPage",
   "web-admin/src/features/ai-backends/AiBackendDetailPage.tsx",
   "管理台路由：/ai-backends/:backendId",
   "Admin routes: /ai-backends/:backendId"
  ],
  "page_AiModelsPage": [
   "AiModelsPage",
   "web-admin/src/features/ai-models/AiModelsPage.tsx",
   "管理台路由：/ai-models/remote, /ai-models/local",
   "Admin routes: /ai-models/remote, /ai-models/local"
  ],
  "page_AiModelDetailPage": [
   "AiModelDetailPage",
   "web-admin/src/features/ai-models/AiModelDetailPage.tsx",
   "管理台路由：/ai-models/:hosting/:provider/:model",
   "Admin routes: /ai-models/:hosting/:provider/:model"
  ],
  "page_McpPage": [
   "McpPage",
   "web-admin/src/features/mcp/McpPage.tsx",
   "管理台路由：/mcp",
   "Admin routes: /mcp"
  ],
  "page_McpServerDetailPage": [
   "McpServerDetailPage",
   "web-admin/src/features/mcp/McpServerDetailPage.tsx",
   "管理台路由：/mcp/:serverId",
   "Admin routes: /mcp/:serverId"
  ],
  "page_SettingsPage": [
   "SettingsPage",
   "web-admin/src/features/settings/SettingsPage.tsx",
   "管理台路由：/settings",
   "Admin routes: /settings"
  ]
 },
 [
  [
   "smsRegion",
   "placementArea",
   "节点资源与 Task 放置",
   "Nodes & task placement",
   "nodesvc resources assignments assignrpc planner"
  ],
  [
   "smsRegion",
   "historyArea",
   "执行归档与清理",
   "Archives & reconciliation",
   "artindex logstore delarchive orphan runrec settings"
  ],
  [
   "smsRegion",
   "streamsArea",
   "会话路由与读取",
   "Stream routing & session records",
   "streamrouter sessionstore"
  ],
  [
   "nodeRegion",
   "nodeApiArea",
   "节点服务与物化",
   "Node APIs & materialization",
   "nodehttp instanceapi objectapi materialize fetch archwriter"
  ],
  [
   "nodeRegion",
   "externalMcp",
   "外部 MCP 与工具编排",
   "External MCP & tool orchestration",
   "discover mcppolicy mcpclient stdio mcphttp"
  ],
  [
   "nodeRegion",
   "audioArea",
   "语音与流宿主接口",
   "Audio & streaming host APIs",
   "asr rtasr userstream"
  ],
  [
   "web",
   "conversationArea",
   "对话、语音与 SSF",
   "Conversation, voice & SSF",
   "conn convos wire voice capture"
  ],
  [
   "infra",
   "guestSdk",
   "Guest SDK 与 ABI",
   "Guest SDK & ABI",
   "wasmlib syslib ssflib helperlib boa"
  ],
  [
   "infra",
   "netSetup",
   "监听与就绪",
   "Listener setup & readiness",
   "bound ready"
  ],
  [
   "infra",
   "kvBackends",
   "KV 后端与提交结果",
   "KV backends & commits",
   "kvfactory memorykv rockskv atomic"
  ],
  [
   "smsRegion",
   "durableDomain",
   "运行状态与引用",
   "Operational state & references",
   "opstate mbrepo legacygrant"
  ],
  [
   "nodeRegion",
   "instanceDispatch",
   "实例调度与进程通信",
   "Instance scheduling & process I/O",
   "scheduler procconn smswriter"
  ],
  [
   "infra",
   "contracts0",
   "RPC 契约 1",
   "RPC contracts 1",
   "rpc_AdminCredentialService rpc_AiBackendControlPlaneService rpc_BackendRegistryService rpc_InstanceRegistryService rpc_ExecutionRegistryService rpc_ExecutionIndexService"
  ],
  [
   "infra",
   "contracts6",
   "RPC 契约 2",
   "RPC contracts 2",
   "rpc_ExecutionArtifactService rpc_ExecutionLogIngestService rpc_GlobalSettingsService rpc_MailboxService rpc_McpRegistryService rpc_NodeService"
  ],
  [
   "infra",
   "contracts12",
   "RPC 契约 3",
   "RPC contracts 3",
   "rpc_PlacementService rpc_ProjectService rpc_ProjectFileSystemService rpc_TaskService rpc_TaskPlacementAssignmentService rpc_InvocationService"
  ],
  [
   "infra",
   "contracts18",
   "RPC 契约 4",
   "RPC contracts 4",
   "rpc_ExecutionService rpc_InstanceService rpc_ObjectService rpc_RouterFilterService"
  ],
  [
   "web",
   "routes0",
   "管理台页面 1",
   "Admin pages 1",
   "page_DashboardPage page_NodesPage page_NodeDetailPage page_TasksPage page_TaskDetailPage"
  ],
  [
   "web",
   "routes5",
   "管理台页面 2",
   "Admin pages 2",
   "page_TaskInstancesPage page_InstanceDetailPage page_ExecutionHistoryPage page_ExecutionDetailPage page_ObjectsPage"
  ],
  [
   "web",
   "routes10",
   "管理台页面 3",
   "Admin pages 3",
   "page_ObjectDetailPage page_AiBackendDetailPage page_AiModelsPage page_AiModelDetailPage page_McpPage"
  ],
  [
   "web",
   "routes15",
   "管理台页面 4",
   "Admin pages 4",
   "page_McpServerDetailPage page_SettingsPage"
  ]
 ],
 [
  [
   "maintenance",
   "nodesvc",
   "call",
   "检查心跳超时",
   "Check heartbeat timeouts"
  ],
  [
   "maintenance",
   "resources",
   "call",
   "清理资源",
   "Clean up resources"
  ],
  [
   "maintenance",
   "assignrpc",
   "call",
   "周期性分配对账",
   "Periodic assignment reconciliation"
  ],
  [
   "assign",
   "assignrpc",
   "rpc",
   "获取节点分配",
   "Read node assignments"
  ],
  [
   "assignrpc",
   "assignments",
   "call",
   "读写分配",
   "Read/write assignments"
  ],
  [
   "resources",
   "kv",
   "io",
   "资源记录",
   "Resource records"
  ],
  [
   "planner",
   "resources",
   "call",
   "查询资源",
   "Read resources"
  ],
  [
   "planner",
   "nodesvc",
   "call",
   "查询候选节点",
   "Read candidate nodes"
  ],
  [
   "planner",
   "index",
   "call",
   "查询实例状态",
   "Read instance state"
  ],
  [
   "session",
   "sessionstore",
   "io",
   "更新会话记录",
   "Record sessions"
  ],
  [
   "session",
   "streamrouter",
   "own",
   "绑定流路由",
   "Bind stream routes"
  ],
  [
   "manager",
   "materialize",
   "call",
   "物化 Task",
   "Materialize task"
  ],
  [
   "manager",
   "archwriter",
   "own",
   "归档输出",
   "Archive output"
  ],
  [
   "wasm",
   "fetch",
   "call",
   "获取模块产物",
   "Fetch module artifact"
  ],
  [
   "gateway",
   "ready",
   "call",
   "就绪探测",
   "Check readiness"
  ],
  [
   "nodehttp",
   "ready",
   "call",
   "就绪探测",
   "Check readiness"
  ],
  [
   "delarchive",
   "artindex",
   "call",
   "清理归档产物",
   "Delete archived artifacts"
  ],
  [
   "delarchive",
   "logstore",
   "call",
   "清理日志",
   "Delete logs"
  ],
  [
   "delarchive",
   "index",
   "call",
   "查询与清理记录",
   "Access execution records"
  ],
  [
   "artindex",
   "blobs",
   "io",
   "产物正文",
   "Artifact payload"
  ],
  [
   "runrec",
   "index",
   "call",
   "查询执行与实例",
   "Read executions and instances"
  ],
  [
   "orphan",
   "repo",
   "call",
   "检查 Task 存在性",
   "Check task existence"
  ],
  [
   "settings",
   "kv",
   "io",
   "归档设置",
   "Archive settings"
  ],
  [
   "node",
   "nodehttp",
   "own",
   "启动节点 HTTP",
   "Start node HTTP"
  ],
  [
   "localgrpc",
   "instanceapi",
   "call",
   "实例 RPC",
   "Instance RPC"
  ],
  [
   "localgrpc",
   "objectapi",
   "call",
   "对象 RPC",
   "Object RPC"
  ],
  [
   "instanceapi",
   "manager",
   "call",
   "实例操作",
   "Instance operations"
  ],
  [
   "objectapi",
   "kv",
   "io",
   "持久化节点对象",
   "Persist node objects"
  ],
  [
   "discover",
   "mcppolicy",
   "call",
   "过滤与选择工具",
   "Filter and select tools"
  ],
  [
   "discover",
   "mcpclient",
   "own",
   "请求级连接",
   "Scoped connections"
  ],
  [
   "mcpclient",
   "stdio",
   "call",
   "子进程传输",
   "Subprocess transport"
  ],
  [
   "mcpclient",
   "mcphttp",
   "call",
   "HTTP 传输",
   "HTTP transport"
  ],
  [
   "chat",
   "discover",
   "call",
   "发现可见工具",
   "Discover visible tools"
  ],
  [
   "host",
   "asr",
   "call",
   "语音识别",
   "Speech recognition"
  ],
  [
   "host",
   "rtasr",
   "call",
   "实时会话",
   "Realtime sessions"
  ],
  [
   "host",
   "userstream",
   "call",
   "用户流",
   "User streams"
  ],
  [
   "console",
   "conn",
   "call",
   "连接与发送",
   "Connect and send"
  ],
  [
   "console",
   "convos",
   "call",
   "读写对话",
   "Read/write conversations"
  ],
  [
   "console",
   "voice",
   "call",
   "语音控制",
   "Voice control"
  ],
  [
   "conn",
   "wire",
   "own",
   "活动客户端",
   "Active clients"
  ],
  [
   "voice",
   "capture",
   "call",
   "采集音频",
   "Capture audio"
  ],
  [
   "wire",
   "gateway",
   "rpc",
   "WebSocket / SSF",
   "WebSocket / SSF"
  ],
  [
   "wasmlib",
   "syslib",
   "call",
   "原始导入",
   "Raw imports"
  ],
  [
   "wasmlib",
   "ssflib",
   "call",
   "帧编码",
   "Frame codec"
  ],
  [
   "helperlib",
   "wasmlib",
   "call",
   "Guest API",
   "Guest API"
  ],
  [
   "boa",
   "wasmlib",
   "call",
   "Guest API",
   "Guest API"
  ],
  [
   "syslib",
   "host",
   "rpc",
   "WASM 导入 ABI",
   "WASM import ABI"
  ],
  [
   "sms",
   "bound",
   "call",
   "预绑定地址",
   "Bind listeners"
  ],
  [
   "node",
   "bound",
   "call",
   "预绑定地址",
   "Bind listeners"
  ],
  [
   "kvfactory",
   "memorykv",
   "call",
   "创建内存后端",
   "Build memory backend"
  ],
  [
   "kvfactory",
   "rockskv",
   "call",
   "按特性创建持久后端",
   "Build when enabled"
  ],
  [
   "kv",
   "atomic",
   "call",
   "原子操作契约",
   "Atomic write contract"
  ],
  [
   "opstate",
   "kv",
   "io",
   "运行状态",
   "Operational state"
  ],
  [
   "mail",
   "mbrepo",
   "call",
   "邮箱仓储",
   "Mailbox repository"
  ],
  [
   "mbrepo",
   "kv",
   "io",
   "消息记录",
   "Message records"
  ],
  [
   "legacygrant",
   "projects",
   "call",
   "读取旧绑定",
   "Read legacy bindings"
  ],
  [
   "legacygrant",
   "consumers",
   "call",
   "协调对象删除保护",
   "Reconcile object references"
  ],
  [
   "manager",
   "scheduler",
   "own",
   "实例调度策略",
   "Scheduling policy"
  ],
  [
   "process",
   "procconn",
   "own",
   "管理进程连接",
   "Own process connections"
  ],
  [
   "manager",
   "smswriter",
   "own",
   "构造归档实现",
   "Construct archive writer"
  ],
  [
   "smswriter",
   "rpc_ExecutionLogIngestService",
   "rpc",
   "提交执行日志",
   "Send execution logs"
  ],
  [
   "smswriter",
   "rpc_ExecutionArtifactService",
   "rpc",
   "上传归档产物",
   "Upload archive artifacts"
  ],
  [
   "grpc",
   "rpc_AdminCredentialService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_AiBackendControlPlaneService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_BackendRegistryService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_InstanceRegistryService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_ExecutionRegistryService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_ExecutionIndexService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_ExecutionArtifactService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_ExecutionLogIngestService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_GlobalSettingsService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_MailboxService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_McpRegistryService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_NodeService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_PlacementService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_ProjectService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_ProjectFileSystemService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_TaskService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_TaskPlacementAssignmentService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "localgrpc",
   "rpc_InvocationService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "localgrpc",
   "rpc_ExecutionService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "localgrpc",
   "rpc_InstanceService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "localgrpc",
   "rpc_ObjectService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "grpc",
   "rpc_RouterFilterService",
   "own",
   "注册协议端点",
   "Registers endpoint"
  ],
  [
   "admin",
   "page_DashboardPage",
   "call",
   "路由 /",
   "Route /"
  ],
  [
   "admin",
   "page_NodesPage",
   "call",
   "路由 /nodes",
   "Route /nodes"
  ],
  [
   "admin",
   "page_NodeDetailPage",
   "call",
   "路由 /nodes/:uuid",
   "Route /nodes/:uuid"
  ],
  [
   "admin",
   "page_TasksPage",
   "call",
   "路由 /tasks",
   "Route /tasks"
  ],
  [
   "admin",
   "projectPage",
   "call",
   "路由 /projects",
   "Route /projects"
  ],
  [
   "admin",
   "page_TaskDetailPage",
   "call",
   "路由 /tasks/:taskId",
   "Route /tasks/:taskId"
  ],
  [
   "admin",
   "page_TaskInstancesPage",
   "call",
   "路由 /tasks/:taskId/instances",
   "Route /tasks/:taskId/instances"
  ],
  [
   "admin",
   "page_InstanceDetailPage",
   "call",
   "路由 /instances/:instanceId",
   "Route /instances/:instanceId"
  ],
  [
   "admin",
   "page_ExecutionHistoryPage",
   "call",
   "路由 /executions",
   "Route /executions"
  ],
  [
   "admin",
   "page_ExecutionDetailPage",
   "call",
   "路由 /executions/:executionId",
   "Route /executions/:executionId"
  ],
  [
   "admin",
   "page_ObjectsPage",
   "call",
   "路由 /objects",
   "Route /objects"
  ],
  [
   "admin",
   "page_ObjectDetailPage",
   "call",
   "路由 /objects/:key",
   "Route /objects/:key"
  ],
  [
   "admin",
   "backendPage",
   "call",
   "路由 /ai-backends",
   "Route /ai-backends"
  ],
  [
   "admin",
   "page_AiBackendDetailPage",
   "call",
   "路由 /ai-backends/:backendId",
   "Route /ai-backends/:backendId"
  ],
  [
   "admin",
   "credPage",
   "call",
   "路由 /credentials, /ai-backends/credentials",
   "Route /credentials, /ai-backends/credentials"
  ],
  [
   "admin",
   "page_AiModelsPage",
   "call",
   "路由 /ai-models/remote, /ai-models/local",
   "Route /ai-models/remote, /ai-models/local"
  ],
  [
   "admin",
   "page_AiModelDetailPage",
   "call",
   "路由 /ai-models/:hosting/:provider/:model",
   "Route /ai-models/:hosting/:provider/:model"
  ],
  [
   "admin",
   "page_McpPage",
   "call",
   "路由 /mcp",
   "Route /mcp"
  ],
  [
   "admin",
   "page_McpServerDetailPage",
   "call",
   "路由 /mcp/:serverId",
   "Route /mcp/:serverId"
  ],
  [
   "admin",
   "page_SettingsPage",
   "call",
   "路由 /settings",
   "Route /settings"
  ]
 ]
];
const atlasBehaviors = {
 "projectRpc": [
  {
   "owner": "ProjectService",
   "symbol": "delete_project",
   "zh": "删除项目",
   "en": "Delete a project",
   "ref": "projectRpc-0",
   "path": "src/sms/project_rpc.rs",
   "line": 90
  },
  {
   "owner": "TaskQueries",
   "symbol": "snapshots",
   "zh": "含 Task 则拒绝",
   "en": "Reject if tasks remain",
   "ref": "projectRpc-1",
   "path": "src/sms/tasks/queries.rs",
   "line": 52
  },
  {
   "owner": "ProjectRepository",
   "symbol": "list",
   "zh": "含子项目则拒绝",
   "en": "Reject if children remain",
   "ref": "projectRpc-2",
   "path": "src/sms/projects.rs",
   "line": 88
  },
  {
   "owner": "ProjectFileSystem",
   "symbol": "ensure_empty",
   "zh": "检查文件树为空",
   "en": "Require empty filesystem",
   "ref": "projectRpc-3",
   "path": "src/sms/project_fs/service.rs",
   "line": 245
  },
  {
   "owner": "ProjectRepository",
   "symbol": "delete_unreferenced",
   "zh": "通过检查后删除",
   "en": "Delete after checks pass",
   "ref": "projectRpc-4",
   "path": "src/sms/projects.rs",
   "line": 162
  }
 ],
 "pfs": [
  {
   "owner": "ProjectFileSystem",
   "symbol": "close",
   "zh": "关闭并发布写句柄",
   "en": "Close and publish a write",
   "ref": "pfs-0",
   "path": "src/sms/project_fs/commit.rs",
   "line": 12
  },
  {
   "owner": "HandleRegistry",
   "symbol": "get",
   "zh": "按身份取得句柄",
   "en": "Look up owned handle",
   "ref": "pfs-1",
   "path": "src/sms/project_fs/handles.rs",
   "line": 158
  },
  {
   "owner": "ContentStore",
   "symbol": "put",
   "zh": "未上传则写入正文",
   "en": "Upload if not yet uploaded",
   "ref": "pfs-2",
   "path": "src/sms/project_fs/content.rs",
   "line": 57
  },
  {
   "owner": "ProjectFsRepository",
   "symbol": "save",
   "zh": "正常写入路径发布元数据",
   "en": "Publish metadata on normal write path",
   "ref": "pfs-3",
   "path": "src/sms/project_fs/repository/publication.rs",
   "line": 6
  }
 ],
 "placementService": [
  {
   "owner": "AiBackendPlacementService",
   "symbol": "upsert_placement",
   "zh": "写入后端放置",
   "en": "Upsert backend placement",
   "ref": "placementService-0",
   "path": "src/sms/ai_backends/placement_service.rs",
   "line": 39
  },
  {
   "owner": "KvAiBackendRepository",
   "symbol": "get_backend",
   "zh": "确认后端存在",
   "en": "Require existing backend",
   "ref": "placementService-1",
   "path": "src/sms/ai_backends/repository_kv.rs",
   "line": 164
  },
  {
   "owner": "KvAiBackendRepository",
   "symbol": "get_placement",
   "zh": "读取旧代数",
   "en": "Read previous generation",
   "ref": "placementService-2",
   "path": "src/sms/ai_backends/repository_kv.rs",
   "line": 218
  },
  {
   "owner": "KvAiBackendRepository",
   "symbol": "upsert_placement",
   "zh": "校验后持久化",
   "en": "Persist validated placement",
   "ref": "placementService-3",
   "path": "src/sms/ai_backends/repository_kv.rs",
   "line": 182
  }
 ],
 "resolver": [
  {
   "owner": "CredentialResolver",
   "symbol": "resolve_api_key_state",
   "zh": "解析凭证引用",
   "en": "Resolve a credential reference",
   "ref": "resolver-0",
   "path": "src/spearlet/ai/credential_resolver.rs",
   "line": 99
  },
  {
   "owner": "DynamicCredentialStore",
   "symbol": "lookup",
   "zh": "优先检查动态凭证",
   "en": "Check dynamic state first",
   "ref": "resolver-1",
   "path": "src/spearlet/ai/dynamic_credential_store.rs",
   "line": 48
  },
  {
   "owner": "CredentialResolver",
   "symbol": "read_env",
   "zh": "仅配置为 env 时回退",
   "en": "Fallback for configured env refs",
   "ref": "resolver-2",
   "path": "src/spearlet/ai/credential_resolver.rs",
   "line": 90
  },
  {
   "owner": "credential_sync",
   "symbol": "global_credential_sync_status_snapshot",
   "zh": "无匹配时区分未同步",
   "en": "Distinguish unsynced on miss",
   "ref": "resolver-3",
   "path": "src/spearlet/ai/credential_sync.rs",
   "line": 105
  }
 ],
 "creds": [
  {
   "owner": "CredentialSyncService",
   "symbol": "apply_snapshot",
   "zh": "应用凭证快照",
   "en": "Apply a credential snapshot",
   "ref": "creds-0",
   "path": "src/spearlet/ai/credential_sync.rs",
   "line": 248
  },
  {
   "owner": "DynamicCredentialStore",
   "symbol": "set_credentials",
   "zh": "修订非零且变化才替换",
   "en": "Replace only on changed nonzero revision",
   "ref": "creds-1",
   "path": "src/spearlet/ai/dynamic_credential_store.rs",
   "line": 28
  }
 ],
 "maintenance": [
  {
   "owner": "SmsMaintenance",
   "symbol": "shutdown",
   "zh": "停止维护并排空变更",
   "en": "Stop workers and drain mutations",
   "ref": "maintenance-0",
   "path": "src/sms/maintenance.rs",
   "line": 56
  },
  {
   "owner": "TaskMutationTracker",
   "symbol": "drain",
   "zh": "先等待生产者再排空",
   "en": "Drain after joining producers",
   "ref": "maintenance-1",
   "path": "src/sms/tasks/mutation_tracker.rs",
   "line": 29
  }
 ]
};
