/**
 * Covers MCP list rendering for both stdio and remote HTTP targets.
 * 覆盖 MCP 列表页对 stdio 与远端 HTTP target 的展示。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockListMcpServers = vi.fn()
const mockMcpTotal = vi.fn()
const mockDeleteMcpServer = vi.fn()
const mockUpsertMcpServer = vi.fn()

vi.mock('@/api/mcp', () => ({
  // Keep list fixtures independent of the unfiltered summary query.
  // 列表夹具与未筛选概况查询保持独立。
  listMcpServers: (params?: { limit?: number }) => params?.limit === 1 ? mockMcpTotal(params) : mockListMcpServers(params),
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
  it('renders builtins read-only even when external discovery fails', async () => {
    // Runtime capabilities do not expose server mutation actions.
    // 运行时能力不暴露 server 修改操作。
    mockListMcpServers.mockResolvedValue({
      success: true, total_count: 1, message: 'External registry unavailable',
      servers: [{ server_id: 'core', display_name: 'Core Builtin', kind: 'builtin', transport: 'builtin' }],
    })
    renderPage()
    await screen.findByText('Core Builtin')
    expect(screen.getByText('Built-in')).not.toBeNull()
    expect(screen.getByText('External registry unavailable')).not.toBeNull()
    expect(screen.queryByRole('button', { name: 'Quick edit' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull()
  })
  beforeEach(() => {
    mockDeleteMcpServer.mockReset()
    mockMcpTotal.mockReset().mockResolvedValue({ success: true, servers: [], total_count: 25 })
    mockListMcpServers.mockReset()
    mockListMcpServers.mockResolvedValue({
      success: true,
      total_count: 2,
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
    expect(mockListMcpServers).toHaveBeenCalledWith({
      q: '',
      limit: 20,
      offset: 0,
    })
    await screen.findByText('Local Command')
    await screen.findByText('Remote HTTP')
    await screen.findByText('uvx')
    await screen.findByText('https://example.com/mcp')
  })

  it('filters and paginates MCP servers locally', async () => {
    mockListMcpServers.mockResolvedValueOnce({
      success: true,
      total_count: 25,
      servers: Array.from({ length: 20 }, (_, index) => ({
        server_id: `server-${index + 1}`,
        display_name: `Server ${index + 1}`,
        transport: 'stdio',
        stdio: {
          command: 'uvx',
          args: ['demo'],
          env: {},
          cwd: '',
        },
        http: null,
        budgets: null,
        updated_at_ms: 0,
      })),
    })
    mockListMcpServers.mockResolvedValueOnce({
      success: true,
      total_count: 25,
      servers: Array.from({ length: 5 }, (_, index) => ({
        server_id: `server-${index + 21}`,
        display_name: `Server ${index + 21}`,
        transport: 'stdio',
        stdio: {
          command: 'uvx',
          args: ['demo'],
          env: {},
          cwd: '',
        },
        http: null,
        budgets: null,
        updated_at_ms: 0,
      })),
    })
    mockListMcpServers.mockResolvedValueOnce({
      success: true,
      total_count: 1,
      servers: [
        {
          server_id: 'server-25',
          display_name: 'Server 25',
          transport: 'stdio',
          stdio: {
            command: 'uvx',
            args: ['demo'],
            env: {},
            cwd: '',
          },
          http: null,
          budgets: null,
          updated_at_ms: 0,
        },
      ],
    })

    renderPage()

    await screen.findByText('server-1')
    expect(screen.queryByText('server-21')).toBeNull()
    expect(mockListMcpServers).toHaveBeenNthCalledWith(1, {
      q: '',
      limit: 20,
      offset: 0,
    })

    fireEvent.click(screen.getByRole('button', { name: 'Next' }))
    await screen.findByText('server-21')
    expect(mockListMcpServers).toHaveBeenNthCalledWith(2, {
      q: '',
      limit: 20,
      offset: 20,
    })

    fireEvent.change(
      screen.getByPlaceholderText('Search by server id, display name, transport, or target'),
      {
        target: { value: 'server-25' },
      },
    )

    await screen.findByText('server-25')
    expect(screen.queryByText('server-21')).toBeNull()
    expect(mockListMcpServers).toHaveBeenNthCalledWith(3, {
      q: 'server-25',
      limit: 20,
      offset: 0,
    })
  })
})
