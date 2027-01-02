/** Render real browser, dialogs and transfer logic; mock only API calls.
 * 渲染真实浏览器、弹窗和传输逻辑，仅模拟 API 调用。 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { webcrypto } from 'node:crypto'
import ProjectFsBrowser from './ProjectFsBrowser'
import ProjectStoragePanel from './ProjectStoragePanel'
import { validFsPath } from '@/api/project-fs'
import { i18n } from '@/i18n'

const api = vi.hoisted(() => ({
  fsSettings: vi.fn(), fsList: vi.fn(), fsMkdir: vi.fn(), fsMove: vi.fn(), fsRemove: vi.fn(),
  fsOpen: vi.fn(), fsRead: vi.fn(), fsAbort: vi.fn(),
  fsBeginWrite: vi.fn(), fsPrepareUpload: vi.fn(), fsCommitWrite: vi.fn(),
  fsAbortWrite: vi.fn(), fsReadWriteBase: vi.fn(), fsRenewWrite: vi.fn(), fsWriteStatus: vi.fn(),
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
function selectFile(label = 'Local file') {
  fireEvent.change(screen.getByLabelText(label), { target: { files: [new File(['x\r\n'], 'new.txt')] } })
}

describe('ProjectFsBrowser', () => {
  beforeEach(async () => {
    vi.resetAllMocks()
    await i18n.changeLanguage('en')
    api.fsSettings.mockResolvedValue(settings)
    api.fsList.mockResolvedValue({ entries: [folder, file], next_name: '' })
    api.fsOpen.mockResolvedValue({ handle_id: 's', offset: 0, entry: file })
    api.fsAbort.mockResolvedValue({ success: true })
    api.fsBeginWrite.mockResolvedValue({ state: 1, entry: file })
    api.fsPrepareUpload.mockResolvedValue({ ticket: { url: 'https://store.example/object', headers: {}, expires_in_secs: 120 } })
    api.fsCommitWrite.mockResolvedValue(file)
    api.fsAbortWrite.mockResolvedValue({ state: 5 })
    api.fsReadWriteBase.mockResolvedValue(new Uint8Array([0, 255, 13, 10]).buffer)
    api.fsWriteStatus.mockResolvedValue({ state: 2, entry: file })
    vi.stubGlobal('crypto', webcrypto)
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: true }))
    grants.listProjectFiles.mockResolvedValue({ files: [] })
  })
  afterEach(async () => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); await i18n.changeLanguage('en') })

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

  it('keeps unconfirmed commit visible and retries only the same write ID', async () => {
    const reads = vi.spyOn(FileReader.prototype, 'readAsArrayBuffer')
    const hashes = vi.spyOn(crypto.subtle, 'digest')
    for (const id of ['allocation-74', 'allocation-237']) console.log('UT_ALLOCATION ' + JSON.stringify({
      id, status: 'not_applicable', source: 'web-admin/src/features/projects/ProjectFsBrowser.tsx:imports',
      reason: 'Only named API imports change; imports contain no capacity calculation. The imported control serialization and frozen Blob buffer are measured in transfer tests.',
    }))
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout')).mockResolvedValue(file)
    renderBrowser()
    fireEvent.click(await screen.findByRole('button', { name: 'Append' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Retry save' }))
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Retry save' })).toBeNull())
    const id = api.fsBeginWrite.mock.calls[0][1]
    expect(api.fsBeginWrite.mock.calls).toEqual([['p', id, '/data', 'append', 2]])
    expect(api.fsReadWriteBase).toHaveBeenCalledTimes(1)
    expect(api.fsCommitWrite.mock.calls).toEqual([['p', id], ['p', id]])
    expect(api.fsPrepareUpload.mock.calls[0][2]).toEqual(api.fsPrepareUpload.mock.calls[1][2])
    expect(api.fsAbortWrite).not.toHaveBeenCalled()
    // Retry retains the frozen objects, without repeating assembly or hashing.
    // 重试保留已冻结对象，不重复拼接或哈希计算。
    const uploads = vi.mocked(fetch).mock.calls
    expect(uploads).toHaveLength(2)
    expect(uploads[0][1]?.body).toBe(uploads[1][1]?.body)
    expect(api.fsPrepareUpload.mock.calls[0][2]).toBe(api.fsPrepareUpload.mock.calls[1][2])
    expect(reads).toHaveBeenCalledTimes(1)
    expect(hashes).toHaveBeenCalledTimes(1)
    for (const id of ['allocation-76', 'allocation-239', 'allocation-256']) console.log('UT_ALLOCATION ' + JSON.stringify({
      id, status: 'not_applicable',
      source: 'web-admin/src/api/project-fs-transfer.ts:finishUpload retry closure; ProjectFsBrowser.tsx:resolvePending',
      reason: 'resolvePending invokes the saved closure, which captures existing Blob/spec references; it has no capacity expression. The real retry uses the identical PUT Blob and spec, with one FileReader read and one digest, asserted above.',
    }))
  })

  it('aborts unfinished uploads on unmount without requesting close', async () => {
    console.log('\nUT_ALLOCATION ' + JSON.stringify({
      id: 'allocation-259', status: 'not_applicable',
      source: 'web-admin/src/features/projects/ProjectFsBrowser.tsx:ProjectFsDialog props; ProjectFsDialog.tsx',
      reason: 'Only the closing/committing Boolean name changes in the callback guard. The fixed mode array and dialog controls are unchanged; no capacity source changes.',
    }))
    for (const id of ['allocation-75', 'allocation-238']) console.log('UT_ALLOCATION ' + JSON.stringify({
      id, status: 'not_applicable', source: 'web-admin/src/features/projects/ProjectFsBrowser.tsx:useEffect cleanup; src/api/project-fs.ts:fsAbortWrite',
      reason: 'Changes one cleanup RPC from transient handle to durable write ID; the nearby Map/page flattening is unchanged and no collection sizing expression changes.',
    }))
    let opened!: (value: unknown) => void
    api.fsBeginWrite.mockReturnValue(new Promise(resolve => { opened = resolve }))
    const rendered = renderBrowser()
    await screen.findByText('data')
    fireEvent.click(await screen.findByRole('button', { name: 'Upload file' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    await waitFor(() => expect(api.fsBeginWrite).toHaveBeenCalledWith('p', expect.any(String), '/new.txt', 'create', undefined))
    const id = api.fsBeginWrite.mock.calls[0][1]
    rendered.unmount()
    await act(async () => { opened({ state: 1, entry: file }) })
    await waitFor(() => expect(api.fsAbortWrite).toHaveBeenCalledWith('p', id))
    expect(api.fsPrepareUpload).not.toHaveBeenCalled()
    expect(api.fsCommitWrite).not.toHaveBeenCalled()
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
    console.log('\nUT_ALLOCATION ' + JSON.stringify({
      id: 'allocation-257', status: 'not_applicable',
      source: 'web-admin/src/features/projects/ProjectFsBrowser.tsx:CardHeader; projects-en.json:filesystem_write_contract',
      reason: 'Only a fixed translation key changes; the surrounding path split and numeric formatting are unchanged, with no collection capacity calculation.',
    }))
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
    expect(screen.getByText('Independent storage rooted at /. Objects are not imported. MCP and Wasm share this filesystem. Browser uploads are saved only after commit is verified; MCP and Wasm publish on explicit close.').textContent)
      .toBe('Independent storage rooted at /. Objects are not imported. MCP and Wasm share this filesystem. Browser uploads are saved only after commit is verified; MCP and Wasm publish on explicit close.')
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

  it.each([
    {
      language: 'en', upload: 'Upload file', local: 'Local file', confirm: 'Confirm',
      retry: 'Retry save', cancel: 'Cancel write',
      description: 'Content is saved only after commit is verified. Append includes the existing file in the size limit.',
      error: 'Save was not confirmed. Retry the same write; do not start another upload or append.',
      pending: (id: string) => `Unconfirmed write: ${id}. Cancelling does not undo content already published.`,
      cancelled: 'Write cancelled. Any content already published remains saved; refresh before another append.',
    },
    {
      language: 'zh', upload: '上传文件', local: '本地文件', confirm: '确认',
      retry: '重试保存', cancel: '取消写入',
      description: '仅在提交校验通过后保存内容。追加模式的大小限制包含原始文件。',
      error: '保存尚未确认。请重试同一写入，不要重新上传或追加。',
      pending: (id: string) => `未确认的写入：${id}。取消不会撤销已发布的内容。`,
      cancelled: '写入已取消，已发布的内容仍会保留。再次追加前请先刷新。',
    },
  ])('shows verified commit and cancellation guidance in $language', async text => {
    console.log('\nUT_ALLOCATION ' + JSON.stringify({
      id: 'allocation-258', status: 'not_applicable',
      source: 'web-admin/src/features/projects/ProjectFsBrowser.tsx:pending controls; useTranslation',
      reason: 'The hunk renders a fixed number of buttons and interpolates one bounded write ID. It changes no collection capacity source; listing and entry mapping are unchanged.',
    }))
    await i18n.changeLanguage(text.language)
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout'))
    renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: text.upload })).not.toBeDisabled())
    fireEvent.click(await screen.findByRole('button', { name: text.upload }))
    expect(screen.getByText(text.description).textContent).toBe(text.description)
    selectFile(text.local)
    fireEvent.click(screen.getByRole('button', { name: text.confirm }))
    const retry = await screen.findByRole('button', { name: text.retry })
    expect(retry.textContent).toBe(text.retry)
    expect(screen.getByRole('alert').textContent).toBe(text.error)
    const id = api.fsBeginWrite.mock.calls[0][1]
    expect(screen.getByText(text.pending(id)).textContent).toBe(text.pending(id))
    expect(screen.getByRole('button', { name: text.upload })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: text.cancel }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBe(text.cancelled))
    expect(api.fsAbortWrite.mock.calls).toEqual([['p', id]])
    expect(api.fsCommitWrite).toHaveBeenCalledTimes(1)
    expect(screen.queryByRole('button', { name: text.retry })).toBeNull()
    expect(screen.getByRole('button', { name: text.upload })).not.toBeDisabled()
  })

  it('keeps the same pending write when cancellation fails and permits cleanup retry', async () => {
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout'))
    api.fsAbortWrite.mockRejectedValueOnce(new Error('cleanup unavailable')).mockResolvedValue({ state: 5 })
    renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: 'Upload file' })).not.toBeDisabled())
    fireEvent.click(await screen.findByRole('button', { name: 'Upload file' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel write' }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBe('cleanup unavailable'))
    expect(screen.getByRole('button', { name: 'Upload file' })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel write' }))
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Cancel write' })).toBeNull())
    const id = api.fsBeginWrite.mock.calls[0][1]
    expect(api.fsAbortWrite.mock.calls).toEqual([['p', id], ['p', id]])
    expect(api.fsBeginWrite).toHaveBeenCalledTimes(1)
    expect(api.fsCommitWrite).toHaveBeenCalledTimes(1)
  })

  it.each([
    {
      language: 'en', append: 'Append', local: 'Local file', confirm: 'Confirm', retry: 'Retry save',
      cancel: 'Cancel write', upload: 'Upload file', refresh: 'Refresh files',
      acknowledge: 'Acknowledge unknown result and refresh',
      missing: 'Write session is no longer available. The save result is unknown. Acknowledge to stop tracking this write and refresh; inspect the file before uploading or appending again.',
      dismissed: 'Stopped tracking this write locally. The save result is still unknown; inspect the file before uploading or appending again.',
    },
    {
      language: 'zh', append: '追加', local: '本地文件', confirm: '确认', retry: '重试保存',
      cancel: '取消写入', upload: '上传文件', refresh: '刷新文件',
      acknowledge: '确认结果未知并刷新',
      missing: '写会话已不可查询，保存结果未知。确认后将停止在本地跟踪此写入并刷新；再次上传或追加前，请先检查文件。',
      dismissed: '已停止在本地跟踪此写入，保存结果仍然未知；再次上传或追加前，请先检查文件。',
    },
  ])('requires acknowledgement to leave a missing append session in $language', async text => {
    await i18n.changeLanguage(text.language)
    const reads = vi.spyOn(FileReader.prototype, 'readAsArrayBuffer')
    const hashes = vi.spyOn(crypto.subtle, 'digest')
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout'))
    const rendered = renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: text.append })).not.toBeDisabled())
    fireEvent.click(screen.getByRole('button', { name: text.append }))
    selectFile(text.local)
    fireEvent.click(screen.getByRole('button', { name: text.confirm }))
    const retry = await screen.findByRole('button', { name: text.retry })
    api.fsWriteStatus.mockRejectedValue({ status: 404, message: 'not found' })
    api.fsAbortWrite.mockRejectedValue({ status: 404, message: 'not found' })
    fireEvent.click(retry)
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBe(text.missing))
    expect(screen.getByRole('button', { name: text.upload })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: text.cancel }))
    await waitFor(() => expect(screen.getByRole('button', { name: text.acknowledge })).not.toBeDisabled())
    expect(screen.getByRole('alert').textContent).toBe(text.missing)
    expect(screen.getByRole('button', { name: text.refresh })).toBeDisabled()
    const listed = api.fsList.mock.calls.length
    fireEvent.click(screen.getByRole('button', { name: text.acknowledge }))
    await waitFor(() => expect(api.fsList).toHaveBeenCalledTimes(listed + 1))
    expect(screen.queryByRole('button', { name: text.retry })).toBeNull()
    expect(screen.getByRole('alert').textContent).toBe(text.dismissed)
    expect(screen.getByRole('button', { name: text.upload })).not.toBeDisabled()
    const id = api.fsBeginWrite.mock.calls[0][1]
    expect(api.fsBeginWrite.mock.calls).toEqual([['p', id, '/data', 'append', 2]])
    expect(api.fsReadWriteBase).toHaveBeenCalledTimes(1)
    expect(api.fsPrepareUpload).toHaveBeenCalledTimes(1)
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(api.fsCommitWrite).toHaveBeenCalledTimes(1)
    expect(reads).toHaveBeenCalledTimes(1)
    expect(hashes).toHaveBeenCalledTimes(1)
    // Dismissal releases the local retry closure, including unmount cleanup.
    // 确认退出释放本地重试闭包，也不再触发卸载清理。
    rendered.unmount()
    expect(api.fsAbortWrite.mock.calls).toEqual([['p', id]])
  })

  it('offers acknowledgement when abort alone reports the session missing', async () => {
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout'))
    api.fsAbortWrite.mockRejectedValueOnce({ status: 404, message: 'not found' })
    renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: 'Append' })).not.toBeDisabled())
    fireEvent.click(screen.getByRole('button', { name: 'Append' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel write' }))
    expect(await screen.findByRole('button', { name: 'Acknowledge unknown result and refresh' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Upload file' })).toBeDisabled()
    expect(api.fsCommitWrite).toHaveBeenCalledTimes(1)
  })

  it.each([401, 403, 500])('does not offer missing-session dismissal for abort status %s', async status => {
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout'))
    api.fsAbortWrite.mockRejectedValueOnce({ status, message: 'request rejected' })
    renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: 'Append' })).not.toBeDisabled())
    fireEvent.click(screen.getByRole('button', { name: 'Append' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Cancel write' }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBe('request rejected'))
    expect(screen.queryByRole('button', { name: 'Acknowledge unknown result and refresh' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Retry save' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Upload file' })).toBeDisabled()
  })

  it('retains same-ID recovery if a missing session becomes queryable again', async () => {
    api.fsCommitWrite.mockRejectedValueOnce({ status: 404, message: 'not found' })
    renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: 'Append' })).not.toBeDisabled())
    fireEvent.click(screen.getByRole('button', { name: 'Append' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    await screen.findByRole('button', { name: 'Acknowledge unknown result and refresh' })
    api.fsWriteStatus.mockResolvedValue({ state: 3, entry: file })
    fireEvent.click(screen.getByRole('button', { name: 'Retry save' }))
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Retry save' })).toBeNull())
    expect(api.fsBeginWrite).toHaveBeenCalledTimes(1)
    expect(api.fsReadWriteBase).toHaveBeenCalledTimes(1)
    expect(api.fsPrepareUpload).toHaveBeenCalledTimes(1)
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(api.fsCommitWrite).toHaveBeenCalledTimes(1)
    expect(api.fsAbortWrite).not.toHaveBeenCalled()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it.each([
    { language: 'en', upload: 'Upload file', local: 'Local file', confirm: 'Confirm', retry: 'Retry save', cancel: 'Cancel transfer' },
    { language: 'zh', upload: '上传文件', local: '本地文件', confirm: '确认', retry: '重试保存', cancel: '取消传输' },
  ])('cancels a mounted retry before PUT returns in $language', async text => {
    await i18n.changeLanguage(text.language)
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout'))
    renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: text.upload })).toBeEnabled())
    fireEvent.click(screen.getByRole('button', { name: text.upload }))
    selectFile(text.local)
    fireEvent.click(screen.getByRole('button', { name: text.confirm }))
    const retry = await screen.findByRole('button', { name: text.retry })
    let finish!: (response: Response) => void
    vi.mocked(fetch).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    fireEvent.click(retry)
    await waitFor(() => expect(fetch).toHaveBeenCalledTimes(2))
    const signal = vi.mocked(fetch).mock.calls[1][1]!.signal!
    const cancel = screen.getByRole('button', { name: text.cancel })
    expect(cancel.textContent).toBe(text.cancel)
    fireEvent.click(cancel)
    expect(signal.aborted).toBe(true)
    await act(async () => { finish(new Response(null, { status: 200 })) })
    await waitFor(() => expect(screen.getByRole('button', { name: text.retry })).toBeEnabled())
    const id = api.fsBeginWrite.mock.calls[0][1]
    expect(api.fsAbortWrite.mock.calls).toEqual([['p', id]])
    expect(api.fsCommitWrite.mock.calls).toEqual([['p', id]])
    expect(api.fsBeginWrite).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('button', { name: text.upload })).toBeDisabled()
  })

  it('cancels an in-flight retry on unmount before it can commit again', async () => {
    api.fsCommitWrite.mockRejectedValueOnce(new Error('timeout'))
    const rendered = renderBrowser()
    await waitFor(() => expect(screen.getByRole('button', { name: 'Upload file' })).not.toBeDisabled())
    fireEvent.click(await screen.findByRole('button', { name: 'Upload file' }))
    selectFile()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }))
    const retry = await screen.findByRole('button', { name: 'Retry save' })
    let finish!: (response: Response) => void
    vi.mocked(fetch).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    fireEvent.click(retry)
    await waitFor(() => expect(fetch).toHaveBeenCalledTimes(2))
    const signal = vi.mocked(fetch).mock.calls[1][1]!.signal!
    expect(signal.aborted).toBe(false)
    rendered.unmount()
    expect(signal.aborted).toBe(true)
    await act(async () => { finish(new Response(null, { status: 200 })) })
    const id = api.fsBeginWrite.mock.calls[0][1]
    expect(api.fsAbortWrite).toHaveBeenCalledWith('p', id)
    expect(api.fsBeginWrite).toHaveBeenCalledTimes(1)
    expect(api.fsCommitWrite).toHaveBeenCalledTimes(1)
  })
})
