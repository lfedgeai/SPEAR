/** Exercise the hook lifecycle; the existing browser suite uses the real coordinator.
 * 验证 hook 生命周期；既有页面测试继续使用真实传输协调器。 */
import { act, cleanup, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { fsAbortWrite, type FsEntry, type FsSettings } from '@/api/project-fs'
import { downloadFile, PendingWriteError, uploadFile } from '@/api/project-fs-transfer'
import { useProjectFsTransfer } from './useProjectFsTransfer'

vi.mock('@/api/project-fs', () => ({ fsAbortWrite: vi.fn() }))
vi.mock('@/api/project-fs-transfer', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/project-fs-transfer')>(),
  uploadFile: vi.fn(), downloadFile: vi.fn(),
}))
const entry: FsEntry = { id: 'node', path: '/file', kind: 2, size: 3, revision: 1, content_revision: 1, content_type: '' }
const settings: FsSettings = { agent_writable: true, max_write_buffer_bytes: 16, max_transfer_bytes: 8, close_timeout_secs: 120 }
const file = new File(['a\r\n'], 'file')
function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

describe('useProjectFsTransfer', () => {
  beforeEach(() => {
    vi.resetAllMocks()
    vi.mocked(fsAbortWrite).mockResolvedValue({ write_id: 'write', project_id: 'p', state: 5, entry, expires_at_ms: 0, max_expires_at_ms: 0 })
  })
  afterEach(() => { cleanup(); vi.restoreAllMocks() })

  it('admits one synchronous upload and exposes numeric progress without display text', async () => {
    const request = deferred<FsEntry>()
    vi.mocked(uploadFile).mockReturnValue(request.promise)
    const { result } = renderHook(() => useProjectFsTransfer('p'))
    let first!: ReturnType<typeof result.current.upload>
    await act(async () => {
      first = result.current.upload('/file', file, 'create', settings)
      expect(await result.current.upload('/other', file, 'create', settings)).toBeUndefined()
    })
    expect(uploadFile).toHaveBeenCalledTimes(1)
    expect(result.current.phase).toBe('transferring')
    act(() => vi.mocked(uploadFile).mock.calls[0][5].progress?.(3, true))
    expect(result.current.bytes).toBe(3)
    expect(result.current.phase).toBe('committing')
    await act(async () => { request.resolve(entry); expect(await first).toBe('saved') })
    expect(result.current.busy).toBe(false)
    expect(result.current.bytes).toBeNull()
    expect(result.current.notice).toBeNull()
  })

  it('cancels a mounted retry and retains the same pending identity for another attempt', async () => {
    const retry = vi.fn<(signal: AbortSignal) => Promise<FsEntry>>()
      .mockImplementationOnce(signal => new Promise((_, reject) => {
        signal.addEventListener('abort', () => reject(signal.reason), { once: true })
      })).mockResolvedValue(entry)
    const pending = new PendingWriteError('p', 'write', retry, new Error('timeout'))
    vi.mocked(uploadFile).mockRejectedValue(pending)
    const { result } = renderHook(() => useProjectFsTransfer('p'))
    await act(async () => { expect(await result.current.upload('/file', file, 'append', settings, entry)).toBe('pending') })
    let attempt!: Promise<boolean>
    act(() => { attempt = result.current.resolvePending('retry') })
    const signal = retry.mock.calls[0][0]
    act(() => result.current.cancel())
    await act(async () => { expect(await attempt).toBe(false) })
    expect(signal.aborted).toBe(true)
    expect(result.current.pending).toBe(pending)
    expect(result.current.busy).toBe(false)
    await act(async () => { expect(await result.current.resolvePending('retry')).toBe(true) })
    expect(retry).toHaveBeenCalledTimes(2)
    expect(retry.mock.calls[1][0].aborted).toBe(false)
    expect(result.current.pending).toBeNull()
    expect(uploadFile).toHaveBeenCalledTimes(1)
  })

  it('aborts a late pending result after disposal without publishing new hook state', async () => {
    const request = deferred<FsEntry>()
    vi.mocked(uploadFile).mockReturnValue(request.promise)
    const { result, unmount } = renderHook(() => useProjectFsTransfer('p'))
    let attempt!: ReturnType<typeof result.current.upload>
    act(() => { attempt = result.current.upload('/file', file, 'create', settings) })
    const last = result.current
    const signal = vi.mocked(uploadFile).mock.calls[0][5].signal
    unmount()
    expect(signal.aborted).toBe(true)
    request.reject(new PendingWriteError('p', 'late', async () => entry))
    expect(await attempt).toBeUndefined()
    expect(fsAbortWrite).toHaveBeenCalledExactlyOnceWith('p', 'late')
    expect(result.current).toBe(last)
  })

  it('isolates project lifetimes when an old response arrives during a new upload', async () => {
    const old = deferred<FsEntry>()
    const next = deferred<FsEntry>()
    vi.mocked(uploadFile).mockReturnValueOnce(old.promise).mockReturnValueOnce(next.promise)
    const { result, rerender } = renderHook(({ project }) => useProjectFsTransfer(project), { initialProps: { project: 'p' } })
    let first!: ReturnType<typeof result.current.upload>
    act(() => { first = result.current.upload('/file', file, 'create', settings) })
    const oldOptions = vi.mocked(uploadFile).mock.calls[0][5]
    rerender({ project: 'q' })
    expect(oldOptions.signal.aborted).toBe(true)
    expect(result.current.phase).toBe('idle')
    let second!: ReturnType<typeof result.current.upload>
    act(() => { second = result.current.upload('/file', file, 'create', settings) })
    await act(async () => {
      oldOptions.progress?.(999, true)
      old.reject(new PendingWriteError('p', 'old', async () => entry))
      expect(await first).toBeUndefined()
    })
    expect(result.current.project).toBe('q')
    expect(result.current.phase).toBe('transferring')
    expect(result.current.bytes).toBeNull()
    expect(result.current.pending).toBeNull()
    expect(fsAbortWrite).toHaveBeenCalledExactlyOnceWith('p', 'old')
    await act(async () => { next.resolve(entry); expect(await second).toBe('saved') })
  })

  it('does not return a downloaded Blob after cancellation even if transport resolves late', async () => {
    const request = deferred<Blob>()
    vi.mocked(downloadFile).mockReturnValue(request.promise)
    const { result } = renderHook(() => useProjectFsTransfer('p'))
    let attempt!: ReturnType<typeof result.current.download>
    act(() => { attempt = result.current.download(entry) })
    act(() => result.current.cancel())
    await act(async () => { request.resolve(new Blob(['a\r\n'])); expect(await attempt).toBeUndefined() })
    expect(result.current.notice).toEqual({ kind: 'download-cancelled' })
    expect(result.current.phase).toBe('idle')
  })

  it('dismisses only missing sessions and releases retry tracking before unmount', async () => {
    const retry = vi.fn<() => Promise<FsEntry>>()
    const pending = new PendingWriteError('p', 'write', retry, { status: 404 })
    vi.mocked(uploadFile).mockRejectedValue(pending)
    const { result, unmount } = renderHook(() => useProjectFsTransfer('p'))
    await act(async () => { await result.current.upload('/file', file, 'append', settings, entry) })
    await act(async () => { expect(await result.current.resolvePending('dismiss')).toBe(true) })
    expect(result.current.pending).toBeNull()
    expect(result.current.notice).toEqual({ kind: 'write-dismissed' })
    unmount()
    expect(fsAbortWrite).not.toHaveBeenCalled()
    expect(retry).not.toHaveBeenCalled()
  })
})
