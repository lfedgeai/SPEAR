import type { McpServer, McpTransport } from '@/api/mcp'

export const MCP_TRANSPORT_OPTIONS: Array<{
  value: Exclude<McpTransport, 'unspecified'>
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
  if (transport === 'stdio') return 'Local Command'
  if (transport === 'streamable_http') return 'Remote HTTP'
  return 'Unspecified'
}

export function formatMcpServerTarget(server: McpServer): string {
  if (server.transport === 'streamable_http') {
    return server.http?.url || '-'
  }
  if (server.transport === 'stdio') {
    return server.stdio?.command || '-'
  }
  return '-'
}
