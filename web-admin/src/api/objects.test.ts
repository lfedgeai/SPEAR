/**
 * Verifies object listing requests forward classification filters and parse typed metadata.
 * 验证对象列表请求会透传分类过滤参数并解析类型化元数据。
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { headObject, listObjectConsumers, listObjects } from '@/api/objects'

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

  it('keeps Project file consumers visible in deletion protection', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true, json: async () => ({
        key: 'blob-1', active_consumer_count: 1, blocking_delete: true,
        consumers: [{ kind: 'project_file', consumer_id: 'binding', consumer_display_name: '/files/input.txt',
          consumer_status: 'active', project_id: 'project' }],
      }),
    })
    const result = await listObjectConsumers('blob-1')
    expect(result.blockingDelete).toBe(true)
    expect(result.consumers).toEqual([{
      kind: 'project_file', consumerId: 'binding', consumerDisplayName: '/files/input.txt',
      consumerStatus: 'active', projectId: 'project',
    }])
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
    expect(detail.activeConsumerCount).toBeUndefined()
  })

  it('parses delete-impact summary from admin object detail responses', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        found: true,
        key: 'blob-1',
        name: 'demo.wasm',
        size: 3,
        state: 'ready',
        active_consumer_count: 2,
        blocking_delete: true,
        consumer_kinds: ['task_executable'],
      }),
    })

    const detail = await headObject('blob-1')

    expect(detail.activeConsumerCount).toBe(2)
    expect(detail.blockingDelete).toBe(true)
    expect(detail.consumerKinds).toEqual(['task_executable'])
  })

  it('parses object consumer records from the dedicated admin endpoint', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        key: 'blob-1',
        active_consumer_count: 1,
        blocking_delete: true,
        consumers: [
          {
            kind: 'task_executable',
            consumer_id: 'task-1',
            consumer_display_name: 'demo-task',
            consumer_status: 'active',
            task_id: 'task-1',
            task_name: 'demo-task',
            task_status: 'active',
            endpoint: 'demo',
          },
        ],
      }),
    })

    const result = await listObjectConsumers('blob-1')

    expect(result.activeConsumerCount).toBe(1)
    expect(result.blockingDelete).toBe(true)
    expect(result.consumers).toEqual([
      {
        kind: 'task_executable',
        consumerId: 'task-1',
        consumerDisplayName: 'demo-task',
        consumerStatus: 'active',
        taskId: 'task-1',
        taskName: 'demo-task',
        taskStatus: 'active',
        endpoint: 'demo',
      },
    ])
  })
})
