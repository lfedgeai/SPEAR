import { fetchJson } from '@/api/client'

export type TerminateExecutionResponse = {
  success: boolean
  message?: string
  execution_id?: string
  node_uuid?: string
  final_status?: number
}

export function terminateExecution(input: { execution_id: string; reason?: string }) {
  return fetchJson<TerminateExecutionResponse>(
    `/admin/api/executions/${encodeURIComponent(input.execution_id)}/terminate`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ reason: input.reason || '' }),
    },
  )
}

export type DeleteExecutionHistoryResponse = {
  success: boolean
  message?: string
  execution_id?: string
}

// Delete archived execution data through the admin BFF.
// 通过 admin BFF 删除归档的 execution 数据。
export function deleteExecutionHistory(input: { execution_id: string }) {
  return fetchJson<DeleteExecutionHistoryResponse>(
    `/admin/api/executions/${encodeURIComponent(input.execution_id)}`,
    {
      method: 'DELETE',
    },
  )
}

export type DestroyInstanceResponse = {
  success: boolean
  message?: string
  instance_id?: string
  node_uuid?: string
}

export type BatchDeleteExecutionResponse = {
  success: boolean
  results: DeleteExecutionHistoryResponse[]
}

/** Results are per identifier; aggregate success does not imply atomicity.
 * 结果按标识符返回；整体成功字段不代表事务原子性。 */
export function deleteExecutionHistoryBatch(executionIds: string[]) {
  return fetchJson<BatchDeleteExecutionResponse>('/admin/api/executions/batch-delete', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ execution_ids: executionIds }),
  })
}

export function destroyInstance(input: {
  instance_id: string
  node_uuid: string
  reason?: string
}) {
  return fetchJson<DestroyInstanceResponse>(
    `/admin/api/instances/${encodeURIComponent(input.instance_id)}/destroy`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ node_uuid: input.node_uuid, reason: input.reason || '' }),
    },
  )
}
