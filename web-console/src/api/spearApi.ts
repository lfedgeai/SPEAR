export type TaskSummary = { task_id: string; name: string; endpoint?: string }
export type GatewaySessionSnapshot = {
  session_id: string
  task_id: string
  endpoint: string
  status: string
  failure_class?: string
  created_at_ms: number
  updated_at_ms: number
  disconnected_at_ms?: number
  close_code?: number
  close_reason?: string
}
export type GatewayTriggerSnapshot = {
  trigger_id: string
  task_id: string
  endpoint: string
  session_id?: string
  execution_id?: string
  status: string
  failure_class?: string
  call_kind?: string
  target_function?: string
  created_at_ms: number
  updated_at_ms: number
  submitted_at_ms?: number
  error_message?: string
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
export type TaskRuntimeSummary = {
  sessions: ListGatewaySessionsResponse
  triggers: ListGatewayTriggersResponse
}

type ListTasksResponse = {
  tasks: Array<{ task_id: string; name: string; endpoint?: string }>
  total_count: number
}

export async function fetchJson<T>(path: string): Promise<T> {
  const url = new URL(path, window.location.origin)
  const resp = await fetch(url)
  if (!resp.ok) {
    const text = await resp.text().catch(() => '')
    throw new Error(`${resp.status} ${text}`)
  }
  return (await resp.json()) as T
}

export async function fetchTasks(): Promise<TaskSummary[]> {
  const r = await fetchJson<ListTasksResponse>('/api/v1/tasks')
  return r.tasks.map((t) => ({
    task_id: t.task_id,
    name: t.name,
    endpoint: t.endpoint,
  }))
}

export async function fetchTaskRuntimeSummary(
  taskId: string,
  endpoint?: string,
): Promise<TaskRuntimeSummary> {
  const sessionsPath = new URL(
    `/api/v1/tasks/${encodeURIComponent(taskId)}/gateway-sessions`,
    window.location.origin,
  )
  if (endpoint?.trim()) {
    sessionsPath.searchParams.set('endpoint', endpoint.trim())
  }
  sessionsPath.searchParams.set('limit', '5')

  const triggersPath = new URL(
    `/api/v1/tasks/${encodeURIComponent(taskId)}/gateway-triggers`,
    window.location.origin,
  )
  triggersPath.searchParams.set('limit', '5')

  const [sessions, triggers] = await Promise.all([
    fetchJson<ListGatewaySessionsResponse>(`${sessionsPath.pathname}${sessionsPath.search}`),
    fetchJson<ListGatewayTriggersResponse>(`${triggersPath.pathname}${triggersPath.search}`),
  ])
  return { sessions, triggers }
}

export async function fetchTaskSessionDetail(
  taskId: string,
  sessionId: string,
): Promise<GatewaySessionDetailResponse> {
  const path = new URL(
    `/api/v1/tasks/${encodeURIComponent(taskId)}/gateway-sessions/${encodeURIComponent(sessionId)}`,
    window.location.origin,
  )
  path.searchParams.set('trigger_limit', '5')
  return fetchJson<GatewaySessionDetailResponse>(`${path.pathname}${path.search}`)
}
