/** Exercise real adapters with network-only fixtures / 仅模拟网络，执行真实传输适配器。 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createHash, webcrypto } from 'node:crypto'
import { downloadFile, PendingWriteError, uploadFile } from './project-fs-transfer'
import { fsList, fsMkdir, fsMove, fsRemove, fsSettings, fsPrepareUpload, type FsEntry } from './project-fs'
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
  const ticket = { url: 'https://store.example/object', headers: { 'if-none-match': '*' }, expires_in_secs: 120 }
  const session = { write_id: 'unused', project_id: 'p', state: 1, entry, expires_at_ms: 1, max_expires_at_ms: 2 }
  function directUpload() {
    fetchMock.mockImplementation(async (url: string, init: RequestInit) => {
      if (url === ticket.url) return { ok: true }
      if (url.endsWith('/prepare')) return json({ session, ticket })
      if (url.endsWith('/commit')) return json(entry)
      if (url.includes('/base?')) return { ok: true, arrayBuffer: async () => new Uint8Array([0, 255, 13, 10]).buffer }
      if (init.method === 'DELETE') return json({ ...session, state: 5 })
      return json(session)
    })
  }
  beforeEach(() => {
    vi.resetAllMocks()
    vi.stubGlobal('fetch', fetchMock)
    vi.stubGlobal('crypto', webcrypto)
    localStorage.clear()
  })
  afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals() })

  it('sizes the hash buffer from actual bytes independently of the configured limit', async () => {
    const read = FileReader.prototype.readAsArrayBuffer
    const observed: number[] = []
    vi.spyOn(FileReader.prototype, 'readAsArrayBuffer').mockImplementation(function (this: FileReader, blob: Blob) {
      this.addEventListener('load', () => observed.push((this.result as ArrayBuffer).byteLength), { once: true })
      read.call(this, blob)
    })
    // FileReader defines one result byte per Blob byte, not per configured quota.
    // FileReader 结果字节数由 Blob 实际字节数决定，而不是配置配额。
    for (const [variant, limit] of [['control', 4], ['stress', 4096]] as const) {
      directUpload()
      const blob = new Blob([new Uint8Array([0, 255, 13, 10])])
      const input = { ...settings, max_write_buffer_bytes: limit }
      const demand = blob.size
      const sizing = input.max_write_buffer_bytes
      await uploadFile('p', '/data', blob, 'create', input, { signal: new AbortController().signal })
      const capacity = observed.at(-1)!
      for (const id of ['allocation-70', 'allocation-230', 'allocation-248']) console.log('UT_ALLOCATION ' + JSON.stringify({
        id, variant, test: 'sizes the hash buffer from actual bytes independently of the configured limit',
        demand, sizing, metric: 'capacity', observed: capacity, status: 'completed',
      }))
      expect(capacity).toBe(demand)
    }
  })

  it('serializes bounded upload metadata independently of declared object size', async () => {
    console.log('UT_ALLOCATION ' + JSON.stringify({
      id: 'allocation-72', status: 'not_applicable', source: 'web-admin/src/api/project-fs.ts:FsWriteSession/FsUploadSpec/FsUploadTicket',
      reason: 'Type-only declarations are erased by TypeScript; actual JSON serialization is measured separately at allocation-73 and no constructor/capacity expression is added here.',
    }))
    for (const [variant, size] of [['control', 4], ['stress', 1048576]] as const) {
      fetchMock.mockResolvedValue(json({ session, ticket }))
      const spec = { size, sha256: Array.from({ length: 32 }, () => 255), content_type: 'application/octet-stream' }
      const demand = spec.sha256.length
      const sizing = spec.size
      await fsPrepareUpload('p', 'id', spec)
      const body = fetchMock.mock.calls.at(-1)![1].body as string
      // JSON is ASCII here; its immutable string length is the serialized capacity.
      // 此 JSON 全为 ASCII，不可变字符串长度就是序列化容量。
      console.log('UT_ALLOCATION ' + JSON.stringify({
        id: 'allocation-73', variant, test: 'serializes bounded upload metadata independently of declared object size',
        demand, sizing, metric: 'capacity', observed: body.length, status: 'completed',
      }))
      expect(body).toBe(JSON.stringify(spec))
      expect(body.length).toBeLessThanOrEqual(256)
    }
  })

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

  it('uploads exact frozen binary bytes directly without allocating the configured maximum', async () => {
    const data = Uint8Array.from({ length: 65539 }, (_, i) => i % 256)
    directUpload()
    localStorage.setItem('ADMIN_TOKEN', 'admin')
    expect(await uploadFile('p', '/data', new Blob([data]), 'create', settings,
      { signal: new AbortController().signal })).toEqual(entry)
    const id = JSON.parse(fetchMock.mock.calls[0][1].body).write_id
    const put = fetchMock.mock.calls.find(([url]) => url === ticket.url)![1]
    expect(new Uint8Array(await readBlob(put.body))).toEqual(data)
    expect(put).toMatchObject({ method: 'PUT', credentials: 'omit', redirect: 'error', headers: ticket.headers })
    expect(new Headers(put.headers).has('Authorization')).toBe(false)
    expect(JSON.parse(fetchMock.mock.calls[2][1].body)).toEqual({
      size: data.length, sha256: Array.from(createHash('sha256').update(data).digest()), content_type: 'application/octet-stream',
    })
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      '/admin/api/projects/p/fs/writes', `/admin/api/projects/p/fs/writes/${id}`,
      `/admin/api/projects/p/fs/writes/${id}/prepare`, ticket.url, `/admin/api/projects/p/fs/writes/${id}/commit`,
    ])
  })

  it('counts append base at the limit and pins the expected content revision', async () => {
    const options = { signal: new AbortController().signal }
    await expect(uploadFile('p', '/data', new Blob(['12345']), 'append',
      { ...settings, max_write_buffer_bytes: 8 }, options, entry)).rejects.toEqual(
      new Error('File exceeds the write buffer limit (including existing bytes for append).'))
    expect(fetchMock).not.toHaveBeenCalled()
    directUpload()
    await uploadFile('p', '/data', new Blob(['a\r\n\0']), 'append', { ...settings, max_write_buffer_bytes: 8 }, options, entry)
    const id = JSON.parse(fetchMock.mock.calls[0][1].body).write_id
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual({ write_id: id, path: '/data', mode: 'append', expected_content_revision: 3 })
    expect(fetchMock.mock.calls[1][0]).toBe(`/admin/api/projects/p/fs/writes/${id}/base?offset=0&length=4`)
    const body = fetchMock.mock.calls.find(([url]) => url === ticket.url)![1].body
    expect(new Uint8Array(await readBlob(body))).toEqual(new Uint8Array([0, 255, 13, 10, 97, 13, 10, 0]))
  })

  it('keeps uncertain commit for same-ID retry without aborting or replaying append', async () => {
    directUpload()
    const normal = fetchMock.getMockImplementation()!
    fetchMock.mockImplementation(async (url: string, init: RequestInit) => {
      if (url.endsWith('/commit')) throw new TypeError('Connection lost')
      return normal(url, init)
    })
    const error = await uploadFile('p', '/data', new Blob(['\n']), 'append', settings,
      { signal: new AbortController().signal }, entry).catch(error => error)
    expect(error).toBeInstanceOf(PendingWriteError)
    expect(error.message).toBe('Save was not confirmed. Retry the same write; do not start another upload or append.')
    expect(fetchMock.mock.calls.some(([, init]) => init.method === 'DELETE')).toBe(false)
    const id = error.writeId
    fetchMock.mockResolvedValue(json({ ...session, state: 3 }))
    expect(await error.retry(new AbortController().signal)).toEqual(entry)
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      '/admin/api/projects/p/fs/writes', `/admin/api/projects/p/fs/writes/${id}/base?offset=0&length=4`,
      `/admin/api/projects/p/fs/writes/${id}`, `/admin/api/projects/p/fs/writes/${id}/prepare`,
      ticket.url, `/admin/api/projects/p/fs/writes/${id}/commit`, `/admin/api/projects/p/fs/writes/${id}`,
    ])
  })

  it.each([404, 401, 403, 500])('preserves status %s from the control API without replaying append', async status => {
    directUpload()
    const normal = fetchMock.getMockImplementation()!
    fetchMock.mockImplementation(async (url: string, init: RequestInit) => {
      if (url.endsWith('/commit')) throw new TypeError('Connection lost')
      return normal(url, init)
    })
    const pending = await uploadFile('p', '/data', new Blob(['\n']), 'append', settings,
      { signal: new AbortController().signal }, entry).catch(error => error)
    const message = '{"message":"session unavailable"}\n'
    fetchMock.mockResolvedValue({ ok: false, status, text: async () => message })
    const result = await pending.retry(new AbortController().signal).catch((error: unknown) => error)
    // A missing record cannot prove whether the earlier commit published.
    // 会话记录缺失无法证明之前的提交是否已经发布。
    expect(result).toBeInstanceOf(PendingWriteError)
    expect(result).toMatchObject({
      project: 'p', writeId: pending.writeId, cause: { status, message }, sessionMissing: status === 404,
    })
    expect(fetchMock.mock.calls.filter(([url]) => url.endsWith('/writes'))).toHaveLength(1)
    expect(fetchMock.mock.calls.filter(([url]) => url.includes('/base?'))).toHaveLength(1)
    expect(fetchMock.mock.calls.filter(([url]) => url === ticket.url)).toHaveLength(1)
    expect(fetchMock.mock.calls.filter(([url]) => url.endsWith('/commit'))).toHaveLength(1)
  })

  it.each(['status', 'prepare', 'upload'] as const)('cancels the current retry during %s without another commit', async phase => {
    directUpload()
    const normal = fetchMock.getMockImplementation()!
    fetchMock.mockImplementation(async (url: string, init: RequestInit) => {
      if (url.endsWith('/commit')) throw new TypeError('Connection lost')
      return normal(url, init)
    })
    const pending = await uploadFile('p', '/data', new Blob(['\0\xff\r\n']), 'create', settings,
      { signal: new AbortController().signal }).catch(error => error)
    expect(pending).toBeInstanceOf(PendingWriteError)
    let resume!: () => void
    let reached!: () => void
    const entered = new Promise<void>(resolve => { reached = resolve })
    fetchMock.mockImplementation(async (url: string, init: RequestInit) => {
      const paused = phase === 'status' ? url.endsWith(pending.writeId)
        : phase === 'prepare' ? url.endsWith('/prepare') : url === ticket.url
      if (paused && init.method !== 'DELETE') {
        reached()
        await new Promise<void>(resolve => { resume = resolve })
      }
      return normal(url, init)
    })
    const controller = new AbortController()
    const result = pending.retry(controller.signal).catch((error: unknown) => error)
    await entered
    controller.abort()
    resume()
    expect(await result).toHaveProperty('name', 'AbortError')
    expect(fetchMock.mock.calls.filter(([url]) => url.endsWith('/commit'))).toHaveLength(1)
    expect(fetchMock.mock.calls.filter(([url]) => url === ticket.url)).toHaveLength(phase === 'upload' ? 2 : 1)
    expect(fetchMock.mock.calls.at(-1)).toEqual([
      `/admin/api/projects/p/fs/writes/${pending.writeId}`, expect.objectContaining({ method: 'DELETE' }),
    ])
  })

  it('aborts failed base reads and cancellation during begin without ever committing', async () => {
    const controller = new AbortController()
    fetchMock.mockImplementationOnce(async () => {
      controller.abort()
      return json(session)
    }).mockResolvedValue(json({ success: true }))
    await expect(uploadFile('p', '/data', new Blob(['a']), 'create', settings,
      { signal: controller.signal })).rejects.toHaveProperty('name', 'AbortError')
    expect(fetchMock.mock.calls.map(([, init]) => init.method)).toEqual(['POST', 'DELETE'])
    fetchMock.mockReset()
    fetchMock.mockResolvedValueOnce(json(session))
      .mockRejectedValueOnce(new Error('base failed')).mockResolvedValue(json({ success: true }))
    await expect(uploadFile('p', '/data', new Blob(['a']), 'append', settings,
      { signal: new AbortController().signal }, entry)).rejects.toEqual(new Error('base failed'))
    expect(fetchMock.mock.calls.map(([, init]) => init.method)).toEqual(['POST', undefined, 'DELETE'])
  })

  it('verifies lost PUT responses and conditional responses through commit', async () => {
    for (const response of [new TypeError('lost'), { ok: false, status: 412 }]) {
      fetchMock.mockReset()
      directUpload()
      const normal = fetchMock.getMockImplementation()!
      fetchMock.mockImplementation(async (url: string, init: RequestInit) => {
        if (url === ticket.url) {
          if (response instanceof Error) throw response
          return response
        }
        return normal(url, init)
      })
      expect(await uploadFile('p', '/data', new Blob(['x']), 'create', settings,
        { signal: new AbortController().signal })).toEqual(entry)
      expect(fetchMock.mock.calls.filter(([url]) => url.endsWith('/commit'))).toHaveLength(1)
    }
  })

  it('does not upload again after a terminal conflict', async () => {
    fetchMock.mockResolvedValueOnce(json(session)).mockResolvedValue(json({ ...session, state: 4 }))
    await expect(uploadFile('p', '/data', new Blob(['x']), 'replace', settings,
      { signal: new AbortController().signal }, entry)).rejects.toHaveProperty('message', 'Write is terminal.')
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('downloads the pinned size and exact bytes and releases the read handle', async () => {
    for (const id of ['allocation-71', 'allocation-231', 'allocation-249']) console.log('UT_ALLOCATION ' + JSON.stringify({
      id, status: 'not_applicable', source: 'web-admin/src/api/project-fs-transfer.ts:downloadFile; BASE cleanup',
      reason: 'Only inlines the identical fsAbort(...).catch call from cleanup; Blob assembly and ranged reads are unchanged, with no capacity source change.',
    }))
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
