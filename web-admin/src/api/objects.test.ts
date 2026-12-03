/**
 * Verifies object listing requests forward classification filters and parse typed metadata.
 * 验证对象列表请求会透传分类过滤参数并解析类型化元数据。
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { headObject, listObjects } from '@/api/objects'

describe('objects api', () => {
  const fetchMock = vi.fn()

  beforeEach(() => {
    vi.stubGlobal('fetch', fetchMock)
    localStorage.clear()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.clearAllMocks()
  })

  it('sends source, usage, and executable type filters for typed object listings', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({ items: [], total_count: 0 }),
    })

    await listObjects({
      prefix: 'demo',
      source: 'user_uploaded',
      usage: 'task_executable',
      executableType: 'wasm',
      limit: 20,
      pageToken: '40',
    })

    expect(fetchMock).toHaveBeenCalledWith(
      '/admin/api/objects?prefix=demo&source=user_uploaded&usage=task_executable&executable_type=wasm&limit=20&page_token=40',
      expect.objectContaining({ headers: expect.any(Headers) }),
    )
  })

  it('parses classification metadata from object detail responses', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        found: true,
        key: 'blob-1',
        name: 'demo.wasm',
        size: 3,
        state: 'ready',
        classification: {
          source: 'user_uploaded',
          kind: 'executable_wasm',
          task_executable_types: ['wasm'],
        },
      }),
    })

    const detail = await headObject('blob-1')

    expect(detail.classification).toEqual({
      source: 'user_uploaded',
      kind: 'executable_wasm',
      taskExecutableTypes: ['wasm'],
    })
  })
})
