import { fetchJson } from '@/api/client'

export type CredentialInfo = {
  name: string
  provider_kind: string
  version: number
  description?: string
  disabled: boolean
  created_at_ms: number
  updated_at_ms: number
  referenced_by_count?: number
}

export type ListCredentialsResponse = {
  success: boolean
  message?: string
  revision?: number
  total_count?: number
  enabled_count?: number
  disabled_count?: number
  credentials?: CredentialInfo[]
}

export type ListCredentialsParams = {
  q?: string
  status?: 'all' | 'enabled' | 'disabled'
  limit?: number
  offset?: number
}

export type UpsertCredentialBody = {
  name: string
  secret?: string
  description?: string
  disabled?: boolean
}

export type UpsertCredentialResponse = {
  success: boolean
  message?: string
  revision?: number
}

export type DeleteCredentialResponse = {
  success: boolean
  message?: string
  revision?: number
  deleted?: boolean
}

const JSON_REQUEST_HEADERS = {
  'content-type': 'application/json',
} as const

const CREDENTIALS_API_BASE = '/admin/api/credentials'

export function listCredentials(params: ListCredentialsParams = {}) {
  const url = new URL(CREDENTIALS_API_BASE, window.location.origin)
  if (params.q) url.searchParams.set('q', params.q)
  if (params.status && params.status !== 'all') {
    url.searchParams.set('status', params.status)
  }
  if (typeof params.limit === 'number') url.searchParams.set('limit', String(params.limit))
  if (typeof params.offset === 'number') url.searchParams.set('offset', String(params.offset))
  return fetchJson<ListCredentialsResponse>(url.pathname + url.search)
}

export function upsertCredential(body: UpsertCredentialBody) {
  return fetchJson<UpsertCredentialResponse>(CREDENTIALS_API_BASE, {
    method: 'POST',
    headers: JSON_REQUEST_HEADERS,
    body: JSON.stringify(body),
  })
}

export function deleteCredential(name: string) {
  return fetchJson<DeleteCredentialResponse>(
    `${CREDENTIALS_API_BASE}/${encodeURIComponent(name)}`,
    { method: 'DELETE' },
  )
}
