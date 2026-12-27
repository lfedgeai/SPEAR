/** Transfer one handle at a time; only explicit close publishes.
 * 每次传输使用一个句柄，只有显式 close 才发布。 */
import {
  fsAbort, fsClose, fsOpen, fsRead, fsWrite,
  type FsEntry, type FsSettings, type FsWriteMode,
} from './project-fs'

export class PendingCloseError extends Error {
  readonly project: string
  readonly handle: string
  constructor(project: string, handle: string) {
    super('Close was not confirmed. Retry the same handle; do not upload or append again.')
    this.project = project
    this.handle = handle
  }
}
type TransferOptions = {
  signal: AbortSignal
  progress?: (bytes: number, closing: boolean) => void
}

/** Cleanup failure leaves expiry as fallback, never invokes close.
 * 清理失败由句柄过期兜底，绝不调用 close。 */
async function cleanup(project: string, handle: string) {
  await fsAbort(project, handle).catch(() => undefined)
}

export async function uploadFile(
  project: string, path: string, file: Blob, mode: FsWriteMode,
  settings: FsSettings, options: TransferOptions, selected?: FsEntry,
) {
  const original = mode === 'append' ? selected?.size ?? 0 : 0
  if (file.size + original > settings.max_write_buffer_bytes) {
    throw new Error('File exceeds the write buffer limit (including existing bytes for append).')
  }
  const chunk = Math.min(65536, settings.max_transfer_bytes)
  if (!Number.isInteger(chunk) || chunk <= 0) throw new Error('Invalid transfer limit.')
  options.signal.throwIfAborted()
  // Keep open observable so cancellation can release the returned handle.
  // 保留 open 的返回值，便于取消后释放已建立的句柄。
  const handle = await fsOpen(project, path, mode, selected?.revision)
  try {
    options.signal.throwIfAborted()
    for (let sent = 0; sent < file.size;) {
      const part = file.slice(sent, Math.min(sent + chunk, file.size))
      const offset = handle.offset + sent
      const result = await fsWrite(project, handle.handle_id, offset, part, options.signal)
      if (result.next_offset !== offset + part.size) throw new Error('Unexpected write offset.')
      sent += part.size
      options.progress?.(sent, false)
    }
    options.signal.throwIfAborted()
  } catch (error) {
    await cleanup(project, handle.handle_id)
    throw error
  }
  options.progress?.(file.size, true)
  try {
    return await fsClose(project, handle.handle_id)
  } catch {
    // Do not abort an unknown publication outcome or replay append.
    // 发布结果未知时不自动取消，也不重放 append。
    if (options.signal.aborted) await cleanup(project, handle.handle_id)
    throw new PendingCloseError(project, handle.handle_id)
  }
}

export async function downloadFile(project: string, entry: FsEntry, options: TransferOptions) {
  options.signal.throwIfAborted()
  const handle = await fsOpen(project, entry.path, 'read', entry.revision)
  try {
    const parts: ArrayBuffer[] = []
    for (let offset = 0; offset < handle.entry.size;) {
      options.signal.throwIfAborted()
      const length = Math.min(65536, handle.entry.size - offset)
      const data = await fsRead(project, handle.handle_id, offset, length, options.signal)
      if (data.byteLength === 0 || data.byteLength > length) throw new Error('Invalid download range.')
      parts.push(data)
      offset += data.byteLength
      options.progress?.(offset, false)
    }
    options.signal.throwIfAborted()
    return new Blob(parts, { type: 'application/octet-stream' })
  } finally {
    await cleanup(project, handle.handle_id)
  }
}
