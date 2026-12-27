// Keep backend field variations out of object pages. / 在适配层验证后端字段差异，不传给页面。
import { afterEach, expect, it, vi } from 'vitest'
import { headObject, listObjectConsumers, listObjects } from './objects'

function reply(payload: unknown) {
  const request = vi.fn().mockResolvedValue(Response.json(payload))
  vi.stubGlobal('fetch', request)
  return request
}
afterEach(() => { vi.unstubAllGlobals() })

it('normalizes listing metadata and keeps the server continuation token', async () => {
  const item = { key: 'cap', file_name: 'trace', len: 9, checksum_sha256: 'abc', pinned: true,
    ref_count: 3, state: 'deleting', registered_at: 1700000000123, modified_at: '2023-11-14T22:13:20Z',
    custom_metadata: { env: 'test' }, consumer_kinds: ['unknown', 'project_file'],
    classification: { source: 'execution_artifact', kind: 'capture_artifact',
      task_executable_types: ['binary', 'script', 'container', 'wasm', 'process', 'unknown'] } }
  const request = reply({ items: [item], next_page_token: '30', total_count: 52 })
  const page = await listObjects({ kind: 'capture_artifact', pageToken: '0000' })
  expect(request.mock.calls[0][0]).toBe('/admin/api/objects?kind=capture_artifact&page_token=0')
  expect(page).toEqual({ totalCount: 52, nextPageToken: '30', items: [{
    key: 'cap', name: 'trace', size: 9, checksum: 'abc', pinned: true, refCount: 3,
    state: 'deleting', createdAt: 1700000000, updatedAt: 1700000000, metadata: { env: 'test' },
    consumerKinds: ['project_file'], classification: { source: 'execution_artifact', kind: 'capture_artifact',
      taskExecutableTypes: ['binary', 'script', 'container', 'wasm', 'process'] }, raw: item,
  }] })
})

it.each(['-2', 'invalid'])('does not transmit an invalid numeric cursor: %s', async pageToken => {
  const request = reply({})
  expect(await listObjects({ pageToken })).toEqual({ items: [] })
  expect(request.mock.calls[0][0]).toBe('/admin/api/objects')
})

it('accepts valid fallback fields without exposing unknown classification values', async () => {
  reply({ created_at: 'invalid', uploaded_at: 171.9, last_modified: 172, metadata: [],
    tags: { owner: 'a' }, classification: { source: 'user_uploaded', kind: 'unknown' } })
  expect(await headObject('a')).toMatchObject({ key: 'a', createdAt: 171, updatedAt: 172,
    metadata: { owner: 'a' }, size: 0, pinned: false, state: 'ready', classification: undefined })
})

it('filters inactive and unknown consumers and uses the requested key when absent', async () => {
  reply({ consumers: [null, { kind: 'other', consumer_status: 'active' },
    { kind: 'project_file', consumer_status: 'removed' },
    { kind: 'task_executable', consumer_id: 'task-a', consumer_status: 'active' }] })
  expect(await listObjectConsumers('obj')).toEqual({ key: 'obj', blockingDelete: false,
    activeConsumerCount: 0, consumers: [{ kind: 'task_executable', consumerId: 'task-a',
      consumerDisplayName: 'task-a', consumerStatus: 'active' }] })
})
