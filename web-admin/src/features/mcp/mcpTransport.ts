// Resolve local UI messages at invocation time, not module initialization.
// 本地界面文案在调用时解析，不在模块初始化时固化。
import { i18n } from '../../i18n'
import type { McpServer, McpTransport } from '@/api/mcp'

export const MCP_TRANSPORT_OPTIONS: Array<{
  value: Exclude<McpTransport, 'unspecified' | 'builtin'>
  label: string
  description: string
}> = [
  {
    value: 'stdio',
    label: 'Local Command',
    description: 'Launch a local process and speak MCP over stdio.',
  },
  {
    value: 'streamable_http',
    label: 'Remote HTTP',
    description: 'Connect to an HTTP or HTTPS MCP endpoint with streamable HTTP.',
  },
]

export function formatMcpTransportLabel(transport: McpTransport): string {
  // Builtins have no network transport or editable endpoint.
  // 内建能力没有网络传输或可编辑端点。
  if (transport === 'builtin') return i18n.t('mcp:message_built_in')
  if (transport === 'stdio') return i18n.t('mcp:message_local_command')
  if (transport === 'streamable_http') return i18n.t('mcp:message_remote_http')
  return i18n.t('mcp:message_unspecified')
}

export function formatMcpServerTarget(server: McpServer): string {
  if (server.kind === 'builtin') return i18n.t('mcp:message_spearlet_runtime')
  if (server.transport === 'streamable_http') {
    return server.http?.url || '-'
  }
  if (server.transport === 'stdio') {
    return server.stdio?.command || '-'
  }
  return '-'
}
