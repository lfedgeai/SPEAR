import { fetchJson, getAdminToken } from '@/api/client'
import type { GetExecutionCapturesResponse } from '@/api/types'

function buildAdminUrl(path: string) {
  const baseUrl = (import.meta.env.VITE_SMS_ADMIN_BASE_URL as string | undefined) || ''
  return baseUrl ? `${baseUrl}${path}` : path
}

/**
 * Fetch grouped execution captures from the Web Admin API.
 * 从 Web Admin API 拉取按 capture 分组后的 execution 观测数据。
 */
export function getExecutionCaptures(execution_id: string) {
  return fetchJson<GetExecutionCapturesResponse>(
    `/admin/api/executions/${encodeURIComponent(execution_id)}/captures`,
  )
}

/**
 * Build a direct download URL for one execution artifact.
 * 为单个 execution artifact 构造直接下载 URL。
 */
export function getExecutionArtifactDownloadUrl(input: {
  execution_id: string
  path: string
}) {
  return buildAdminUrl(
    `/admin/api/executions/${encodeURIComponent(input.execution_id)}/artifacts/content/${encodeURIComponent(input.path)}`,
  )
}

/**
 * Fetch one execution artifact as text for inline preview.
 * 以内联预览的方式按文本读取一个 execution artifact。
 */
export async function getExecutionArtifactText(input: {
  execution_id: string
  path: string
}) {
  const token = getAdminToken()
  const headers: Record<string, string> = {}
  if (token) headers.Authorization = `Bearer ${token}`
  const resp = await fetch(getExecutionArtifactDownloadUrl(input), { headers })
  if (!resp.ok) throw new Error(`Preview failed: HTTP ${resp.status}`)
  return {
    body: await resp.text(),
    contentType: resp.headers.get('content-type') || 'text/plain',
  }
}
