/** Revoke-only panel, mock network boundaries only / 仅撤权面板，只模拟网络边界。 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import ProjectFilesPanel from './ProjectFilesPanel'

const api = vi.hoisted(() => ({
  listProjectFiles: vi.fn(), removeProjectFile: vi.fn(),
}))
vi.mock('@/api/projects', () => api)
const file = { binding_id: 'b1', path: '/files/input.txt', object_key: 'o1' }

function renderPanel() {
  return render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <MemoryRouter><ProjectFilesPanel projectId="p1" /></MemoryRouter>
  </QueryClientProvider>)
}

describe('ProjectFilesPanel', () => {
  beforeEach(() => {
    vi.resetAllMocks()
    api.listProjectFiles.mockResolvedValue({ files: [] })
    api.removeProjectFile.mockResolvedValue({ success: true })
  })
  afterEach(cleanup)

  it('only exposes existing grants and confirms revocation', async () => {
    api.listProjectFiles.mockResolvedValue({ files: [file] })
    renderPanel()
    await screen.findByText('/files/input.txt')
    expect(screen.queryByRole('button', { name: 'Add file' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Remove access to /files/input.txt' }))
    expect(api.removeProjectFile).not.toHaveBeenCalled()
    expect(screen.getByText("This releases the legacy grant's deletion protection. Other consumers remain protected. The object itself is not deleted.")).toBeTruthy()
    api.listProjectFiles.mockResolvedValue({ files: [] })
    fireEvent.click(screen.getByRole('button', { name: 'Remove access' }))
    await waitFor(() => expect(api.removeProjectFile).toHaveBeenCalledWith('p1', 'b1'))
    await screen.findByText('No legacy grants remain.')
  })

  it('keeps revocation failures visible without changing another project', async () => {
    api.listProjectFiles.mockResolvedValue({ files: [file] })
    api.removeProjectFile.mockRejectedValue(new Error('Revocation unavailable'))
    renderPanel()
    fireEvent.click(await screen.findByRole('button', { name: 'Remove access to /files/input.txt' }))
    fireEvent.click(screen.getByRole('button', { name: 'Remove access' }))
    expect((await screen.findByRole('alert')).textContent).toBe('Revocation unavailable')
    expect(screen.getByRole('dialog')).toBeTruthy()
    expect(api.removeProjectFile.mock.calls).toEqual([['p1', 'b1']])
  })

  it('shows a failed catalog and does not allow configuration from unknown state', async () => {
    api.listProjectFiles.mockRejectedValue(new Error('File configuration unavailable'))
    renderPanel()
    expect((await screen.findByRole('alert')).textContent).toBe('File configuration unavailableRetry files')
    expect(screen.queryByRole('button', { name: 'Add file' })).toBeNull()
    expect(screen.queryByText('No legacy grants remain.')).toBeNull()
    api.listProjectFiles.mockResolvedValue({ files: [] })
    fireEvent.click(screen.getByRole('button', { name: 'Retry files' }))
    await screen.findByText('No legacy grants remain.')
  })
})
