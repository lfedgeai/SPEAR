import { fetchJson } from '@/api/client'
import { buildAdminPath } from '@/api/query'
import type {
  GatewaySessionDetailResponse,
  ListGatewaySessionsResponse,
  ListGatewayTriggersResponse,
} from '@/api/types'

type ListGatewaySessionsInput = {
  task_id: string
  endpoint?: string
  status?: string
  limit?: number
  page_token?: string
}

type ListGatewayTriggersInput = {
  task_id: string
  session_id?: string
  status?: string
  limit?: number
  page_token?: string
}

type GetGatewaySessionDetailInput = {
  task_id: string
  session_id: string
  trigger_limit?: number
  trigger_page_token?: string
}

/**
 * List gateway runtime sessions for one task.
 * 列出某个 task 的 gateway runtime session。
 */
export function listGatewaySessions(input: ListGatewaySessionsInput) {
  return fetchJson<ListGatewaySessionsResponse>(
    buildAdminPath(`/tasks/${encodeURIComponent(input.task_id)}/gateway-sessions`, {
      endpoint: input.endpoint,
      status: input.status,
      limit: input.limit,
      page_token: input.page_token,
    }),
  )
}

/**
 * List gateway runtime triggers for one task.
 * 列出某个 task 的 gateway runtime trigger。
 */
export function listGatewayTriggers(input: ListGatewayTriggersInput) {
  return fetchJson<ListGatewayTriggersResponse>(
    buildAdminPath(`/tasks/${encodeURIComponent(input.task_id)}/gateway-triggers`, {
      session_id: input.session_id,
      status: input.status,
      limit: input.limit,
      page_token: input.page_token,
    }),
  )
}

/**
 * Get one gateway session detail view.
 * 获取单条 gateway session 的聚合详情。
 */
export function getGatewaySessionDetail(input: GetGatewaySessionDetailInput) {
  return fetchJson<GatewaySessionDetailResponse>(
    buildAdminPath(
      `/tasks/${encodeURIComponent(input.task_id)}/gateway-sessions/${encodeURIComponent(
        input.session_id,
      )}`,
      {
        trigger_limit: input.trigger_limit,
        trigger_page_token: input.trigger_page_token,
      },
    ),
  )
}
