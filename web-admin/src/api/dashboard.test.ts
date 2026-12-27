/** Preserve authentication, cancellation, and upstream errors.
 * 保留认证、取消及上游错误语义。 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { getDashboard } from './dashboard'

afterEach(() => { vi.unstubAllGlobals(); localStorage.clear() })

describe('dashboard api', () => {
  it('uses the authenticated endpoint and forwards cancellation', async () => {
    const payload = { projects: { data: null, error: 'Temporarily unavailable' } }
    const fetch = vi.fn().mockResolvedValue({ ok: true, json: async () => payload })
    vi.stubGlobal('fetch', fetch)
    localStorage.setItem('ADMIN_TOKEN', 'test-token')
    const controller = new AbortController()
    expect(await getDashboard(controller.signal)).toEqual(payload)
    expect(fetch.mock.calls[0][0]).toBe('/admin/api/dashboard')
    expect(fetch.mock.calls[0][1].signal).toBe(controller.signal)
    expect(fetch.mock.calls[0][1].headers.get('Authorization')).toBe('Bearer test-token')
  })
  it('propagates request failure instead of returning empty counts', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: false, status: 503, text: async () => 'unavailable' }))
    await expect(getDashboard()).rejects.toEqual({ status: 503, message: 'unavailable' })
  })
})
