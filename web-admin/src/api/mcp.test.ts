/**
 * Verifies MCP admin requests keep the JSON content-type expected by the backend.
 * 验证 MCP 管理端请求会携带后端所需的 JSON content-type。
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { previewMcpServer, upsertMcpServer } from '@/api/mcp'

describe('mcp api', () => {
  const fetchMock = vi.fn()

  beforeEach(() => {
    fetchMock.mockResolvedValue({
      ok: true,
      json: async () => ({ success: true }),
    })
    vi.stubGlobal('fetch', fetchMock)
    localStorage.clear()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.clearAllMocks()
  })

  it('sends application/json for MCP mutations and previews', async () => {
    await upsertMcpServer({
      server_id: 'docs',
      transport: 'streamable_http',
      http: { url: 'https://example.com/mcp' },
    })
    await previewMcpServer({
      transport: 'streamable_http',
      http: { url: 'https://example.com/mcp' },
    })

    expect(fetchMock).toHaveBeenNthCalledWith(
      1,
      '/admin/api/mcp/servers',
      expect.objectContaining({
        method: 'POST',
        headers: expect.any(Headers),
      }),
    )
    expect(fetchMock).toHaveBeenNthCalledWith(
      2,
      '/admin/api/mcp/servers/preview',
      expect.objectContaining({
        method: 'POST',
        headers: expect.any(Headers),
      }),
    )

    const firstHeaders = fetchMock.mock.calls[0]?.[1]?.headers as Headers
    const secondHeaders = fetchMock.mock.calls[1]?.[1]?.headers as Headers
    expect(firstHeaders.get('content-type')).toBe('application/json')
    expect(secondHeaders.get('content-type')).toBe('application/json')
  })
})
