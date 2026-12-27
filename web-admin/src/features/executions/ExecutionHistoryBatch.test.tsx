import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, useNavigate } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'
import ExecutionHistoryPage from './ExecutionHistoryPage'

const api = vi.hoisted(() => ({ list: vi.fn(), batch: vi.fn(), single: vi.fn() }))
vi.mock('@/api/instanceExecution', () => ({ listExecutionHistory: api.list }))
vi.mock('@/api/control', () => ({ deleteExecutionHistoryBatch: api.batch, deleteExecutionHistory: api.single }))
const rows = [
  { execution_id: 'done', status: 'completed', task_id: 'task<&>' },
  { execution_id: 'failed', status: 'failed', task_id: 'task-2' },
  { execution_id: 'live', status: 'running', task_id: 'task-3' },
]

function Navigation() {
  const navigate = useNavigate()
  return <button onClick={() => navigate('/executions?status=failed')}>External navigation</button>
}
function page() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(<QueryClientProvider client={client}><MemoryRouter initialEntries={['/executions']}>
    <Navigation /><ExecutionHistoryPage />
  </MemoryRouter></QueryClientProvider>)
}
async function selectAll() {
  const input = await screen.findByRole('checkbox', { name: 'Select all eligible records on this page' })
  fireEvent.click(input)
}
async function confirmBatch() {
  fireEvent.click(screen.getByRole('button', { name: 'Delete selected (2)' }))
  const dialog = screen.getByRole('dialog')
  fireEvent.click(within(dialog).getByRole('button', { name: 'Delete 2 records' }))
}

