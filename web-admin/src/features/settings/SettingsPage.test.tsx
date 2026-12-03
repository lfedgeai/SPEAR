import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import SettingsPage from '@/features/settings/SettingsPage'

const mockGetExecutionArchiveSettings = vi.fn()
const mockUpdateExecutionArchiveSettings = vi.fn()

vi.mock('@/api/settings', () => ({
  getExecutionArchiveSettings: () => mockGetExecutionArchiveSettings(),
  updateExecutionArchiveSettings: (input: { execution_artifacts_enabled: boolean }) =>
    mockUpdateExecutionArchiveSettings(input),
}))

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <SettingsPage />
    </QueryClientProvider>,
  )
}

describe('SettingsPage', () => {
  beforeEach(() => {
    localStorage.clear()
    mockGetExecutionArchiveSettings.mockReset()
    mockUpdateExecutionArchiveSettings.mockReset()
    mockGetExecutionArchiveSettings.mockResolvedValue({
      settings: {
        execution_artifacts_enabled: true,
        updated_at_ms: 1000,
      },
    })
    mockUpdateExecutionArchiveSettings.mockResolvedValue({
      settings: {
        execution_artifacts_enabled: false,
        updated_at_ms: 2000,
      },
    })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('renders persisted execution artifact setting', async () => {
    renderPage()

    await screen.findByText('Execution artifacts')
    await screen.findByText('Current persisted value: Enabled')
    expect(
      (screen.getByRole('checkbox', { name: 'Enable execution artifacts' }) as HTMLInputElement)
        .checked,
    ).toBe(true)
  })

  it('updates execution artifact setting when saved', async () => {
    renderPage()

    await screen.findByText('Current persisted value: Enabled')
    const checkbox = await screen.findByRole('checkbox', { name: 'Enable execution artifacts' })
    fireEvent.click(checkbox)
    fireEvent.click(screen.getByRole('button', { name: 'Save changes' }))

    await waitFor(() =>
      expect(mockUpdateExecutionArchiveSettings).toHaveBeenCalledWith({
        execution_artifacts_enabled: false,
      }),
    )
    await screen.findByText('Current persisted value: Disabled')
  })
})
