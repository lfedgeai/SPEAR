import { fetchJson } from '@/api/client'

export type McpTransport = 'builtin' | 'stdio' | 'streamable_http' | 'unspecified'

type McpServerWire = Omit<McpServer, 'transport'> & {
  /** Transport kind from backend enum or string / 后端返回的 transport 枚举或字符串 */
  transport: number | string
}

export type McpServer = {
  /** Unique server id / 唯一 server id */
  server_id: string
  /** Display name / 展示名称 */
  display_name: string
  /** Builtins are read-only capabilities / 内建项为只读能力 */
  kind?: 'builtin' | 'external'
  is_enabled_by_default?: boolean
  /** Transport kind / 传输类型 */
  transport: McpTransport
  stdio?: {
    /** Command / 命令 */
    command: string
    /** Command args / 命令参数 */
    args: string[]
    /** Environment variables / 环境变量 */
    env: Record<string, string>
    /** Working directory / 工作目录 */
    cwd: string
  } | null
  http?: {
    /** Server URL / 服务 URL */
    url: string
    /** Extra headers / 额外请求头 */
    headers: Record<string, string>
    /** Auth reference id / 鉴权引用 id */
    auth_ref: string
  } | null
  budgets?: {
    /** Tool timeout / 工具超时 */
    tool_timeout_ms: number
    /** Max concurrency / 最大并发 */
    max_concurrency: number
    /** Max tool output bytes / 工具输出字节上限 */
    max_tool_output_bytes: number
  } | null
  /** Updated time (epoch ms) / 更新时间（毫秒） */
  updated_at_ms: number
}

export type ListMcpServersResponse = {
  /** Whether request succeeded / 请求是否成功 */
  success: boolean
  /** Registry revision (optional) / 注册表版本（可选） */
  revision?: number
  total_count?: number
  /** Servers list (optional) / server 列表（可选） */
  servers?: McpServerWire[]
  /** Human readable message (optional) / 人类可读信息（可选） */
  message?: string
}

export type ListMcpServersParams = {
  q?: string
  limit?: number
  offset?: number
}

export type GetMcpServerResponse = {
  success: boolean
  message?: string
  found?: boolean
  server?: McpServerWire
}

function normalizeTransport(transport: number | string | null | undefined): McpTransport {
  if (transport === 'stdio' || transport === 1) return 'stdio'
  if (transport === 'streamable_http' || transport === 2) return 'streamable_http'
  return 'unspecified'
}

function normalizeServer(server: McpServerWire): McpServer {
  return {
    ...server,
    transport: server.kind === 'builtin' ? 'builtin' : normalizeTransport(server.transport),
  }
}

/**
 * List MCP servers.
 * 列出 MCP servers。
 */
export async function listMcpServers(params: ListMcpServersParams = {}) {
  const url = new URL('/admin/api/mcp/servers', window.location.origin)
  if (params.q) url.searchParams.set('q', params.q)
  if (typeof params.limit === 'number') url.searchParams.set('limit', String(params.limit))
  if (typeof params.offset === 'number') url.searchParams.set('offset', String(params.offset))
  const response = await fetchJson<ListMcpServersResponse>(url.pathname + url.search)
  return {
    ...response,
    servers: response.servers?.map(normalizeServer),
  }
}

export async function getMcpServer(serverId: string) {
  const response = await fetchJson<GetMcpServerResponse>(
    `/admin/api/mcp/servers/${encodeURIComponent(serverId)}`,
  )
  return {
    ...response,
    server: response.server ? normalizeServer(response.server) : response.server,
  }
}

export type UpsertMcpServerPayload = {
  /** Unique server id / 唯一 server id */
  server_id: string
  /** Display name (optional) / 展示名称（可选） */
  display_name?: string
  /** Transport type / 传输类型 */
  transport: 'stdio' | 'streamable_http'
  stdio?: {
    /** Command / 命令 */
    command: string
    /** Args (optional) / 参数（可选） */
    args?: string[]
    /** Env (optional) / 环境变量（可选） */
    env?: Record<string, string>
    /** Working directory (optional) / 工作目录（可选） */
    cwd?: string
  }
  http?: {
    /** URL / URL */
    url: string
    /** Headers (optional) / 请求头（可选） */
    headers?: Record<string, string>
    /** Auth ref (optional) / 鉴权引用（可选） */
    auth_ref?: string
  }
  budgets?: {
    /** Tool timeout (optional) / 工具超时（可选） */
    tool_timeout_ms?: number
    /** Max concurrency (optional) / 最大并发（可选） */
    max_concurrency?: number
    /** Max tool output bytes (optional) / 工具输出字节上限（可选） */
    max_tool_output_bytes?: number
  }
}

export type PreviewMcpServerPayload = Omit<UpsertMcpServerPayload, 'server_id'> & {
  /** Temporary server id (optional) / 临时 server id（可选） */
  server_id?: string
}

export type PreviewMcpServerResponse = {
  success: boolean
  transport?: string
  tool_count?: number
  tools?: Array<{
    name: string
    title?: string | null
    description?: string | null
  }>
  message?: string
}

export type MutationResponse = {
  /** Whether request succeeded / 请求是否成功 */
  success: boolean
  /** Registry revision (optional) / 注册表版本（可选） */
  revision?: number
  /** Human readable message (optional) / 人类可读信息（可选） */
  message?: string
}

const JSON_REQUEST_HEADERS = {
  'content-type': 'application/json',
} as const

/**
 * Create or update an MCP server.
 * 创建或更新 MCP server。
 */
export function upsertMcpServer(payload: UpsertMcpServerPayload) {
  return fetchJson<MutationResponse>('/admin/api/mcp/servers', {
    method: 'POST',
    headers: JSON_REQUEST_HEADERS,
    body: JSON.stringify(payload),
  })
}

/**
 * Preview MCP connectivity and list exposed tools without persisting the server.
 * 预览 MCP 连通性并列出暴露的工具，不会持久化保存 server。
 */
export function previewMcpServer(payload: PreviewMcpServerPayload) {
  return fetchJson<PreviewMcpServerResponse>('/admin/api/mcp/servers/preview', {
    method: 'POST',
    headers: JSON_REQUEST_HEADERS,
    body: JSON.stringify(payload),
  })
}

/**
 * Delete an MCP server by server id.
 * 通过 server id 删除 MCP server。
 */
export function deleteMcpServer(serverId: string) {
  return fetchJson<MutationResponse>(`/admin/api/mcp/servers/${encodeURIComponent(serverId)}`,
    { method: 'DELETE' },
  )
}
