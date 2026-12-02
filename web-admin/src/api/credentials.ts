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
  credentials?: CredentialInfo[]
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

export function listCredentials() {
  return fetchJson<ListCredentialsResponse>(CREDENTIALS_API_BASE)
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
