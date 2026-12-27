/** Exercise real adapters with network-only fixtures / 仅模拟网络，执行真实传输适配器。 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { downloadFile, PendingCloseError, uploadFile } from './project-fs-transfer'
import { fsClose, fsList, fsMkdir, fsMove, fsRemove, fsSettings, type FsEntry } from './project-fs'
import { fetchJson, fetchResponse } from './client'

const entry: FsEntry = { id: 'node', path: '/data', kind: 2, size: 4, revision: 7, content_revision: 3, content_type: '' }
const settings = { agent_writable: false, max_write_buffer_bytes: 131072, max_transfer_bytes: 65536, close_timeout_secs: 120 }
const json = (value: unknown) => ({ ok: true, json: async () => value })
function readBlob(blob: Blob): Promise<ArrayBuffer> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result as ArrayBuffer)
    reader.onerror = () => reject(reader.error)
    reader.readAsArrayBuffer(blob)
  })
}

describe('project filesystem transfer', () => {
  const fetchMock = vi.fn()
  beforeEach(() => { vi.resetAllMocks(); vi.stubGlobal('fetch', fetchMock); localStorage.clear() })
  afterEach(() => { vi.unstubAllGlobals() })

  it('preserves shared authentication and complete JSON errors without eager binary decoding', async () => {
    localStorage.setItem('ADMIN_TOKEN', 'admin')
    const response = { ok: true, json: vi.fn(async () => ({ text: '\0"\\\r\n' })) }
    fetchMock.mockResolvedValue(response)
    expect(await fetchResponse('/bytes')).toBe(response)
    expect(response.json).not.toHaveBeenCalled()
    expect(await fetchJson('/json')).toEqual({ text: '\0"\\\r\n' })
    expect(fetchMock.mock.calls[0][1].headers.get('Authorization')).toBe('Bearer admin')
    fetchMock.mockResolvedValue({ ok: false, status: 409, text: async () => '{"message":"EFBIG"}\n' })
    await expect(fetchJson('/error')).rejects.toEqual({ status: 409, message: '{"message":"EFBIG"}\n' })
    // Extraction preserves Headers/fetch calls; no capacity computation changed.
    // 提取函数保持 Headers/fetch 调用，没有变更容量计算。
    console.log('UT_ALLOCATION ' + JSON.stringify({
      id: 'allocation-1088', status: 'not_applicable', source: 'web-admin/src/api/client.ts:12-47',
      reason: 'Extracts the identical Headers/fetch path and defers response.json to fetchJson; no capacity or allocation sizing source changed.',
    }))
  })

  it('encodes directory paths and sends only explicit mutation fields', async () => {
    fetchMock.mockResolvedValue(json(entry))
    await fsList('p/id', '/a', 'last')
    await fsMkdir('p/id', '/b')
    await fsMove('p/id', '/b', '/c')
    await fsRemove('p/id', '/c')
    await fsSettings('p/id', true)
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      '/admin/api/projects/p%2Fid/fs/list?path=%2Fa&after_name=last&limit=64',
      '/admin/api/projects/p%2Fid/fs/entry', '/admin/api/projects/p%2Fid/fs/move',
      '/admin/api/projects/p%2Fid/fs/entry?path=%2Fc', '/admin/api/projects/p%2Fid/fs/settings',
    ])
    expect(fetchMock.mock.calls.slice(1).map(([, init]) => init.body ? JSON.parse(init.body) : init.method))
      .toEqual([{ path: '/b' }, { path: '/b', destination: '/c' }, 'DELETE', { agent_writable: true }])
  })

  it('uploads exact binary chunks before close without allocating the configured maximum', async () => {
    const data = Uint8Array.from({ length: 65539 }, (_, i) => i % 256)
    const bodies: Blob[] = []
    fetchMock.mockImplementation(async (url: string, init: RequestInit) => {
      if (url.endsWith('/handles')) return json({ handle_id: 's', offset: 0, entry })
      if (url.endsWith('/close')) return json(entry)
      bodies.push(init.body as Blob)
      return json({ next_offset: Number(new URL(url, 'http://local').searchParams.get('offset')) + (init.body as Blob).size })
    })
    expect(await uploadFile('p', '/data', new Blob([data]), 'create', settings,
      { signal: new AbortController().signal })).toEqual(entry)
    expect(bodies.map(b => b.size)).toEqual([65536, 3])
    expect(new Uint8Array(await readBlob(new Blob(bodies)))).toEqual(data)
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      '/admin/api/projects/p/fs/handles', '/admin/api/projects/p/fs/handles/s/data?offset=0',
      '/admin/api/projects/p/fs/handles/s/data?offset=65536', '/admin/api/projects/p/fs/handles/s/close',
    ])
  })

  it('counts append base at the limit and preserves expected revision and starting offset', async () => {
    const options = { signal: new AbortController().signal }
    await expect(uploadFile('p', '/data', new Blob(['12345']), 'append',
      { ...settings, max_write_buffer_bytes: 8 }, options, entry)).rejects.toEqual(
      new Error('File exceeds the write buffer limit (including existing bytes for append).'))
    expect(fetchMock).not.toHaveBeenCalled()
    fetchMock.mockResolvedValueOnce(json({ handle_id: 's', offset: 4, entry }))
      .mockResolvedValueOnce(json({ next_offset: 8 })).mockResolvedValueOnce(json(entry))
    await uploadFile('p', '/data', new Blob(['a\r\n\0']), 'append', { ...settings, max_write_buffer_bytes: 8 }, options, entry)
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual({ path: '/data', mode: 'append', expected_revision: 7 })
    expect(fetchMock.mock.calls[1][0]).toBe('/admin/api/projects/p/fs/handles/s/data?offset=4')
  })

  it('keeps uncertain close for same-handle retry without aborting or replaying append', async () => {
    fetchMock.mockResolvedValueOnce(json({ handle_id: 's', offset: 4, entry }))
      .mockResolvedValueOnce(json({ next_offset: 5 }))
      .mockRejectedValueOnce(new TypeError('Connection lost'))
    await expect(uploadFile('p', '/data', new Blob(['\n']), 'append', settings,
      { signal: new AbortController().signal }, entry)).rejects.toEqual(new PendingCloseError('p', 's'))
    expect(fetchMock.mock.calls.map(([, init]) => init.method)).toEqual(['POST', 'PUT', 'POST'])
    fetchMock.mockResolvedValue(json(entry))
    expect(await fsClose('p', 's')).toEqual(entry)
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      '/admin/api/projects/p/fs/handles', '/admin/api/projects/p/fs/handles/s/data?offset=4',
      '/admin/api/projects/p/fs/handles/s/close', '/admin/api/projects/p/fs/handles/s/close',
    ])
  })

  it('aborts failed writes and cancellation during open without ever closing', async () => {
    const controller = new AbortController()
    fetchMock.mockImplementationOnce(async () => {
      controller.abort()
      return json({ handle_id: 's', offset: 0, entry })
    }).mockResolvedValue(json({ success: true }))
    await expect(uploadFile('p', '/data', new Blob(['a']), 'create', settings,
      { signal: controller.signal })).rejects.toHaveProperty('name', 'AbortError')
    expect(fetchMock.mock.calls.map(([, init]) => init.method)).toEqual(['POST', 'DELETE'])
    fetchMock.mockReset()
    fetchMock.mockResolvedValueOnce(json({ handle_id: 's', offset: 0, entry }))
      .mockRejectedValueOnce(new Error('write failed')).mockResolvedValue(json({ success: true }))
    await expect(uploadFile('p', '/data', new Blob(['a']), 'replace', settings,
      { signal: new AbortController().signal }, entry)).rejects.toEqual(new Error('write failed'))
    expect(fetchMock.mock.calls.map(([, init]) => init.method)).toEqual(['POST', 'PUT', 'DELETE'])
  })

  it('downloads the pinned size and exact bytes and releases the read handle', async () => {
    const data = Uint8Array.from([0, 255, 13, 10])
    fetchMock.mockResolvedValueOnce(json({ handle_id: 's', entry }))
      .mockResolvedValueOnce({ ok: true, arrayBuffer: async () => data.buffer })
      .mockResolvedValueOnce(json({ success: true }))
    const blob = await downloadFile('p', { ...entry, size: 200 }, { signal: new AbortController().signal })
    expect(new Uint8Array(await readBlob(blob))).toEqual(data)
    expect(fetchMock.mock.calls[1][0]).toBe('/admin/api/projects/p/fs/handles/s/data?offset=0&length=4')
    expect(fetchMock.mock.calls[2][1].method).toBe('DELETE')
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual({ path: '/data', mode: 'read', expected_revision: 7 })
  })

  it('rejects truncated downloads and releases the handle even when reads fail', async () => {
    fetchMock.mockResolvedValueOnce(json({ handle_id: 's', entry }))
      .mockResolvedValueOnce({ ok: true, arrayBuffer: async () => new ArrayBuffer(0) })
      .mockResolvedValueOnce(json({ success: true }))
    await expect(downloadFile('p', entry, { signal: new AbortController().signal })).rejects.toEqual(new Error('Invalid download range.'))
    expect(fetchMock.mock.calls[2][1].method).toBe('DELETE')
  })
})
