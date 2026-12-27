// Source catalog and directed links / 源码目录与有向关系
const atlasCatalog = {
 "admin": [
  "Web Admin",
  "web-admin/src/app/App.tsx",
  "管理员管理项目、任务、对象和 AI 配置的浏览器入口。",
  "Browser application for projects, tasks, objects and AI configuration."
 ],
 "console": [
  "Spear Console",
  "web-console/src/App.tsx",
  "会话 UI。连接 hook 管理活动客户端，会话 store 管理聊天记录。",
  "Conversation UI. The connection hook owns live clients; the conversation store owns transcripts."
 ],
 "sms": [
  "SMS",
  "src/apps/sms/main.rs",
  "控制面进程。完成恢复后启动维护任务、gRPC、HTTP 和可选 Web Admin。",
  "Control-plane process. Recovery precedes maintenance, gRPC, HTTP and optional Web Admin."
 ],
 "node": [
  "Spearlet",
  "src/apps/spearlet/main.rs",
  "执行节点进程。装配运行时、AI 路由、RPC 服务和后台任务。",
  "Execution-node process. Composes runtimes, AI routing, RPC services and background tasks."
 ],
 "kv": [
  "KvStore",
  "src/storage/kv.rs",
  "元数据存储接口。内存或 RocksDB 后端；原子批写与普通批写是不同契约。",
  "Metadata storage contract. Memory or RocksDB; atomic writes have a distinct contract from ordinary batches."
 ],
 "content": [
  "ContentStore",
  "src/storage/content.rs",
  "内容存储原语。Objects 与 ProjectFS 可以复用实现，不共用逻辑文件树。",
  "Content storage primitives. Objects and ProjectFS reuse implementation, not a logical filesystem."
 ],
 "runtime": [
  "RuntimeManager",
  "src/spearlet/execution/runtime/mod.rs",
  "运行时选择与调度。类型包括 Process、Wasm、Kubernetes；可用能力取决于配置。",
  "Runtime selection. Types include Process, Wasm and Kubernetes; usable capabilities depend on configuration."
 ],
 "ai": [
  "AiEngine",
  "src/spearlet/execution/ai/mod.rs",
  "将宿主 AI 请求交给路由与后端实现。",
  "Routes host AI requests to configured backend implementations."
 ],
 "ui": [
  "@spear/web-ui",
  "packages/web-ui/package.json",
  "两个应用通过公开导出使用控件与偏好设置；不互相导入应用源码。",
  "Both apps consume controls and preferences through package exports, not sibling source imports."
 ],
 "adminhttp": [
  "WebAdminServer",
  "src/sms/web_admin.rs",
  "可选管理 HTTP 入口；提供 Admin API 和静态 UI。",
  "Optional admin HTTP server for management APIs and static UI."
 ],
 "gateway": [
  "HttpGateway · SMS",
  "src/sms/http_gateway.rs",
  "HTTP 入口，连接本机 SMS gRPC；Gateway 提供触发与会话流。",
  "HTTP entry point with a local SMS gRPC channel and trigger/session routes."
 ],
 "grpc": [
  "GrpcServer · SMS",
  "src/sms/grpc_server.rs",
  "注册控制面协议服务。",
  "Registers control-plane protocol services."
 ],
 "service": [
  "SmsServiceImpl",
  "src/sms/service.rs",
  "SMS 协议服务装配领域协作者；不是统一存储容器。",
  "Composes domain collaborators for SMS protocol services; not a unified storage container."
 ],
 "admission": [
  "gateway::admission",
  "src/sms/gateway/admission.rs",
  "解析和验证触发目标，为提交准备准入上下文。",
  "Resolves and validates trigger targets before submission."
 ],
 "trigger": [
  "gateway::trigger",
  "src/sms/gateway/trigger.rs",
  "选择目标节点并通过 InvocationService 提交调用。",
  "Selects a destination and submits via InvocationService."
 ],
 "session": [
  "gateway::session",
  "src/sms/gateway/session.rs",
  "为 WebSocket 会话绑定执行并开启数据流。",
  "Binds an execution to a WebSocket session and opens its streams."
 ],
 "stream": [
  "ExecutionStreamRegistry",
  "src/sms/gateway.rs",
  "登记执行流 hub，不分配空闲 execution。",
  "Registers execution stream hubs; does not allocate idle executions."
 ],
 "domain": [
  "TaskDomainContext",
  "src/sms/tasks/domain.rs",
  "装配注册、查询与生命周期用例；在恢复时重建内存登记表。",
  "Builds registration, query and lifecycle use cases and restores the in-memory registry."
 ],
 "register": [
  "RegisterTask",
  "src/sms/tasks/registration.rs",
  "协调项目校验、endpoint 占用、持久化与失败补偿。",
  "Coordinates project checks, endpoint reservations, persistence and compensation."
 ],
 "life": [
  "TaskLifecycle",
  "src/sms/tasks/lifecycle.rs",
  "处理 Task 生命周期更新、删除与清理。",
  "Coordinates task lifecycle updates, deletion and cleanup."
 ],
 "registry": [
  "TaskRegistry",
  "src/sms/tasks/registry.rs",
  "内存 Task 登记表与 endpoint 占用。",
  "In-memory task records and endpoint reservations."
 ],
 "repo": [
  "TaskRepository",
  "src/sms/task_repository.rs",
  "保存当前 Task、endpoint 索引与删除清理标记。",
  "Persists current task records, endpoint indexes and deletion-cleanup markers."
 ],
 "tracker": [
  "TaskMutationTracker",
  "src/sms/tasks/mutation_tracker.rs",
  "接纳在途变更，停机时关闭准入并等待完成；不存储 Task。",
  "Tracks admitted mutations and drains them at shutdown; does not store tasks."
 ],
 "projects": [
  "ProjectRepository",
  "src/sms/projects.rs",
  "维护项目层次及 Task 归属。",
  "Maintains project hierarchy and task membership."
 ],
 "index": [
  "InstanceExecutionIndex",
  "src/sms/instance_execution_index.rs",
  "维护实例与执行记录及其查询索引。",
  "Maintains instance and execution records and their lookup indexes."
 ],
 "blobs": [
  "KvBlobStore",
  "src/sms/blob_store/store.rs",
  "协调 Objects 元数据、正文和恢复流程；不同于项目文件系统。",
  "Coordinates object metadata, payloads and recovery; separate from project files."
 ],
 "consumers": [
  "ObjectConsumerRepository",
  "src/sms/object_consumers.rs",
  "记录活动对象引用，支持删除保护。",
  "Tracks active object references for deletion protection."
 ],
 "pfs": [
  "ProjectFileSystem",
  "src/sms/project_fs/service.rs",
  "按项目隔离虚拟根目录；管理端和受信 Task 适配器共用此入口。",
  "Project-isolated virtual root shared by admin and trusted task adapters."
 ],
 "fsrepo": [
  "ProjectFsRepository",
  "src/sms/project_fs/repository.rs",
  "保存目录项、文件节点及其元数据。",
  "Stores directory entries, file nodes and metadata."
 ],
 "fshandle": [
  "HandleRegistry",
  "src/sms/project_fs/handles.rs",
  "管理打开句柄与有上限的写入缓冲。",
  "Owns open handles and bounded write buffers."
 ],
 "fscontent": [
  "project_fs::ContentStore",
  "src/sms/project_fs/content.rs",
  "选择本地或 S3 内容后端，独立配置 ProjectFS 正文。",
  "Configures a separate local or S3 content backend for project files."
 ],
 "listeners": [
  "ProcessListeners",
  "src/network/listeners.rs",
  "持有监听任务，停机时先排空 HTTP 再排空内部 gRPC。",
  "Owns listener tasks; drains HTTP before internal gRPC."
 ],
 "maintenance": [
  "SmsMaintenance",
  "src/sms/maintenance.rs",
  "持有 SMS 周期任务并组织退出。",
  "Owns periodic SMS work and coordinates shutdown."
 ],
 "controllers": [
  "ControllerGroup",
  "src/spearlet/controller.rs",
  "注册 Controller；start 返回 RunningControllers，负责停止并等待任务结束。",
  "Registers controllers; start returns RunningControllers to stop and join their tasks."
 ],
 "regnode": [
  "RegistrationService",
  "src/spearlet/registration.rs",
  "节点向 SMS 注册并发送心跳。",
  "Registers the node and sends heartbeats to SMS."
 ],
 "sync": [
  "TaskStateReconciler",
  "src/spearlet/task_sync.rs",
  "从 SMS 对账 Task 生命周期与本地状态。",
  "Reconciles SMS task lifecycle with local state."
 ],
 "assign": [
  "TaskAssignmentReconciler",
  "src/spearlet/task_assignments.rs",
  "获取分配状态并使本地执行侧收敛。",
  "Reconciles assigned tasks with the local execution subsystem."
 ],
 "mcpwatch": [
  "McpRegistrySyncService",
  "src/spearlet/mcp/registry_sync.rs",
  "保持本地 MCP 注册信息与 SMS 一致。",
  "Synchronizes the node's MCP catalog with SMS."
 ],
 "creds": [
  "CredentialSyncService",
  "src/spearlet/ai/credential_sync.rs",
  "同步节点运行所需的凭证材料。",
  "Synchronizes credential material needed by the node."
 ],
 "backend": [
  "BackendAssignmentController",
  "src/spearlet/ai/backend_assignment_controller.rs",
  "应用分配给本节点的 AI 后端配置。",
  "Applies AI backend assignments for this node."
 ],
 "localgrpc": [
  "GrpcServer · Spearlet",
  "src/spearlet/grpc_server.rs",
  "暴露节点侧 gRPC 服务。",
  "Serves node-side gRPC APIs."
 ],
 "shared": [
  "SpearletSharedServices",
  "src/spearlet/shared_services.rs",
  "装配本地服务，复用执行管理器。",
  "Composes node services around shared execution resources."
 ],
 "function": [
  "FunctionServiceImpl",
  "src/spearlet/function_service.rs",
  "将调用 RPC 转交执行准入，支持执行状态查询与终止。",
  "Adapts invocation RPCs to execution admission, queries and termination."
 ],
 "manager": [
  "TaskExecutionManager",
  "src/spearlet/execution/manager.rs",
  "协调执行状态、实例、副本与调用；后台任务另由进程持有。",
  "Coordinates executions, instances, replicas and invocations. The process owns background tasks separately."
 ],
 "invocation": [
  "Invocation",
  "src/spearlet/execution/manager/invocation.rs",
  "接纳或拒绝调用，并将已接纳调用交给执行队列。",
  "Admits or rejects invocations and queues accepted work."
 ],
 "workers": [
  "ExecutionWorkers",
  "src/spearlet/execution/manager/workers.rs",
  "进程持有的后台任务：调度、维护、生命周期与完成通知。",
  "Process-owned dispatch, maintenance, lifecycle and completion tasks."
 ],
 "dispatch": [
  "manager::dispatch",
  "src/spearlet/execution/manager/dispatch.rs",
  "领取已接纳请求并交给运行时执行。",
  "Dispatches admitted work to the runtime."
 ],
 "state": [
  "ExecutionState",
  "src/spearlet/execution/manager/state.rs",
  "管理在途执行与终态记录的生命周期。",
  "Manages in-flight execution records and their terminal lifecycle."
 ],
 "inbox": [
  "PendingCompletions",
  "src/spearlet/execution/manager/completion.rs",
  "协调先到或后到的运行时完成事件，确保单次认领。",
  "Coordinates early and late runtime completions with a single claimant."
 ],
 "replicas": [
  "ReplicaController",
  "src/spearlet/execution/manager/replicas.rs",
  "按 Task 锁串行执行副本对账。",
  "Serializes replica reconciliation per task."
 ],
 "start": [
  "manager::instance_start",
  "src/spearlet/execution/manager/instance_start.rs",
  "通过运行时创建和启动实例。",
  "Creates and starts instances through the runtime."
 ],
 "wasm": [
  "WasmRuntime",
  "src/spearlet/execution/runtime/wasm.rs",
  "Wasm 执行适配层；分别支持 Wasmi 和 WasmEdge 构建。",
  "Wasm execution adapter with separate Wasmi and WasmEdge builds."
 ],
 "host": [
  "host_api",
  "src/spearlet/execution/host_api.rs",
  "Guest WASM 可用的宿主能力入口，包括文件、流与 AI。",
  "Host capabilities exposed to guest WASM, including files, streams and AI."
 ],
 "chat": [
  "cchat",
  "src/spearlet/execution/host_api/cchat.rs",
  "处理聊天 hostcall，并与 AI 引擎和工具调用逻辑协作。",
  "Handles chat hostcalls and coordinates AI and tool invocation."
 ],
 "core": [
  "Core MCP",
  "src/spearlet/mcp/builtin/core.rs",
  "内置工具入口，包括任务文件与 mailbox。",
  "Built-in tools for task files and mailbox operations."
 ],
 "files": [
  "TaskFilesClient",
  "src/spearlet/task_files.rs",
  "以 Task 身份通过 SMS 的 ProjectFS gRPC 接口访问文件。",
  "Accesses the SMS ProjectFS gRPC API on behalf of a task."
 ],
 "mail": [
  "MailboxServiceImpl",
  "src/sms/mailbox/service.rs",
  "提供 agent mailbox 服务。",
  "Serves agent mailboxes."
 ],
 "airouter": [
  "Router",
  "src/spearlet/execution/ai/router/mod.rs",
  "为 AI 请求路由到配置的后端。",
  "Routes AI requests to configured backends."
 ],
 "aiadmin": [
  "AI Backend Admin",
  "src/sms/web_admin/ai_backend_admin.rs",
  "管理 AI 后端请求、协议映射和预检。",
  "Handles AI backend admin requests, mapping and preflight."
 ],
 "objmeta": [
  "ObjectMetadataRepository",
  "src/sms/blob_store/metadata.rs",
  "持久化对象元数据，并支持对象状态恢复。",
  "Persists object metadata and supports object state recovery."
 ],
 "wasmi": [
  "Wasmi",
  "src/spearlet/execution/runtime/wasm/backends/wasmi.rs",
  "Wasmi 引擎适配器。",
  "Wasmi engine adapter."
 ],
 "wasmedge": [
  "WasmEdge",
  "src/spearlet/execution/runtime/wasm/backends/wasmedge.rs",
  "WasmEdge 引擎适配器。",
  "WasmEdge engine adapter."
 ],
 "scope": [
  "HostExecutionScope",
  "src/spearlet/execution/host_api/core.rs",
  "限定单次执行的宿主资源生命周期，不是 Task 或进程级缓存。",
  "Bounds host resources to one execution, not to a task or process cache."
 ],
 "fd": [
  "FdTable",
  "src/spearlet/execution/hostcall/fd_table.rs",
  "管理宿主文件描述符与资源条目。",
  "Manages host file descriptors and resource entries."
 ],
 "process": [
  "ProcessRuntime",
  "src/spearlet/execution/runtime/process.rs",
  "原生进程运行时适配器。",
  "Native process runtime adapter."
 ],
 "kube": [
  "KubernetesRuntime",
  "src/spearlet/execution/runtime/kubernetes.rs",
  "Kubernetes 运行时适配器；实现入口不代表当前部署已启用。",
  "Kubernetes runtime adapter. Presence in source does not imply it is enabled in a deployment."
 ],
 "projectPage": [
  "ProjectsPage",
  "web-admin/src/features/projects/ProjectsPage.tsx",
  "项目树、选中项目的 Task 与存储面板。",
  "Project tree, tasks and storage for the selected project."
 ],
 "projectTree": [
  "ProjectTree",
  "web-admin/src/features/projects/ProjectTree.tsx",
  "显示父子项目与当前选择。",
  "Displays nested projects and the current selection."
 ],
 "projectStorage": [
  "ProjectStoragePanel",
  "web-admin/src/features/projects/ProjectStoragePanel.tsx",
  "按项目配置呈现文件管理界面。",
  "Chooses the file management UI for the project."
 ],
 "backendPage": [
  "AiBackendsPage",
  "web-admin/src/features/ai-backends/AiBackendsPage.tsx",
  "管理 AI 后端定义。",
  "Manages AI backend definitions."
 ],
 "credPage": [
  "CredentialsPage",
  "web-admin/src/features/ai-credentials/CredentialsPage.tsx",
  "管理凭证名称与状态。",
  "Manages credential names and state."
 ],
 "projectAdmin": [
  "project_admin",
  "src/sms/web_admin/project_admin.rs",
  "项目管理 HTTP 适配器。",
  "HTTP adapter for project management."
 ],
 "projectRpc": [
  "ProjectService",
  "src/sms/project_rpc.rs",
  "项目增删改查；删除前检查项目内容。",
  "Project CRUD; checks project contents before deletion."
 ],
 "fsAdmin": [
  "project_fs_admin",
  "src/sms/web_admin/project_fs_admin.rs",
  "项目文件元数据和句柄的 HTTP 入口。",
  "HTTP routes for project file metadata and handles."
 ],
 "controlRpc": [
  "AiBackendControlPlaneService",
  "src/sms/ai_backend_rpc.rs",
  "后端定义、放置、节点状态与模型视图的 gRPC 入口。",
  "gRPC entry for backend definitions, placement, node status and model views."
 ],
 "backendService": [
  "AiBackendService",
  "src/sms/ai_backends/service.rs",
  "维护后端定义与期望状态。",
  "Manages backend definitions and desired state."
 ],
 "placementService": [
  "AiBackendPlacementService",
  "src/sms/ai_backends/placement_service.rs",
  "维护后端放置策略与目标节点。",
  "Manages backend placement and target nodes."
 ],
 "statusService": [
  "AiBackendStatusService",
  "src/sms/ai_backends/status_service.rs",
  "接收并保存节点运行状态。",
  "Accepts and persists node runtime status."
 ],
 "backendRepo": [
  "KvAiBackendRepository",
  "src/sms/ai_backends/repository_kv.rs",
  "AiBackendRepository 的 KV 实现；保存定义、放置、状态与索引。",
  "KV implementation of AiBackendRepository for definitions, placements, status and indexes."
 ],
 "modelViews": [
  "build_ai_model_views",
  "src/sms/ai_backends/read_model.rs",
  "从后端、放置与状态构建模型查询视图。",
  "Builds model views from backend, placement and status records."
 ],
 "credAdmin": [
  "credential_mcp_admin",
  "src/sms/web_admin/credential_mcp_admin.rs",
  "凭证与 MCP 目录管理 HTTP 适配器。",
  "HTTP adapter for credential and MCP catalog administration."
 ],
 "credState": [
  "AdminCredentialsState",
  "src/sms/admin_credentials.rs",
  "凭证权威状态；区分公开信息与供节点同步的凭证材料。",
  "Credential authority; separates public information from materials synchronized to nodes."
 ],
 "cipher": [
  "AesGcmSecretCipher",
  "src/sms/admin_credentials.rs",
  "加密写入 KV 的凭证材料。",
  "Encrypts credential material before persistence."
 ],
 "catalogState": [
  "McpRegistryState",
  "src/sms/registry/state.rs",
  "持有 MCP 目录、修订号与变更通知。",
  "Owns MCP catalog state, revision and change notifications."
 ],
 "catalogRepo": [
  "KvMcpRegistryRepository",
  "src/sms/registry/repository_kv.rs",
  "持久化 MCP 服务目录。",
  "Persists the MCP server catalog."
 ],
 "reportState": [
  "BackendRegistryState",
  "src/sms/registry/state.rs",
  "持有按节点上报的后端快照，不是期望配置仓储。",
  "Keeps reported per-node backend snapshots, distinct from desired configuration."
 ],
 "credStore": [
  "DynamicCredentialStore",
  "src/spearlet/ai/dynamic_credential_store.rs",
  "节点内存中的带修订号凭证快照。",
  "Revisioned in-memory credential snapshot on the node."
 ],
 "resolver": [
  "CredentialResolver",
  "src/spearlet/ai/credential_resolver.rs",
  "按引用解析凭证并处理同步状态。",
  "Resolves credential references, accounting for synchronization state."
 ],
 "assembly": [
  "backend_assembly",
  "src/spearlet/ai/backend_assembly.rs",
  "从后端规格装配适配器和路由实例。",
  "Builds adapters and routable instances from backend specs."
 ],
 "dynBackends": [
  "DynamicBackendRegistry",
  "src/spearlet/ai/dynamic_backend_registry.rs",
  "保存动态后端实例，供节点路由读取。",
  "Holds dynamic backend instances used by node routing."
 ],
 "reporter": [
  "BackendReporterService",
  "src/spearlet/backend_reporter.rs",
  "向 SMS 上报节点实际后端快照。",
  "Reports the node's actual backend snapshot to SMS."
 ],
 "llama": [
  "LlamaCppSupervisor",
  "src/spearlet/local_models/llamacpp.rs",
  "管理本地 llama.cpp 模型服务。",
  "Manages local llama.cpp model serving."
 ],
 "vllm": [
  "VllmSupervisor",
  "src/spearlet/local_models/vllm.rs",
  "处理 vLLM 模型服务分配。",
  "Handles vLLM serving assignments."
 ]
};
const atlasLinks = [["admin", "ui", "call", "公开导出", "Package exports"], ["console", "ui", "call", "公开导出", "Package exports"], ["admin", "adminhttp", "rpc", "管理API", "Admin API"], ["console", "gateway", "rpc", "SSF会话", "SSF session"], ["adminhttp", "aiadmin", "call", "管理后端", "Manage backends"], ["gateway", "grpc", "rpc", "本机gRPC", "Local gRPC"], ["grpc", "service", "call", "协议实现", "Service adapter"], ["trigger", "admission", "call", "容量与候选节点", "Capacity & candidates"], ["gateway", "session", "call", "WebSocket路由", "WebSocket route"], ["gateway", "trigger", "call", "单次触发", "One-shot trigger"], ["session", "trigger", "call", "提交会话执行", "Submit session execution"], ["session", "stream", "call", "绑定执行流", "Bind streams"], ["trigger", "localgrpc", "rpc", "InvocationService", "InvocationService"], ["localgrpc", "function", "call", "转交请求", "Delegate RPC"], ["function", "invocation", "call", "提交调用", "Submit"], ["service", "domain", "own", "装配", "Compose"], ["domain", "register", "call", "构造注册用例", "Build registration"], ["domain", "life", "call", "构造生命周期用例", "Build lifecycle"], ["register", "projects", "call", "校验归属", "Check project"], ["register", "registry", "call", "占用endpoint", "Reserve endpoint"], ["register", "repo", "io", "持久化Task", "Persist task"], ["register", "consumers", "io", "更新对象引用", "Track object use"], ["register", "tracker", "call", "接纳变更", "Admit mutation"], ["life", "tracker", "call", "接纳变更", "Admit mutation"], ["life", "repo", "io", "删除与清理标记", "Deletion markers"], ["life", "index", "call", "清理执行索引", "Clean indexes"], ["maintenance", "tracker", "own", "停机排空", "Drain on shutdown"], ["repo", "kv", "io", "当前记录与索引", "Records & indexes"], ["service", "projects", "own", "项目层次", "Project hierarchy"], ["service", "pfs", "own", "装配文件系统", "Compose filesystem"], ["service", "blobs", "own", "装配对象存储", "Compose object storage"], ["pfs", "fsrepo", "io", "读写文件树", "File tree"], ["pfs", "fshandle", "own", "文件句柄", "File handles"], ["pfs", "fscontent", "io", "发布或读取正文", "Publish / read"], ["pfs", "projects", "call", "项目校验", "Check project"], ["pfs", "repo", "call", "Task身份", "Task identity"], ["fsrepo", "kv", "io", "节点与目录项", "Nodes & entries"], ["projects", "kv", "io", "项目记录", "Project records"], ["blobs", "objmeta", "io", "对象元数据", "Object metadata"], ["objmeta", "kv", "io", "元数据记录", "Metadata records"], ["blobs", "consumers", "call", "删除保护", "Deletion guard"], ["blobs", "content", "io", "对象正文", "Object payload"], ["fscontent", "content", "io", "独立正文配置", "Separate backend config"], ["sms", "listeners", "own", "HTTP与gRPC", "HTTP & gRPC"], ["sms", "maintenance", "own", "启动与等待", "Start & join"], ["sms", "adminhttp", "own", "可选监听器", "Optional listener"], ["sms", "service", "own", "启动恢复", "Startup recovery"], ["node", "listeners", "own", "HTTP与gRPC", "HTTP & gRPC"], ["node", "controllers", "own", "启动与等待", "Start & join"], ["node", "shared", "own", "组装服务", "Compose services"], ["node", "workers", "own", "启动与等待", "Start & join"], ["controllers", "regnode", "own", "注册与心跳", "Registration"], ["controllers", "sync", "own", "Task对账", "Lifecycle sync"], ["controllers", "assign", "own", "分配对账", "Assignment sync"], ["controllers", "mcpwatch", "own", "目录同步", "Catalog sync"], ["controllers", "creds", "own", "凭证同步", "Credential sync"], ["controllers", "backend", "own", "后端配置", "Backend config"], ["regnode", "grpc", "rpc", "注册/心跳", "Register / heartbeat"], ["sync", "grpc", "rpc", "拉取任务状态", "Read task state"], ["assign", "grpc", "rpc", "拉取分配", "Read assignments"], ["shared", "function", "own", "装配", "Compose"], ["function", "manager", "call", "获取执行服务", "Execution services"], ["manager", "invocation", "own", "持有准入队列", "Admission queue"], ["manager", "state", "own", "执行记录", "Execution records"], ["manager", "inbox", "own", "完成事件认领", "Completion slots"], ["manager", "replicas", "own", "副本协调", "Replica coordination"], ["workers", "invocation", "call", "打开/关闭准入", "Open / close admission"], ["workers", "dispatch", "own", "驱动调度", "Drive dispatch"], ["workers", "inbox", "call", "处理完成通知", "Handle completion"], ["assign", "replicas", "call", "对账副本", "Reconcile replicas"], ["replicas", "start", "call", "启动实例", "Start instance"], ["start", "runtime", "call", "创建运行时实例", "Create instance"], ["dispatch", "runtime", "call", "执行", "Execute"], ["dispatch", "state", "call", "跟踪结果", "Track outcomes"], ["inbox", "state", "call", "归并终态", "Record terminal state"], ["runtime", "wasm", "call", "选择Wasm", "Select Wasm"], ["runtime", "process", "call", "选择进程运行时", "Select process"], ["runtime", "kube", "call", "选择Kubernetes", "Select Kubernetes"], ["wasm", "wasmi", "call", "引擎适配", "Engine adapter"], ["wasm", "wasmedge", "call", "引擎适配", "Engine adapter"], ["wasm", "host", "call", "宿主导入", "Host imports"], ["host", "scope", "own", "执行作用域", "Execution scope"], ["host", "fd", "own", "描述符表", "Descriptor table"], ["host", "chat", "call", "聊天hostcall", "Chat hostcall"], ["chat", "ai", "call", "模型请求", "Model request"], ["ai", "airouter", "call", "路由选择", "Select backend"], ["chat", "core", "call", "工具调用循环", "Tool-call loop"], ["host", "files", "call", "文件hostcall", "File hostcall"], ["core", "files", "call", "文件工具", "File tools"], ["core", "mail", "rpc", "Mailbox服务", "Mailbox RPC"], ["files", "pfs", "rpc", "ProjectFS服务", "ProjectFS RPC"], ["admin", "projectPage", "call", "项目页面", "Project page"], ["admin", "backendPage", "call", "后端页面", "Backends page"], ["admin", "credPage", "call", "凭证页面", "Credentials page"], ["projectPage", "projectTree", "call", "显示层次", "Render hierarchy"], ["projectPage", "projectStorage", "call", "项目文件面板", "Project storage panel"], ["projectPage", "projectAdmin", "rpc", "项目管理HTTP", "Project HTTP API"], ["projectStorage", "fsAdmin", "rpc", "文件系统HTTP", "Filesystem HTTP API"], ["projectAdmin", "projectRpc", "rpc", "项目管理RPC", "Project CRUD RPC"], ["projectRpc", "projects", "io", "项目记录与层次", "Project records & hierarchy"], ["projectRpc", "pfs", "call", "删除前检查文件树", "Check files before deletion"], ["fsAdmin", "pfs", "rpc", "文件元数据与句柄", "File metadata & handles"], ["backendPage", "aiadmin", "rpc", "后端管理HTTP", "Backend admin HTTP"], ["aiadmin", "controlRpc", "rpc", "后端控制面RPC", "Backend control RPC"], ["controlRpc", "backendService", "call", "后端定义", "Backend definitions"], ["controlRpc", "placementService", "call", "放置管理", "Manage placement"], ["controlRpc", "statusService", "call", "节点状态", "Node status"], ["controlRpc", "modelViews", "call", "聚合查询", "Build model views"], ["backendService", "backendRepo", "io", "后端记录", "Backend records"], ["placementService", "backendRepo", "io", "放置记录", "Placement records"], ["statusService", "backendRepo", "io", "状态记录", "Status records"], ["backendRepo", "kv", "io", "记录与索引", "Records & indexes"], ["backend", "controlRpc", "rpc", "获取分配与上报状态", "Read assignments / report status"], ["backend", "assembly", "call", "装配后端", "Build backend"], ["backend", "dynBackends", "call", "更新活动实例", "Update live instances"], ["backend", "llama", "call", "应用本地分配", "Apply local assignment"], ["backend", "vllm", "call", "应用模型分配", "Apply serving assignment"], ["assembly", "resolver", "call", "解析凭证引用", "Resolve credential ref"], ["airouter", "dynBackends", "call", "查找候选后端", "Lookup candidates"], ["controllers", "reporter", "own", "后台上报", "Background reporting"], ["reporter", "dynBackends", "call", "读取本地快照", "Read local snapshot"], ["reporter", "reportState", "rpc", "上报节点快照", "Report node snapshot"], ["credPage", "credAdmin", "rpc", "凭证管理HTTP", "Credential admin HTTP"], ["credAdmin", "credState", "rpc", "管理凭证信息", "Manage credential info"], ["service", "credState", "own", "凭证服务状态", "Credential service state"], ["credState", "cipher", "call", "加密与解密", "Encrypt / decrypt"], ["credState", "kv", "io", "加密快照", "Encrypted snapshot"], ["creds", "credState", "rpc", "获取材料与订阅修订", "List materials / watch revisions"], ["creds", "credStore", "call", "应用修订快照", "Apply revisioned snapshot"], ["resolver", "credStore", "call", "按名称查找", "Look up by name"], ["credAdmin", "catalogState", "rpc", "管理MCP目录", "Manage MCP catalog"], ["mcpwatch", "catalogState", "rpc", "同步目录", "Sync catalog"], ["catalogState", "catalogRepo", "own", "持久化目录", "Catalog repository"], ["catalogRepo", "kv", "io", "目录记录", "Catalog records"]];
