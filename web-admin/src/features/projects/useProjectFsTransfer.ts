/** Own transfer lifetimes, not directory queries, display text or another uploader.
 * 管理传输生命周期，不承载目录查询、展示文案或第二套上传实现。 */
import { useEffect, useRef, useState } from 'react'
import { fsAbortWrite, type FsEntry, type FsSettings, type FsWriteMode } from '@/api/project-fs'
import { downloadFile, PendingWriteError, uploadFile } from '@/api/project-fs-transfer'

export type TransferNotice =
  | { kind: 'error'; cause: unknown }
  | { kind: 'upload-cancelled' | 'download-cancelled' | 'write-cancelled' | 'write-dismissed' }
export type PendingResolution = 'retry' | 'abort' | 'dismiss'
type Snapshot = {
  project: string
  phase: 'idle' | 'transferring' | 'committing' | 'resolving'
  bytes: number | null
  pending: PendingWriteError | null
  notice: TransferNotice | null
}
type Lifetime = {
  project: string
  disposed: boolean
  controller: AbortController | null
  pending: PendingWriteError | null
}
const initial = (project: string): Snapshot =>
  ({ project, phase: 'idle', bytes: null, pending: null, notice: null })

export function useProjectFsTransfer(projectId: string) {
  const [snapshot, setSnapshot] = useState(() => initial(projectId))
  const lifetime = useRef<Lifetime | null>(null)
  useEffect(() => {
    const current: Lifetime = { project: projectId, disposed: false, controller: null, pending: null }
    lifetime.current = current
    return () => {
      current.disposed = true
      current.controller?.abort()
      const pending = current.pending
      current.pending = null
      if (pending) void fsAbortWrite(pending.project, pending.writeId).catch(() => undefined)
    }
  }, [projectId])

  function live(current: Lifetime) {
    return !current.disposed && lifetime.current === current
  }
  function update(current: Lifetime, patch: Partial<Snapshot>) {
    if (live(current)) setSnapshot(previous => ({
      ...(previous.project === current.project ? previous : initial(current.project)), ...patch,
    }))
  }
  function start(resolving = false) {
    const current = lifetime.current
    if (!current || !live(current) || current.project !== projectId || current.controller
      || (!resolving && current.pending)) return
    current.controller = new AbortController()
    update(current, { phase: resolving ? 'resolving' : 'transferring', bytes: null, notice: null })
    return { current, controller: current.controller }
  }
  function finish(current: Lifetime) {
    current.controller = null
    update(current, { phase: 'idle', bytes: null })
  }
  function progress(current: Lifetime) {
    return (bytes: number, committing: boolean) =>
      update(current, { bytes, phase: committing ? 'committing' : 'transferring' })
  }
  async function retain(current: Lifetime, pending: PendingWriteError) {
    if (!live(current)) {
      await fsAbortWrite(pending.project, pending.writeId).catch(() => undefined)
      return
    }
    current.pending = pending
    update(current, { pending, notice: { kind: 'error', cause: pending } })
  }

  async function upload(path: string, file: File, mode: FsWriteMode, settings: FsSettings, selected?: FsEntry) {
    const operation = start()
    if (!operation) return
    const { current, controller } = operation
    try {
      await uploadFile(projectId, path, file, mode, settings,
        { signal: controller.signal, progress: progress(current) }, selected)
      return live(current) ? 'saved' as const : undefined
    } catch (error) {
      if (error instanceof PendingWriteError) {
        await retain(current, error)
        return live(current) ? 'pending' as const : undefined
      }
      update(current, { notice: controller.signal.aborted
        ? { kind: 'upload-cancelled' } : { kind: 'error', cause: error } })
    } finally { finish(current) }
  }

  async function resolvePending(resolution: PendingResolution) {
    const pending = lifetime.current?.pending
    if (!pending || (resolution === 'dismiss' && !pending.sessionMissing)) return false
    const operation = start(true)
    if (!operation) return false
    const { current, controller } = operation
    // A retry is cancellable before its first progress callback or PUT response.
    // 首次进度回调或 PUT 响应之前，重试也必须能够取消。
    if (resolution === 'retry') update(current, { phase: 'transferring' })
    try {
      if (resolution === 'abort') await fsAbortWrite(pending.project, pending.writeId)
      else if (resolution === 'retry') await pending.retry(controller.signal)
      if (!live(current)) return false
      // Dismissal drops only local tracking; it never replays or cancels a write.
      // 确认退出只丢弃本地跟踪，绝不重放或取消写入。
      current.pending = null
      update(current, { pending: null, notice: resolution === 'retry' ? null
        : { kind: resolution === 'abort' ? 'write-cancelled' : 'write-dismissed' } })
      return true
    } catch (error) {
      if (live(current)) {
        const next = error instanceof PendingWriteError ? error
          : new PendingWriteError(pending.project, pending.writeId, pending.retry, error)
        if (error instanceof PendingWriteError || next.sessionMissing) await retain(current, next)
        else update(current, { notice: { kind: 'error', cause: error } })
      }
      return false
    } finally { finish(current) }
  }

  async function download(entry: FsEntry) {
    const operation = start()
    if (!operation) return
    const { current, controller } = operation
    try {
      const blob = await downloadFile(projectId, entry,
        { signal: controller.signal, progress: progress(current) })
      controller.signal.throwIfAborted()
      return live(current) ? blob : undefined
    } catch (error) {
      update(current, { notice: controller.signal.aborted
        ? { kind: 'download-cancelled' } : { kind: 'error', cause: error } })
    } finally { finish(current) }
  }

  const state = snapshot.project === projectId ? snapshot : initial(projectId)
  return {
    ...state, busy: state.phase !== 'idle', upload, download, resolvePending,
    cancel: () => lifetime.current?.controller?.abort(),
    clearNotice: () => {
      const current = lifetime.current
      if (current) update(current, { notice: null })
    },
  }
}
