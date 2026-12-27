/**
 * Web Admin API response types.
 * Web Admin API 响应类型。
 */

export type Stats = {
  /** Total nodes count / 节点总数 */
  total_count: number
  /** Online nodes count / 在线节点数 */
  online_count: number
  /** Offline nodes count / 离线节点数 */
  offline_count: number
  /** Nodes seen within last 60s / 最近 60 秒出现过的节点数 */
  recent_60s_count: number
}

export type NodeSummary = {
  /** Node UUID / 节点 UUID */
  uuid: string
  /** Human readable node name (optional) / 节点名称（可选） */
  name?: string
  /** IP address / IP 地址 */
  ip_address: string
  /** gRPC port / gRPC 端口 */
  port: number
  /** Node status string / 节点状态字符串 */
  status: string
  /** Last heartbeat timestamp (epoch seconds) / 最后心跳时间戳（秒） */
  last_heartbeat: number
  /** Registration timestamp (epoch seconds) / 注册时间戳（秒） */
  registered_at: number
  /** Extra metadata / 额外元数据 */
  metadata?: Record<string, string>
}

export type NodeResource = {
  /** CPU usage percent / CPU 使用率百分比 */
  cpu_usage_percent?: number
  /** Memory usage percent / 内存使用率百分比 */
  memory_usage_percent?: number
  /** Disk usage percent / 磁盘使用率百分比 */
  disk_usage_percent?: number
  /** Total memory bytes / 总内存字节数 */
  total_memory_bytes?: number
  /** Used memory bytes / 已用内存字节数 */
  used_memory_bytes?: number
  /** Available memory bytes / 可用内存字节数 */
  available_memory_bytes?: number
}

export type NodeDetail = {
  /** Whether the node is found / 是否找到节点 */
  found: boolean
  /** Node summary / 节点摘要 */
  node?: NodeSummary
  /** Resource usage / 资源使用情况 */
  resource?: NodeResource
}

export type CredentialSyncSnapshot = {
  status: string
  started: boolean
  watch_connected: boolean
  applied_revision: number
  local_store_epoch: number
  credential_count: number
  last_success_at_ms?: number | null
  last_error?: string | null
}

export type NodeCredentialSyncDetail = {
  success: boolean
  node_uuid?: string
  monitoring?: {
    credential_sync?: CredentialSyncSnapshot
  }
  message?: string
}

export type TaskExecutableReference =
  | {
      /** Structured object reference / 结构化对象引用 */
      kind: 'object'
      /** Object key / 对象键 */
      object_key: string
    }
  | {
      /** Generic URI reference / 通用 URI 引用 */
      kind: 'uri'
      /** Canonical URI / 规范 URI */
      uri: string
    }

export type TaskOperationalState = {
  /** Readiness state / 就绪状态 */
  readiness: string
  /** Dependency failure classification (optional) / 依赖失败分类（可选） */
  failure_class?: string | null
  /** Human-readable status message / 人类可读状态消息 */
  message: string
  /** Last validation timestamp in milliseconds / 最近校验时间戳（毫秒） */
  checked_at_ms: number
  /** Whether bootstrap/routing should be blocked / 是否阻止启动与路由 */
  bootstrap_blocked: boolean
  /** Validation details / 校验细节 */
  details?: Record<string, string>
}

export type TaskSummary = {
  /** Immutable project ownership / 不可变的项目归属 */
  project_id: string
  /** Task ID / 任务 ID */
  task_id: string
  /** Task name / 任务名称 */
  name: string
  /** Task description (optional) / 任务描述（可选） */
  description?: string
  /** Task status / 任务状态 */
  status: string
  /** Task priority / 任务优先级 */
  priority: string
  /** Desired replicas / 期望副本数 */
  desired_replicas?: number
  /** Currently active instances / 当前活跃副本数 */
  active_instances?: number
  /** Currently ready/routable instances / 当前 ready 副本数 */
  ready_instances?: number
  /** Whether actual replicas are below target / 是否低于目标副本数 */
  underprovisioned?: boolean
  /** Whether replica reconciliation is still in progress / 是否仍在副本收敛中 */
  reconciling?: boolean
  /** Scheduling strategy / 调度策略 */
  scheduling_strategy?: string
  /** Task endpoint / 任务端点 */
  endpoint: string
  /** Task version / 任务版本 */
  version: string
  /** Executable type / 可执行类型 */
  executable_type?: string
  /** Executable reference / 可执行引用 */
  executable_reference?: TaskExecutableReference
  /** Executable name / 可执行名称 */
  executable_name?: string
  /** Registration timestamp (epoch seconds) / 注册时间戳（秒） */
  registered_at: number
  /** Last heartbeat timestamp (epoch seconds) / 最后心跳时间戳（秒） */
  last_heartbeat: number
  /** Deletion requested timestamp (epoch seconds) / 删除请求时间戳（秒） */
  deletion_requested_at?: number
  /** Deletion reason (optional) / 删除原因（可选） */
  deletion_reason?: string
  /** Operational readiness / 运行就绪状态 */
  operational_state?: TaskOperationalState | null
}

