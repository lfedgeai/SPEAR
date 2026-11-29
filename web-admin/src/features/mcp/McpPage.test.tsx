/**
 * Covers MCP list rendering for both stdio and remote HTTP targets.
 * 覆盖 MCP 列表页对 stdio 与远端 HTTP target 的展示。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, it, vi } from 'vitest'

const mockListMcpServers = vi.fn()
const mockDeleteMcpServer = vi.fn()
const mockUpsertMcpServer = vi.fn()

vi.mock('@/api/mcp', () => ({
  listMcpServers: () => mockListMcpServers(),
  deleteMcpServer: (serverId: string) => mockDeleteMcpServer(serverId),
  upsertMcpServer: (input: unknown) => mockUpsertMcpServer(input),
}))

import McpPage from '@/features/mcp/McpPage'

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={['/mcp']}>
        <Routes>
          <Route path="/mcp" element={<McpPage />} />
          <Route path="/mcp/:serverId" element={<div>detail</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  )
}

describe('McpPage', () => {
  beforeEach(() => {
    mockDeleteMcpServer.mockReset()
    mockListMcpServers.mockReset()
    mockListMcpServers.mockResolvedValue({
      success: true,
      servers: [
        {
          server_id: 'local-fs',
          display_name: 'Local FS',
          transport: 'stdio',
          stdio: {
            command: 'uvx',
            args: ['mcp-server-filesystem'],
            env: {},
            cwd: '',
          },
          http: null,
          budgets: null,
          updated_at_ms: 0,
        },
        {
          server_id: 'remote-docs',
          display_name: 'Remote Docs',
          transport: 'streamable_http',
          stdio: null,
          http: {
            url: 'https://example.com/mcp',
            headers: {},
            auth_ref: '',
          },
          budgets: null,
          updated_at_ms: 0,
        },
      ],
    })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('renders transport labels and targets for stdio and remote HTTP servers', async () => {
    renderPage()

    await screen.findByText('MCP Servers')
    await screen.findByText('Local Command')
    await screen.findByText('Remote HTTP')
    await screen.findByText('uvx')
    await screen.findByText('https://example.com/mcp')
  })
})
