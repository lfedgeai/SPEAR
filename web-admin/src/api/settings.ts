import { fetchJson } from '@/api/client'
import type { GetExecutionArchiveSettingsResponse } from '@/api/types'

/**
 * Read global execution archive settings from Web Admin API.
 * 从 Web Admin API 读取全局 execution archive 设置。
 */
export function getExecutionArchiveSettings() {
  return fetchJson<GetExecutionArchiveSettingsResponse>('/admin/api/settings/execution-archive')
}

/**
 * Update global execution archive settings through Web Admin API.
 * 通过 Web Admin API 更新全局 execution archive 设置。
 */
export function updateExecutionArchiveSettings(input: { execution_artifacts_enabled: boolean }) {
  return fetchJson<GetExecutionArchiveSettingsResponse>('/admin/api/settings/execution-archive', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input),
  })
}