export type TaskDetail = {
  /** Whether the task is found / 是否找到任务 */
  found: boolean
  /** Full task object / 完整任务对象 */
  task?: {
    /** Immutable project ownership / 不可变的项目归属 */
    project_id: string
    task_id: string
    name: string
    description?: string
    status: string
    priority: string
    desired_replicas?: number
    scheduling_strategy?: string | number
    endpoint: string
    version: string
    capabilities?: string[]
    registered_at?: number
    last_heartbeat?: number
    metadata?: Record<string, string>
    config?: Record<string, string>
    executable_type?: string
    executable_reference?: TaskExecutableReference
    executable_name?: string
    executable_checksum?: string
    executable_args?: string[]
    executable_env?: Record<string, string>
    result_uris?: string[]
    last_result_uri?: string
    last_result_status?: string
    last_completed_at?: number
    last_result_metadata?: Record<string, string>
    deletion_requested_at?: number
    deletion_reason?: string
    operational_state?: TaskOperationalState | null
  }
}

export type DeleteTaskResponse = {
  /** Whether the delete request is accepted / 是否接受删除请求 */
  success: boolean
  /** Response message / 响应消息 */
  message?: string
  /** Task ID / 任务 ID */
  task_id?: string
  /** Current task snapshot / 当前任务快照 */
  task?: {
    task_id: string
    status: string
    deletion_requested_at?: number
    deletion_reason?: string
  } | null
}

export type FileItem = {
  /** Object ID / 对象 ID */
  id: string
  /** File name (optional) / 文件名（可选） */
  name?: string | null
  /** Length in bytes / 字节长度 */
  len: number
  /** Modified time (epoch seconds) / 修改时间（秒） */
  modified_at: number
}

export type InstanceSummary = {
  instance_id: string
  task_id?: string
  node_uuid: string
  status: string
  created_at_ms?: number
  updated_at_ms?: number
  last_seen_ms: number
  current_execution_id: string
  bootstrapped?: boolean
}

export type ExecutionSummary = {
  execution_id: string
  invocation_id?: string
  task_id: string
  instance_id?: string
  node_uuid?: string
  status: string
  started_at_ms: number
  completed_at_ms: number
  updated_at_ms?: number
  function_name: string
}

export type LogRef = {
  backend: string
  uri_prefix: string
  content_type: string
  compression: string
}

export type ExecutionDetail = {
  execution_id: string
  invocation_id: string
  task_id: string
  function_name: string
  node_uuid: string
  instance_id: string
  status: string
  started_at_ms: number
  completed_at_ms: number
  updated_at_ms: number
  metadata: Record<string, string>
  log_ref?: LogRef | null
}

export type ExecutionCaptureArtifact = {
  layer: string
  path: string
  file_name: string
  content_type?: string | null
  content_encoding?: string | null
  size_bytes: number
  created_at_ms: number
  metadata: Record<string, string>
}

export type ExecutionCapture = {
  execution_id: string
  capture_index: number
  captured_at_ms: number
  metadata: Record<string, string>
  artifacts: ExecutionCaptureArtifact[]
}

export type ExecutionCaptureManifest = {
  execution_id: string
  next_capture_index: number
  captures: ExecutionCapture[]
}

export type GetExecutionCapturesResponse = {
  found: boolean
  execution_id: string
  manifest: ExecutionCaptureManifest
}

export type ExecutionArchiveSettings = {
  execution_artifacts_enabled: boolean
  updated_at_ms: number
}

export type GetExecutionArchiveSettingsResponse = {
  settings: ExecutionArchiveSettings
}

export type InstanceDetail = {
  instance_id: string
  task_id: string
  node_uuid: string
  status: string
  created_at_ms: number
  updated_at_ms: number
  last_seen_ms: number
  current_execution_id: string
  bootstrapped?: boolean
  metadata: Record<string, string>
}

export type ListTaskInstancesResponse = {
  success: boolean
  message?: string
  instances?: InstanceSummary[]
  next_page_token?: string
}

export type ListInstanceExecutionsResponse = {
  success: boolean
  message?: string
  executions?: ExecutionSummary[]
  next_page_token?: string
  retention_limited?: boolean
  evicted_before_started_at_ms?: number
  retention_limit?: number
}

export type GatewaySessionSnapshot = {
  session_id: string
  task_id: string
  endpoint: string
  source: string
  status: string
  failure_class?: string | null
  close_code: number
  close_reason: string
  created_at_ms: number
  updated_at_ms: number
  disconnected_at_ms: number
}

export type GatewayTriggerSnapshot = {
  trigger_id: string
  session_id?: string | null
  task_id: string
  source: string
  call_kind: string
  requires_bootstrapped_instance: boolean
  function_name: string
  timeout_ms: number
  status: string
  failure_class?: string | null
  execution_id: string
  error_message: string
  created_at_ms: number
  updated_at_ms: number
}

export type ListGatewaySessionsResponse = {
  sessions: GatewaySessionSnapshot[]
  next_page_token: string
  has_more: boolean
  retention_limited: boolean
  evicted_before_created_at_ms: number
  retention_limit: number
}

export type ListGatewayTriggersResponse = {
  triggers: GatewayTriggerSnapshot[]
  next_page_token: string
  has_more: boolean
  retention_limited: boolean
  evicted_before_created_at_ms: number
  retention_limit: number
}

export type GatewaySessionDetailResponse = {
  session: GatewaySessionSnapshot
  triggers: GatewayTriggerSnapshot[]
  next_page_token: string
  has_more: boolean
  retention_limited: boolean
  evicted_before_created_at_ms: number
  retention_limit: number
}

export type GetExecutionResponse = {
  success: boolean
  message?: string
  found?: boolean
  execution?: ExecutionDetail
}

export type ListExecutionHistoryResponse = {
  success: boolean
  message?: string
  executions?: ExecutionSummary[]
  next_page_token?: string
}

export type GetInstanceResponse = {
  success: boolean
  message?: string
  found?: boolean
  active?: boolean
  instance?: InstanceDetail
}