// Exercise real components and hook; only the network boundary is replaced.
// 使用真实组件及 hook，仅替换网络边界。
describe('Execution history batch deletion', () => {
  beforeEach(() => {
    setLanguagePreference('en')
    api.list.mockReset().mockResolvedValue({ success: true, executions: rows, next_page_token: 'next' })
    api.batch.mockReset().mockResolvedValue({ success: true, results: rows.slice(0, 2).map(row => ({ execution_id: row.execution_id, success: true })) })
    api.single.mockReset()
  })
  afterEach(() => { cleanup(); setLanguagePreference('en') })

  it('selects only terminal rows and exposes a mixed header without navigating', async () => {
    page()
    fireEvent.click(await screen.findByRole('checkbox', { name: 'Select execution done' }))
    const header = screen.getByRole('checkbox', { name: 'Select all eligible records on this page' }) as HTMLInputElement
    expect(header.indeterminate).toBe(true)
    expect((screen.getByRole('checkbox', { name: 'Select execution live' }) as HTMLInputElement).disabled).toBe(true)
    expect(screen.getByRole('button', { name: 'Delete selected (1)' }).textContent).toBe('Delete selected (1)')
    fireEvent.click(header)
    expect(header.checked).toBe(true)
    expect(screen.getByRole('button', { name: 'Delete selected (2)' }).textContent).toBe('Delete selected (2)')
    fireEvent.click(screen.getByRole('button', { name: 'Clear selection' }))
    expect(header.checked).toBe(false)
    expect(api.batch).not.toHaveBeenCalled()
  })

  it('confirms the exact targets with cancel focus and preserves them when cancelled', async () => {
    page(); await selectAll()
    fireEvent.click(screen.getByRole('button', { name: 'Delete selected (2)' }))
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText('task<&>').textContent).toBe('task<&>')
    expect(within(dialog).getByText('Tasks, instances, and files in ProjectFS are not deleted.').textContent)
      .toBe('Tasks, instances, and files in ProjectFS are not deleted.')
    expect(document.activeElement).toBe(within(dialog).getByRole('button', { name: 'Cancel' }))
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    expect(api.batch).not.toHaveBeenCalled()
    expect(screen.getByRole('button', { name: 'Delete selected (2)' })).toBeTruthy()
  })

  it('keeps only failures selected and retries only their identifiers', async () => {
    api.batch.mockResolvedValueOnce({ success: false, results: [
      { execution_id: 'failed', success: false, message: 'storage <&> offline\n' },
      { execution_id: 'done', success: true },
    ] })
    page(); await selectAll(); await confirmBatch()
    await screen.findByText('1 deleted, 1 failed')
    expect(api.batch).toHaveBeenNthCalledWith(1, ['done', 'failed'])
    expect(screen.queryByRole('link', { name: 'done' })).toBeNull()
    const result = screen.getByRole('region', { name: 'Deletion result' })
    expect(within(result).getByText((_, node) => node?.tagName === 'P' && node.textContent === 'storage <&> offline\n').textContent).toBe('storage <&> offline\n')
    await waitFor(() => expect((screen.getByRole('button', { name: 'Retry failed (1)' }) as HTMLButtonElement).disabled).toBe(false))
    fireEvent.click(screen.getByRole('button', { name: 'Retry failed (1)' }))
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete 1 records' }))
    await waitFor(() => expect(api.batch).toHaveBeenNthCalledWith(2, ['failed']))
    await screen.findByText('1 deleted, 0 failed')
  })

  it('marks network failure as unknown and does not invent successful deletions', async () => {
    api.batch.mockRejectedValueOnce(new Error('connection lost'))
    page(); await selectAll(); await confirmBatch()
    await screen.findByText('Deletion outcome unknown. The request did not return a complete result.')
    expect(screen.getByRole('link', { name: 'done' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Delete selected (2)' })).toBeTruthy()
    expect(api.batch).toHaveBeenCalledTimes(1)
  })

  it('prevents duplicate submission and scope changes while deletion is pending', async () => {
    let resolve!: (value: unknown) => void
    api.batch.mockReturnValueOnce(new Promise(r => { resolve = r }))
    page(); await selectAll(); await confirmBatch()
    const pending = screen.getByRole('button', { name: 'Deleting 2 records...' })
    fireEvent.click(pending)
    expect(api.batch).toHaveBeenCalledTimes(1)
    expect((pending as HTMLButtonElement).disabled).toBe(true)
    expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true)
    await act(async () => resolve({ success: true, results: [{ execution_id: 'done', success: true }, { execution_id: 'failed', success: true }] }))
    await screen.findByText('2 deleted, 0 failed')
  })

  it.each(['Next', 'Apply', 'Clear', 'External navigation', 'page size'])('clears selection when changing scope through %s', async action => {
    page(); await selectAll()
    if (action === 'page size') fireEvent.change(screen.getByRole('combobox', { name: 'Page size' }), { target: { value: '50' } })
    else {
      if (action === 'Apply') fireEvent.change(screen.getByPlaceholderText('Filter by status'), { target: { value: 'failed' } })
      fireEvent.click(screen.getByRole('button', { name: action }))
    }
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Delete selected (2)' })).toBeNull())
    expect(api.batch).not.toHaveBeenCalled()
  })

  it('retains pagination after all rows on a later page have been deleted', async () => {
    api.list.mockResolvedValue({ success: true, executions: rows.slice(0, 2), next_page_token: 'next' })
    page()
    await screen.findByRole('link', { name: 'done' })
    fireEvent.click(screen.getByRole('button', { name: 'Next' }))
    await waitFor(() => expect(api.list).toHaveBeenCalledTimes(2))
    await selectAll(); await confirmBatch()
    await screen.findByText('2 deleted, 0 failed')
    await waitFor(() => expect((screen.getByRole('button', { name: 'Previous' }) as HTMLButtonElement).disabled).toBe(false))
  })

  it('switches language without losing the current selection or user identifiers', async () => {
    page(); await selectAll()
    act(() => setLanguagePreference('zh'))
    expect(screen.getByRole('button', { name: '删除所选 (2)' }).textContent).toBe('删除所选 (2)')
    expect(screen.getByRole('link', { name: 'task<&>' }).textContent).toBe('task<&>')
    expect(api.list).toHaveBeenCalledTimes(1)
  })
})
