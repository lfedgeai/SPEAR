/**
 * Covers credential registry server-side filtering and pagination.
 * 覆盖凭据注册表的服务端过滤与分页。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockListCredentials = vi.fn()
const mockDeleteCredential = vi.fn()
const mockUpsertCredential = vi.fn()

vi.mock('@/api/credentials', () => ({
  listCredentials: (params: unknown) => mockListCredentials(params),
  deleteCredential: (name: string) => mockDeleteCredential(name),
  upsertCredential: (input: unknown) => mockUpsertCredential(input),
}))

import CredentialsPage from '@/features/ai-credentials/CredentialsPage'

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  return render(
    <QueryClientProvider client={client}>
      <CredentialsPage />
    </QueryClientProvider>,
  )
}

describe('CredentialsPage', () => {
  beforeEach(() => {
    mockDeleteCredential.mockReset()
    mockUpsertCredential.mockReset()
    mockListCredentials.mockReset()
    mockListCredentials.mockResolvedValue({
      success: true,
      total_count: 25,
      enabled_count: 18,
      disabled_count: 7,
      credentials: Array.from({ length: 20 }, (_, index) => ({
        name: `cred-${index + 1}`,
        provider_kind: 'openai',
        version: 1,
        description: `credential ${index + 1}`,
        disabled: false,
        created_at_ms: 1000,
        updated_at_ms: 1000 + index,
        referenced_by_count: 0,
      })),
    })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('requests server-side credential filters and pagination', async () => {
    mockListCredentials.mockResolvedValueOnce({
      success: true,
      total_count: 25,
      enabled_count: 18,
      disabled_count: 7,
      credentials: Array.from({ length: 20 }, (_, index) => ({
        name: `cred-${index + 1}`,
        provider_kind: 'openai',
        version: 1,
        description: `credential ${index + 1}`,
        disabled: false,
        created_at_ms: 1000,
        updated_at_ms: 1000 + index,
        referenced_by_count: 0,
      })),
    })
    mockListCredentials.mockResolvedValueOnce({
      success: true,
      total_count: 6,
      enabled_count: 18,
      disabled_count: 7,
      credentials: [
        {
          name: 'cred-21',
          provider_kind: 'openai',
          version: 1,
          description: 'credential 21',
          disabled: false,
          created_at_ms: 1000,
          updated_at_ms: 1021,
          referenced_by_count: 0,
        },
      ],
    })

    renderPage()

    await screen.findByText('cred-1')
    expect(mockListCredentials).toHaveBeenNthCalledWith(1, {
      q: '',
      status: 'all',
      limit: 20,
      offset: 0,
    })

    fireEvent.change(screen.getByPlaceholderText('Search by name, kind, or description'), {
      target: { value: 'cred-21' },
    })

    await screen.findByText('cred-21')
    expect(mockListCredentials).toHaveBeenNthCalledWith(2, {
      q: 'cred-21',
      status: 'all',
      limit: 20,
      offset: 0,
    })
  })
})
