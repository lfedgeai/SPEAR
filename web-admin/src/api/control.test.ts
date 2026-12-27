import { afterEach, describe, expect, it, vi } from 'vitest'
import { deleteExecutionHistoryBatch } from './control'

// Verify the real JSON/auth boundary, including partial success.
// 验证真实 JSON 与认证边界，包括部分成功响应。
describe('batch execution deletion API', () => {
  afterEach(() => { vi.unstubAllGlobals(); localStorage.removeItem('ADMIN_TOKEN') })
  it('sends explicit identifiers with authentication and preserves per-item results', async () => {
    const response = { success: false, results: [
      { execution_id: 'e<&>', success: true },
      { execution_id: 'e-2', success: false, message: 'unavailable\n' },
    ] }
    const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(response), { status: 200 }))
    vi.stubGlobal('fetch', fetch)
    localStorage.setItem('ADMIN_TOKEN', 'test-token')
    expect(await deleteExecutionHistoryBatch(['e<&>', 'e-2'])).toEqual(response)
    expect(fetch.mock.calls[0][0]).toBe('/admin/api/executions/batch-delete')
    const request = fetch.mock.calls[0][1] as RequestInit
    expect(request.method).toBe('POST')
    expect(JSON.parse(request.body as string)).toEqual({ execution_ids: ['e<&>', 'e-2'] })
    expect((request.headers as Headers).get('Authorization')).toBe('Bearer test-token')
    expect((request.headers as Headers).get('Content-Type')).toBe('application/json')
  })
  it('propagates HTTP rejection without retrying a destructive request', async () => {
    const fetch = vi.fn().mockResolvedValue(new Response('unauthorized', { status: 401 }))
    vi.stubGlobal('fetch', fetch)
    await expect(deleteExecutionHistoryBatch(['e-1'])).rejects.toEqual({ status: 401, message: 'unauthorized' })
    expect(fetch).toHaveBeenCalledTimes(1)
  })
})
