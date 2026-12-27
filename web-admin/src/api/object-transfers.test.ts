// Exercise the public adapter at the HTTP boundary, including binary bodies.
// 在 HTTP 边界验证公开适配器，包括二进制请求和响应。
import { Blob as NodeBlob } from 'node:buffer'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { deleteObject, getObject, getObjectStorageStatus, pinObject, putObject,
  releaseObject, retainObject, toObjectUri, unpinObject } from './objects'

const key = 'folder/a #1'
const base = '/admin/api/objects/folder%2Fa%20%231'
const fetchMock = vi.fn<typeof fetch>()
beforeEach(() => { vi.stubGlobal('fetch', fetchMock) })
afterEach(() => { fetchMock.mockReset(); vi.unstubAllGlobals(); localStorage.removeItem('ADMIN_TOKEN') })

it('uploads the original binary file with its name, MIME type and bearer token', async () => {
  localStorage.setItem('ADMIN_TOKEN', 'example')
  const file = new File([Uint8Array.of(0, 255)], 'audio.pcm', { type: 'audio/pcm' })
  fetchMock.mockResolvedValue(Response.json({ success: true, key }))
  expect(await putObject(file)).toEqual({ success: true, key })
  const [url, request] = fetchMock.mock.calls[0]
  expect(url).toBe('/admin/api/objects')
  expect(request?.method).toBe('POST')
  expect(request?.body).toBe(file)
  expect(request?.headers).toEqual({ Authorization: 'Bearer example', 'content-type': 'audio/pcm', 'x-file-name': 'audio.pcm' })
})

it('does not invent a content type or token for an anonymous unnamed file', async () => {
  fetchMock.mockResolvedValue(Response.json({ success: true }))
  await putObject(new File([], ''))
  expect(fetchMock.mock.calls[0][1]?.headers).toEqual({ 'x-file-name': 'blob' })
})

it.each([
  ['retain', retainObject], ['release', releaseObject], ['pin', pinObject], ['unpin', unpinObject],
] as const)('posts %s against the encoded key and preserves the server summary', async (action, call) => {
  localStorage.setItem('ADMIN_TOKEN', 'example')
  const reply = { key, ref_count: 2, pinned: true, state: 'ready', success: true }
  fetchMock.mockResolvedValue(Response.json(reply))
  expect(await call(key)).toEqual(reply)
  expect(fetchMock).toHaveBeenCalledWith(`${base}/${action}`, { method: 'POST', headers: { Authorization: 'Bearer example' } })
})

it.each([
  ['upload', () => putObject(new File([], 'a')), 'Upload failed'],
  ['delete', () => deleteObject(key), 'Delete failed'],
  ['pin', () => pinObject(key), 'Object action failed'],
] as const)('distinguishes HTTP failure from a rejected %s operation', async (_, call, label) => {
  fetchMock.mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockResolvedValueOnce(Response.json({ success: false, message: 'still referenced' }))
    .mockResolvedValueOnce(Response.json({ success: false }))
  await expect(call()).rejects.toEqual(new Error(`${label}: HTTP 409`))
  await expect(call()).rejects.toEqual(new Error('still referenced'))
  await expect(call()).rejects.toEqual(new Error(label))
})

it('downloads exact bytes and deletes by encoded key without changing the object URI', async () => {
  // Pair Node's Response fixture with its native Blob instead of jsdom's Blob.
  // 为 Node 的 Response 测试数据配套使用原生 Blob，避免混用 jsdom 的 Blob。
  vi.stubGlobal('Blob', NodeBlob)
  localStorage.setItem('ADMIN_TOKEN', 'example')
  fetchMock.mockResolvedValueOnce(new Response(Uint8Array.of(255, 0, 254)))
    .mockResolvedValueOnce(Response.json({ success: true }))
  const blob = await getObject(key)
  const bytes = new Uint8Array(await blob.arrayBuffer())
  expect([...bytes]).toEqual([255, 0, 254])
  expect(await deleteObject(key)).toEqual({ success: true })
  expect(fetchMock.mock.calls).toEqual([
    [`${base}/content`, { headers: { Authorization: 'Bearer example' } }],
    [base, { method: 'DELETE', headers: { Authorization: 'Bearer example' } }],
  ])
  expect(toObjectUri(key)).toBe('object://folder/a #1')
})

it('keeps missing content separate from the storage health response', async () => {
  fetchMock.mockResolvedValueOnce(new Response(null, { status: 404 }))
    .mockResolvedValueOnce(Response.json({ healthy: false, backend: 'rustfs', message: 'offline' }))
  await expect(getObject(key)).rejects.toEqual(new Error('Failed to download object: HTTP 404'))
  expect(await getObjectStorageStatus()).toEqual({ healthy: false, backend: 'rustfs', message: 'offline' })
  expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([`${base}/content`, '/admin/api/object-storage/status'])
})
