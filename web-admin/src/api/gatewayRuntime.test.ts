/**
 * Verifies gateway runtime admin API paths stay on the Web Admin surface.
 * 验证 gateway runtime 管理端 API 路径保持在 Web Admin 面上。
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { getGatewaySessionDetail, listGatewaySessions, listGatewayTriggers } from '@/api/gatewayRuntime'

describe('gateway runtime api', () => {
  const fetchMock = vi.fn()

  beforeEach(() => {
    vi.stubGlobal('fetch', fetchMock)
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.clearAllMocks()
  })

  it('uses admin routes for gateway session and trigger queries', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      json: async () => ({ sessions: [], triggers: [], has_more: false, next_page_token: '' }),
    })

    await listGatewaySessions({
      task_id: 'task-1',
      endpoint: 'demo-agent',
      limit: 5,
      page_token: 'p1',
    })
    await listGatewayTriggers({
      task_id: 'task-1',
      session_id: 'sess-1',
      limit: 5,
      page_token: 'p2',
    })
    await getGatewaySessionDetail({
      task_id: 'task-1',
      session_id: 'sess-1',
      trigger_limit: 5,
      trigger_page_token: 'p3',
    })

    expect(fetchMock).toHaveBeenNthCalledWith(
      1,
      '/admin/api/tasks/task-1/gateway-sessions?endpoint=demo-agent&limit=5&page_token=p1',
      expect.objectContaining({ headers: expect.any(Headers) }),
    )
    expect(fetchMock).toHaveBeenNthCalledWith(
      2,
      '/admin/api/tasks/task-1/gateway-triggers?session_id=sess-1&limit=5&page_token=p2',
      expect.objectContaining({ headers: expect.any(Headers) }),
    )
    expect(fetchMock).toHaveBeenNthCalledWith(
      3,
      '/admin/api/tasks/task-1/gateway-sessions/sess-1?trigger_limit=5&trigger_page_token=p3',
      expect.objectContaining({ headers: expect.any(Headers) }),
    )
  })
})
