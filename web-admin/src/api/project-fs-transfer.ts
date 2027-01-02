/** Direct immutable uploads use one durable write ID through all retries.
 * 不可变直传的所有重试始终使用同一持久 write ID。 */
import {
  fsAbort, fsOpen, fsRead, fsBeginWrite, fsPrepareUpload, fsCommitWrite,
  fsAbortWrite, fsReadWriteBase, fsRenewWrite, fsWriteStatus,
  type FsEntry, type FsSettings, type FsWriteMode, type FsUploadSpec,
} from './project-fs'

/** Retain one frozen write; each retry belongs to its current caller's lifetime.
 * 保留同一冻结写入，每次重试由当前调用方的生命周期管理。 */
export class PendingWriteError extends Error {
  readonly project: string
  readonly writeId: string
  readonly retry: (signal: AbortSignal) => Promise<FsEntry>
  constructor(project: string, writeId: string, retry: (signal: AbortSignal) => Promise<FsEntry>, cause?: unknown) {
    super('Save was not confirmed. Retry the same write; do not start another upload or append.', { cause })
    this.project = project
    this.writeId = writeId
    this.retry = retry
  }

  /** A missing control record is not evidence of either publication or rollback.
   * 控制记录缺失既不证明已经发布，也不证明已经回滚。 */
  get sessionMissing(): boolean {
    return !!this.cause && typeof this.cause === 'object' && 'status' in this.cause && this.cause.status === 404
  }
}
type TransferOptions = {
  signal: AbortSignal
  progress?: (bytes: number, committing: boolean) => void
}

class TerminalWriteError extends Error {}

/** Read bounded Blob bytes using the browser API, including File objects.
 * 使用浏览器 API 读取有界 Blob 字节，也支持 File。 */
function bytes(blob: Blob): Promise<ArrayBuffer> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result as ArrayBuffer)
    reader.onerror = () => reject(reader.error)
    reader.readAsArrayBuffer(blob)
  })
}

async function finishUpload(project: string, id: string, file: Blob, spec: FsUploadSpec, options: TransferOptions): Promise<FsEntry> {
  const retry = (signal: AbortSignal): Promise<FsEntry> => finishUpload(project, id, file, spec, { ...options, signal })
  try {
    options.signal.throwIfAborted()
    // An already committed result survives later replacement/deletion.
    // 已提交结果在后续覆盖或删除后仍然有效。
    const status = await fsWriteStatus(project, id)
    options.signal.throwIfAborted()
    if (status.state === 3) return status.entry
    if (status.state !== 1 && status.state !== 2) throw new TerminalWriteError('Write is terminal.')
    const { ticket } = await fsPrepareUpload(project, id, spec)
    options.signal.throwIfAborted()
    const timeout = AbortSignal.timeout(Math.min(ticket.expires_in_secs, 120) * 1000)
    try {
      // Never attach admin credentials or follow redirects with bearer capabilities.
      // 不附带管理端凭证，也不携带 bearer 能力跟随重定向。
      await fetch(ticket.url, {
        method: 'PUT', headers: ticket.headers, body: file, credentials: 'omit', redirect: 'error',
        signal: AbortSignal.any([options.signal, timeout]),
      })
    } catch {
      // Lost PUT responses and conditional conflicts are resolved by verified commit.
      // PUT 响应丢失或条件冲突由带校验的提交确认结果。
      options.signal.throwIfAborted()
    }
    options.signal.throwIfAborted()
    options.progress?.(file.size, true)
    return await fsCommitWrite(project, id)
  } catch (error) {
    if (error instanceof TerminalWriteError) throw error
    if (options.signal.aborted) {
      await fsAbortWrite(project, id).catch(() => undefined)
      throw error
    }
    throw new PendingWriteError(project, id, retry, error)
  }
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
  const id = crypto.randomUUID()
  let complete: Blob
  let spec: FsUploadSpec
  try {
    const session = await fsBeginWrite(project, id, path, mode, selected?.content_revision)
    options.signal.throwIfAborted()
    const base = mode === 'append' ? session.entry.size : 0
    if (base + file.size > settings.max_write_buffer_bytes) throw new Error('File exceeds the write buffer limit (including existing bytes for append).')
    const parts: BlobPart[] = []
    let renewed = Date.now()
    for (let offset = 0; offset < base;) {
      options.signal.throwIfAborted()
      if (Date.now() - renewed >= 30000) {
        await fsRenewWrite(project, id)
        renewed = Date.now()
      }
      const length = Math.min(chunk, base - offset)
      const data = await fsReadWriteBase(project, id, offset, length, options.signal)
      if (data.byteLength !== length) throw new Error('Invalid append base range.')
      parts.push(data)
      offset += data.byteLength
    }
    complete = new Blob([...parts, file], { type: file.type || 'application/octet-stream' })
    const sha256 = new Uint8Array(await crypto.subtle.digest('SHA-256', await bytes(complete)))
    spec = { size: complete.size, sha256: Array.from(sha256), content_type: complete.type }
    options.signal.throwIfAborted()
  } catch (error) {
    await fsAbortWrite(project, id).catch(() => undefined)
    throw error
  }
  return finishUpload(project, id, complete, spec, options)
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
    await fsAbort(project, handle.handle_id).catch(() => undefined)
  }
}
