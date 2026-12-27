/** Exercise real selectors and form state, mocking only the HTTP boundary.
 * 使用真实选择器和表单状态，只模拟 HTTP 边界。 */
import '@testing-library/jest-dom/vitest'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { getExecutionArchiveSettings, updateExecutionArchiveSettings } from '@/api/settings'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'
import { FONT_SIZE_KEY, setFontSize, startFontSizeSync } from '@spear/web-ui/font-size'
import AppShell from '@/app/AppShell'

vi.mock('@/api/settings', () => ({
  getExecutionArchiveSettings: vi.fn(),
  updateExecutionArchiveSettings: vi.fn(),
}))
let client: QueryClient
let stopFontSizeSync: () => void
beforeEach(() => {
  setLanguagePreference('en')
  setFontSize('standard')
  stopFontSizeSync = startFontSizeSync()
  localStorage.removeItem('ADMIN_TOKEN')
  window.location.hash = '#/settings'
  vi.mocked(getExecutionArchiveSettings).mockResolvedValue({
    settings: { execution_artifacts_enabled: true, updated_at_ms: 1000 },
  })
  vi.mocked(updateExecutionArchiveSettings).mockResolvedValue({
    settings: { execution_artifacts_enabled: false, updated_at_ms: 2000 },
  })
  client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } })
})
afterEach(() => {
  cleanup()
  stopFontSizeSync()
  setFontSize('standard')
  localStorage.removeItem(FONT_SIZE_KEY)
  client.clear()
  vi.clearAllMocks()
  setLanguagePreference('en')
})

describe('SettingsPage', () => {
  // Preserve the original persisted-value and save-payload regressions.
  // 保留原有持久化值展示与保存请求回归用例。
  it('renders persisted execution artifact setting', async () => {
    render(<QueryClientProvider client={client}><AppShell /></QueryClientProvider>)
    await screen.findByText('Execution artifacts')
    await screen.findByText('Current persisted value: Enabled')
    expect(screen.getByRole('checkbox', { name: 'Enable execution artifacts' })).toBeChecked()
  })

  it('updates execution artifact setting when saved', async () => {
    render(<QueryClientProvider client={client}><AppShell /></QueryClientProvider>)
    await screen.findByText('Current persisted value: Enabled')
    fireEvent.click(screen.getByRole('checkbox', { name: 'Enable execution artifacts' }))
    fireEvent.click(screen.getByRole('button', { name: 'Save changes' }))
    await waitFor(() => expect(vi.mocked(updateExecutionArchiveSettings).mock.calls[0]?.[0]).toEqual({
      execution_artifacts_enabled: false,
    }))
    await screen.findByText('Current persisted value: Disabled')
  })

  it('synchronizes both selectors and preserves unsaved settings and stable navigation', async () => {
    render(<QueryClientProvider client={client}><AppShell /></QueryClientProvider>)
    const checkbox = await screen.findByRole('checkbox')
    await waitFor(() => expect(checkbox).not.toBeDisabled())
    const token = screen.getByPlaceholderText('Optional Bearer token')
    fireEvent.change(token, { target: { value: 'unsaved<&>token' } })
    fireEvent.click(checkbox)
    const selectors = screen.getAllByRole('combobox', { name: /Language/ })
    expect(selectors).toHaveLength(2)
    fireEvent.change(selectors[0], { target: { value: 'zh' } })
    expect(selectors[1]).toHaveValue('zh')
    expect(screen.getByTestId('nav-settings').textContent).toBe('设置')
    expect(screen.getByTestId('nav-settings')).toHaveAttribute('href', '#/settings')
    expect(token).toHaveValue('unsaved<&>token')
    expect(checkbox).not.toBeChecked()
    expect(localStorage.getItem('ADMIN_TOKEN')).toBeNull()
    expect(updateExecutionArchiveSettings).not.toHaveBeenCalled()
    expect(getExecutionArchiveSettings).toHaveBeenCalledTimes(1)
    act(() => setLanguagePreference('en'))
    expect(selectors[0]).toHaveValue('en')
    expect(screen.getByTestId('nav-settings').textContent).toBe('Settings')
    expect(token).toHaveValue('unsaved<&>token')
    expect(checkbox).not.toBeChecked()
  })

  // Font changes are local UI updates, never form submissions or remounts.
  // 字号变化仅更新本地界面，不提交或重新挂载表单。
  it('changes and synchronizes font size while preserving unsaved admin settings', async () => {
    render(<QueryClientProvider client={client}><AppShell /></QueryClientProvider>)
    const checkbox = await screen.findByRole('checkbox')
    await waitFor(() => expect(checkbox).not.toBeDisabled())
    const token = screen.getByPlaceholderText('Optional Bearer token')
    fireEvent.change(token, { target: { value: 'draft <&>\n' } })
    fireEvent.click(checkbox)
    const select = screen.getByRole('combobox', { name: 'Font size' })
    expect(select).toHaveValue('standard')
    fireEvent.change(select, { target: { value: 'extra-large' } })
    expect(document.documentElement.style.fontSize).toBe('125%')
    expect(localStorage.getItem(FONT_SIZE_KEY)).toBe('extra-large')
    act(() => window.dispatchEvent(new StorageEvent('storage', {
      key: FONT_SIZE_KEY, newValue: 'small', storageArea: localStorage,
    })))
    expect(select).toHaveValue('small')
    expect(document.documentElement.style.fontSize).toBe('87.5%')
    expect(screen.getByPlaceholderText('Optional Bearer token')).toBe(token)
    // Native single-line inputs remove newlines, independently of preferences.
    // 原生单行输入框会移除换行，与偏好设置无关。
    expect(token).toHaveValue('draft <&>')
    expect(checkbox).not.toBeChecked()
    expect(updateExecutionArchiveSettings).not.toHaveBeenCalled()
    expect(getExecutionArchiveSettings).toHaveBeenCalledTimes(1)
    act(() => setLanguagePreference('zh'))
    expect(screen.getByRole('combobox', { name: '字体大小' })).toBe(select)
    expect(select).toHaveValue('small')
  })
})
