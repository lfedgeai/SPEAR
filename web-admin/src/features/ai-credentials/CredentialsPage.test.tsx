/**
 * Covers credential registry server-side filtering and pagination.
 * 覆盖凭据注册表的服务端过滤与分页。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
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
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'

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
    setLanguagePreference('en')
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
    setLanguagePreference('en')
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
    expect(within(screen.getByLabelText('Resource summary')).getByText('25').textContent).toBe('25')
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
    // Overall counts must not shrink to the six matching results.
    // 全量统计不能缩减为六条匹配结果。
    const summary = screen.getByLabelText('Resource summary')
    expect(within(summary).getByText('25').textContent).toBe('25')
    expect(within(summary).getByText('18').textContent).toBe('18')
    expect(within(summary).getByText('7').textContent).toBe('7')
    expect(mockListCredentials).toHaveBeenNthCalledWith(2, {
      q: 'cred-21',
      status: 'all',
      limit: 20,
      offset: 0,
    })
  })

  it('does not display zero while credential statistics are still loading', () => {
    mockListCredentials.mockReturnValue(new Promise(() => {}))
    renderPage()
    const summary = screen.getByLabelText('Resource summary')
    expect(within(summary).getAllByLabelText('Loading count')).toHaveLength(3)
    expect(within(summary).queryByText('0')).toBeNull()
  })

  it.each([
    { success: false, enabled_count: 0, disabled_count: 0 },
    { success: true },
  ])('keeps failed or incomplete credential aggregates unavailable: %j', async response => {
    mockListCredentials.mockResolvedValue(response)
    renderPage()
    const summary = screen.getByLabelText('Resource summary')
    expect(await within(summary).findAllByLabelText('Statistics unavailable')).toHaveLength(3)
    expect(within(summary).queryByText('0')).toBeNull()
  })

  it('switches summary labels without resetting an open credential draft', async () => {
    renderPage()
    await screen.findByText('cred-1')
    fireEvent.click(screen.getByRole('button', { name: 'Create' }))
    const name = screen.getByPlaceholderText('e.g. openai-default')
    fireEvent.change(name, { target: { value: 'Draft <&>' } })
    act(() => setLanguagePreference('zh'))
    expect(screen.getByLabelText('资源概况').querySelector('dt')?.textContent).toBe('总计')
    expect((name as HTMLInputElement).value).toBe('Draft <&>')
    expect(mockListCredentials).toHaveBeenCalledTimes(1)
  })
})
