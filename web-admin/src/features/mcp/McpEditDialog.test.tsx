/**
 * Covers transport-aware MCP editor behavior for stdio and remote HTTP forms.
 * 覆盖 MCP 编辑弹窗在 stdio 与远端 HTTP 两种 transport 下的行为。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockListCredentials = vi.fn()
const mockUpsertMcpServer = vi.fn()
const mockPreviewMcpServer = vi.fn()

vi.mock('@/api/credentials', () => ({
  listCredentials: () => mockListCredentials(),
}))

vi.mock('@/api/mcp', () => ({
  upsertMcpServer: (input: unknown) => mockUpsertMcpServer(input),
  previewMcpServer: (input: unknown) => mockPreviewMcpServer(input),
}))

import McpEditDialog from '@/features/mcp/McpEditDialog'

function renderDialog() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  return render(
    <QueryClientProvider client={client}>
      <McpEditDialog open onOpenChange={vi.fn()} onSaved={vi.fn()} />
    </QueryClientProvider>,
  )
}

describe('McpEditDialog', () => {
  beforeEach(() => {
    mockListCredentials.mockReset()
    mockUpsertMcpServer.mockReset()
    mockPreviewMcpServer.mockReset()
    mockListCredentials.mockResolvedValue({
      success: true,
      credentials: [
        {
          name: 'mcp-prod-token',
          provider_kind: 'inline_encrypted',
          disabled: false,
          referenced_by_count: 0,
          created_at_ms: 0,
          updated_at_ms: 0,
          labels: {},
          metadata: {},
        },
      ],
    })
    mockUpsertMcpServer.mockResolvedValue({ success: true })
    mockPreviewMcpServer.mockResolvedValue({ success: true, tool_count: 0, tools: [] })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('defaults new servers to the remote HTTP transport', async () => {
    renderDialog()

    await waitFor(() =>
      expect((screen.getByTestId('mcp-transport-select') as HTMLSelectElement).value).toBe(
        'streamable_http',
      ),
    )
    expect(screen.getByTestId('mcp-http-url')).toBeTruthy()
  })

  it('submits streamable_http servers with url, headers, and auth_ref', async () => {
    renderDialog()

    fireEvent.change(screen.getByPlaceholderText('server_id'), {
      target: { value: 'remote-docs' },
    })
    fireEvent.change(screen.getByTestId('mcp-transport-select'), {
      target: { value: 'streamable_http' },
    })

    await waitFor(() => expect(screen.getByTestId('mcp-http-url')).toBeTruthy())
    fireEvent.change(screen.getByTestId('mcp-http-url'), {
      target: { value: 'https://example.com/mcp' },
    })
    fireEvent.change(screen.getByPlaceholderText('http.headers (one key=value per line)'), {
      target: { value: 'x-team=ai-platform\nx-env=prod' },
    })
    fireEvent.change(screen.getByTestId('mcp-auth-ref-select'), {
      target: { value: 'mcp-prod-token' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() =>
      expect(mockUpsertMcpServer).toHaveBeenCalledWith({
        server_id: 'remote-docs',
        display_name: undefined,
        transport: 'streamable_http',
        http: {
          url: 'https://example.com/mcp',
          headers: {
            'x-team': 'ai-platform',
            'x-env': 'prod',
          },
          auth_ref: 'mcp-prod-token',
        },
      }),
    )
  })

  it('prefills an existing HTTP server into the remote form', async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: 0 } },
    })
    render(
      <QueryClientProvider client={client}>
        <McpEditDialog
          open
          onOpenChange={vi.fn()}
          initial={{
            server_id: 'remote-docs',
            display_name: 'Remote Docs',
            transport: 'streamable_http',
            stdio: null,
            http: {
              url: 'https://example.com/mcp',
              headers: {
                'x-team': 'ai-platform',
              },
              auth_ref: 'mcp-prod-token',
            },
            budgets: null,
            updated_at_ms: 0,
          }}
        />
      </QueryClientProvider>,
    )

    expect((screen.getByTestId('mcp-transport-select') as HTMLSelectElement).value).toBe(
      'streamable_http',
    )
    expect((screen.getByTestId('mcp-http-url') as HTMLInputElement).value).toBe(
      'https://example.com/mcp',
    )
    expect(screen.getByDisplayValue('x-team=ai-platform')).toBeTruthy()
    await waitFor(() =>
      expect((screen.getByTestId('mcp-auth-ref-select') as HTMLSelectElement).value).toBe(
        'mcp-prod-token',
      ),
    )
  })

  it('previews remote HTTP tools before saving', async () => {
    mockPreviewMcpServer.mockResolvedValue({
      success: true,
      transport: 'streamable_http',
      tool_count: 2,
      tools: [
        { name: 'search_docs', description: 'Search project docs' },
        { name: 'read_page', description: 'Read page content' },
      ],
    })

    renderDialog()

    fireEvent.change(screen.getByTestId('mcp-transport-select'), {
      target: { value: 'streamable_http' },
    })
    await waitFor(() => expect(screen.getByTestId('mcp-http-url')).toBeTruthy())
    fireEvent.change(screen.getByTestId('mcp-http-url'), {
      target: { value: 'https://example.com/mcp' },
    })

    fireEvent.click(screen.getByTestId('mcp-preview-button'))

    await waitFor(() =>
      expect(mockPreviewMcpServer).toHaveBeenCalledWith({
        server_id: undefined,
        display_name: undefined,
        transport: 'streamable_http',
        http: {
          url: 'https://example.com/mcp',
          headers: {},
          auth_ref: undefined,
        },
      }),
    )
    await waitFor(() => expect(screen.getByTestId('mcp-preview-result')).toBeTruthy())
    expect(screen.getByText('search_docs')).toBeTruthy()
    expect(screen.getByText('Read page content')).toBeTruthy()
  })
})
