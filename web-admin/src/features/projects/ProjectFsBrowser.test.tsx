/** Render real browser, dialogs and transfer logic; mock only API calls.
 * 渲染真实浏览器、弹窗和传输逻辑，仅模拟 API 调用。 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import ProjectFsBrowser from './ProjectFsBrowser'
import ProjectStoragePanel from './ProjectStoragePanel'
import { validFsPath } from '@/api/project-fs'

const api = vi.hoisted(() => ({
  fsSettings: vi.fn(), fsList: vi.fn(), fsMkdir: vi.fn(), fsMove: vi.fn(), fsRemove: vi.fn(),
  fsOpen: vi.fn(), fsWrite: vi.fn(), fsRead: vi.fn(), fsClose: vi.fn(), fsAbort: vi.fn(),
}))
const grants = vi.hoisted(() => ({ listProjectFiles: vi.fn(), removeProjectFile: vi.fn() }))
vi.mock('@/api/project-fs', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/project-fs')>(), ...api,
}))
vi.mock('@/api/projects', () => grants)
const file = { id: 'n', path: '/data', kind: 2, size: 4, revision: 3, content_revision: 2, content_type: '' }
const folder = { ...file, id: 'd', path: '/docs', kind: 1, size: 0 }
const settings = { agent_writable: false, max_write_buffer_bytes: 16, max_transfer_bytes: 65536, close_timeout_secs: 120 }
function renderBrowser(storage = false) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })
  return render(<QueryClientProvider client={client}><MemoryRouter>
    {storage ? <ProjectStoragePanel projectId="p" /> : <ProjectFsBrowser projectId="p" />}
  </MemoryRouter></QueryClientProvider>)
}
function selectFile() {
  fireEvent.change(screen.getByLabelText('Local file'), { target: { files: [new File(['x\r\n'], 'new.txt')] } })
}

describe('ProjectFsBrowser', () => {
  beforeEach(() => {
    vi.resetAllMocks()
    api.fsSettings.mockResolvedValue(settings)
    api.fsList.mockResolvedValue({ entries: [folder, file], next_name: '' })
    api.fsOpen.mockResolvedValue({ handle_id: 's', offset: 0, entry: file })
    api.fsWrite.mockResolvedValue({ next_offset: 3 })
    api.fsClose.mockResolvedValue(file)
    api.fsAbort.mockResolvedValue({ success: true })
    grants.listProjectFiles.mockResolvedValue({ files: [] })
  })
  afterEach(cleanup)

  it('navigates directories and pagination and confirms metadata mutations', async () => {
    api.fsList.mockImplementation(async (_project, path, cursor) => path === '/docs'
      ? { entries: [], next_name: '' } : { entries: cursor ? [file] : [folder], next_name: cursor ? '' : 'docs' })
    renderBrowser()
    fireEvent.click(await screen.findByRole('button', { name: 'Load more files' }))
    expect(await screen.findByText('data')).toBeTruthy()
    expect(api.fsList).toHaveBeenCalledWith('p', '/', 'docs')
    fireEvent.click(screen.getByRole('button', { name: 'docs' }))
    expect(await screen.findByText('This directory is empty.')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'New folder' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'Filesystem path' }), { target: { value: '/docs/new' } })
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    await waitFor(() => expect(api.fsMkdir).toHaveBeenCalledWith('p', '/docs/new'))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    fireEvent.click(within(screen.getByRole('navigation', { name: 'Filesystem path' })).getByRole('button', { name: '/' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Move /docs' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'Filesystem path' }), { target: { value: '/renamed' } })
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    await waitFor(() => expect(api.fsMove).toHaveBeenCalledWith('p', '/docs', '/renamed'))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    fireEvent.click(screen.getByRole('button', { name: 'Delete /docs' }))
    expect(api.fsRemove).not.toHaveBeenCalled()
    api.fsRemove.mockRejectedValueOnce(new Error('ENOTEMPTY'))
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    expect((await screen.findByRole('alert')).textContent).toBe('ENOTEMPTY')
    expect(screen.getByRole('dialog')).toBeTruthy()
  })

  it('keeps unconfirmed close visible and retries only the same handle', async () => {
    api.fsClose.mockRejectedValueOnce(new Error('timeout')).mockResolvedValue(file)
    renderBrowser()
    fireEvent.click(await screen.findByRole('button', { name: 'Append' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Retry close' }))
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Retry close' })).toBeNull())
    expect(api.fsOpen.mock.calls).toEqual([['p', '/data', 'append', 3]])
    expect(api.fsWrite).toHaveBeenCalledTimes(1)
    expect(api.fsClose.mock.calls).toEqual([['p', 's'], ['p', 's']])
    expect(api.fsAbort).not.toHaveBeenCalled()
  })

  it('aborts unfinished uploads on unmount without requesting close', async () => {
    let opened!: (value: unknown) => void
    api.fsOpen.mockReturnValue(new Promise(resolve => { opened = resolve }))
    const rendered = renderBrowser()
    await screen.findByText('data')
    fireEvent.click(await screen.findByRole('button', { name: 'Upload file' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    await waitFor(() => expect(api.fsOpen).toHaveBeenCalledWith('p', '/new.txt', 'create', undefined))
    rendered.unmount()
    await act(async () => { opened({ handle_id: 's', offset: 0, entry: file }) })
    await waitFor(() => expect(api.fsAbort).toHaveBeenCalledWith('p', 's'))
    expect(api.fsWrite).not.toHaveBeenCalled()
    expect(api.fsClose).not.toHaveBeenCalled()
  })

  it('updates Agent policy explicitly and leaves errors visible', async () => {
    renderBrowser()
    const toggle = await screen.findByRole('checkbox', { name: 'Allow Agent writes' })
    api.fsSettings.mockRejectedValueOnce(new Error('Policy unavailable'))
    fireEvent.click(toggle)
    expect((await screen.findByRole('alert')).textContent).toBe('Policy unavailable')
    expect(api.fsSettings).toHaveBeenCalledWith('p', true)
    expect((toggle as HTMLInputElement).checked).toBe(false)
  })

  it('blocks independent storage until legacy grants are explicitly revoked', async () => {
    grants.listProjectFiles.mockResolvedValue({ files: [{ binding_id: 'b', path: '/files/a', object_key: 'object' }] })
    renderBrowser(true)
    expect(await screen.findByRole('heading', { name: 'Legacy Object grants' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Add file' })).toBeNull()
    expect(api.fsList).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Remove access to /files/a' }))
    grants.removeProjectFile.mockResolvedValue({ success: true })
    grants.listProjectFiles.mockResolvedValue({ files: [] })
    fireEvent.click(screen.getByRole('button', { name: 'Remove access' }))
    expect(await screen.findByRole('heading', { name: 'Project filesystem' })).toBeTruthy()
    expect(screen.getByText('Independent storage rooted at /. Objects are not imported. MCP and Wasm share this filesystem; writes are saved only on explicit close.')).toBeTruthy()
    expect(grants.removeProjectFile).toHaveBeenCalledWith('p', 'b')
    expect(api.fsList).toHaveBeenCalledWith('p', '/', '')
  })

  it('fails closed when legacy grants cannot be checked and supports retry', async () => {
    grants.listProjectFiles.mockRejectedValueOnce(new Error('Offline'))
    renderBrowser(true)
    expect((await screen.findByRole('alert')).textContent).toBe('Offline')
    expect(api.fsList).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Retry file grants' }))
    expect(await screen.findByRole('heading', { name: 'Project filesystem' })).toBeTruthy()
  })

  it('rejects ambiguous and invalid names without silently renaming uploaded files', () => {
    for (const path of ['/', 'relative', '/a//b', '/a/../b', '/a/', '/a b', '/中文', '/.', '/a\0']) {
      expect(validFsPath(path)).toBe(false)
    }
    expect(validFsPath('/docs/Report-1.txt')).toBe(true)
    expect(validFsPath('/' + 'a'.repeat(128))).toBe(true)
    expect(validFsPath('/' + 'a'.repeat(129))).toBe(false)
  })
})
