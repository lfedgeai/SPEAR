/**
 * Verifies the shared credential control-plane API uses neutral credential routes.
 * 验证共享 credential 控制面 API 使用中性的 credential 路由。
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { deleteCredential, listCredentials, upsertCredential } from '@/api/credentials'

describe('credentials api', () => {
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

  it('uses the shared credential admin routes', async () => {
    await listCredentials()
    await upsertCredential({ name: 'shared-prod', secret: 'secret' })
    await deleteCredential('shared-prod')

    expect(fetchMock).toHaveBeenNthCalledWith(1, '/admin/api/credentials', expect.anything())
    expect(fetchMock).toHaveBeenNthCalledWith(
      2,
      '/admin/api/credentials',
      expect.objectContaining({
        method: 'POST',
        headers: expect.any(Headers),
      }),
    )
    expect(fetchMock).toHaveBeenNthCalledWith(
      3,
      '/admin/api/credentials/shared-prod',
      expect.objectContaining({
        method: 'DELETE',
      }),
    )
    const headers = fetchMock.mock.calls[1]?.[1]?.headers as Headers
    expect(headers.get('content-type')).toBe('application/json')
  })
})
