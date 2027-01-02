/** Independent ProjectFS transport; no Object identities.
 * 独立 ProjectFS 传输，不包含 Object 标识。 */
import { fetchJson, fetchResponse } from './client'
import { buildAdminPath } from './query'

export type FsEntry = {
  id: string; path: string; kind: 1 | 2; size: number
  revision: number; content_revision: number; content_type: string
}
export type FsSettings = {
  agent_writable: boolean; max_write_buffer_bytes: number
  max_transfer_bytes: number; close_timeout_secs: number
}
export type FsHandle = {
  handle_id: string; offset: number; entry: FsEntry; close_timeout_secs: number
}
export type FsWriteMode = 'create' | 'replace' | 'append'
export type FsWriteSession = {
  write_id: string; project_id: string; state: number; entry: FsEntry
  expires_at_ms: number; max_expires_at_ms: number
}
export type FsUploadSpec = { size: number; sha256: number[]; content_type: string }
export type FsUploadTicket = { url: string; headers: Record<string, string>; expires_in_secs: number }

/** Validate mutation paths without silently normalizing names.
 * 校验修改路径，不静默规范化名称。 */
export function validFsPath(path: string) {
  return path.length <= 4096 && path.startsWith('/') && path !== '/'
    && path.slice(1).split('/').every(name =>
      /^[A-Za-z0-9._-]{1,128}$/.test(name) && name !== '.' && name !== '..')
}

function base(project: string) {
  return `/admin/api/projects/${encodeURIComponent(project)}/fs`
}
function json(method: string, body: unknown): RequestInit {
  return { method, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }
}
function handlePath(project: string, handle: string) {
  return `${base(project)}/handles/${encodeURIComponent(handle)}`
}
export function fsSettings(project: string, writable?: boolean) {
  return fetchJson<FsSettings>(`${base(project)}/settings`,
    writable === undefined ? undefined : json('PUT', { agent_writable: writable }))
}
export function fsList(project: string, path: string, after_name = '') {
  return fetchJson<{ entries: FsEntry[]; next_name: string }>(
    buildAdminPath(`${base(project)}/list`, { path, after_name, limit: 64 }))
}
export function fsMkdir(project: string, path: string) {
  return fetchJson<FsEntry>(`${base(project)}/entry`, json('POST', { path }))
}
export function fsMove(project: string, path: string, destination: string) {
  return fetchJson<FsEntry>(`${base(project)}/move`, json('POST', { path, destination }))
}
export function fsRemove(project: string, path: string) {
  return fetchJson<{ success: boolean }>(buildAdminPath(`${base(project)}/entry`, { path }), { method: 'DELETE' })
}
export function fsOpen(project: string, path: string, mode: 'read', expected_revision?: number) {
  return fetchJson<FsHandle>(`${base(project)}/handles`, json('POST', { path, mode, expected_revision }))
}
export function fsAbort(project: string, handle: string) {
  return fetchJson<{ success: boolean }>(handlePath(project, handle), { method: 'DELETE' })
}
export async function fsRead(project: string, handle: string, offset: number, length: number, signal?: AbortSignal) {
  const response = await fetchResponse(
    buildAdminPath(`${handlePath(project, handle)}/data`, { offset, length }), { signal })
  return response.arrayBuffer()
}

/** Only control metadata uses the administrator origin; bytes use the signed URL.
 * 只有控制元数据经过管理端，文件字节使用签名 URL。 */
function writePath(project: string, id: string) {
  return `${base(project)}/writes/${encodeURIComponent(id)}`
}
export function fsBeginWrite(project: string, id: string, path: string, mode: FsWriteMode, expected_content_revision?: number) {
  return fetchJson<FsWriteSession>(`${base(project)}/writes`,
    json('POST', { write_id: id, path, mode, expected_content_revision }))
}
export function fsPrepareUpload(project: string, id: string, spec: FsUploadSpec) {
  return fetchJson<{ session: FsWriteSession; ticket: FsUploadTicket }>(
    `${writePath(project, id)}/prepare`, json('POST', spec))
}
export function fsRenewWrite(project: string, id: string) {
  return fetchJson<FsWriteSession>(`${writePath(project, id)}/renew`, { method: 'POST' })
}
export function fsCommitWrite(project: string, id: string) {
  return fetchJson<FsEntry>(`${writePath(project, id)}/commit`, { method: 'POST' })
}
export function fsWriteStatus(project: string, id: string) {
  return fetchJson<FsWriteSession>(writePath(project, id))
}
export function fsAbortWrite(project: string, id: string) {
  return fetchJson<FsWriteSession>(writePath(project, id), { method: 'DELETE' })
}
export async function fsReadWriteBase(project: string, id: string, offset: number, length: number, signal: AbortSignal) {
  const response = await fetchResponse(buildAdminPath(`${writePath(project, id)}/base`, { offset, length }), { signal })
  return response.arrayBuffer()
}
