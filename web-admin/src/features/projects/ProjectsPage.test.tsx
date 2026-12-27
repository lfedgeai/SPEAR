/** Verify real Project UI with network-only mocks / 仅模拟网络，验证真实 Project UI */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import ProjectsPage from './ProjectsPage'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'

const api = vi.hoisted(() => ({
  listProjects: vi.fn(), listProjectCatalog: vi.fn(), createProject: vi.fn(),
  updateProject: vi.fn(), deleteProject: vi.fn(), listTasks: vi.fn(),
  listProjectFiles: vi.fn(), removeProjectFile: vi.fn(),
}))
vi.mock('@/api/projects', () => api)
vi.mock('@/api/tasks', async importOriginal => ({
  ...await importOriginal<typeof import('@/api/tasks')>(), listTasks: api.listTasks,
}))
vi.mock('@/api/mcp', () => ({ listMcpServers: async () => ({ success: true, servers: [] }) }))

function renderPage(url = '/projects') {
  return render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <MemoryRouter initialEntries={[url]}><ProjectsPage /></MemoryRouter>
  </QueryClientProvider>)
}

const project = (id: string, name: string, parent = '') => ({
  project_id: id, name, parent_project_id: parent, description: 'demo', created_at_ms: 1, updated_at_ms: 1,
})
const catalog = [project('p-1', 'Alpha'), project('p-2', 'Beta', 'p-1'), project('p-3', 'Gamma', 'p-2')]

describe('ProjectsPage', () => {
  beforeEach(() => {
    vi.resetAllMocks()
    setLanguagePreference('en')
    // New storage panel uses its real HTTP adapter / 新存储面板使用真实 HTTP 适配器。
    vi.stubGlobal('fetch', vi.fn(async (url: string) => ({
      ok: true, json: async () => url.endsWith('/settings')
        ? { agent_writable: false, max_write_buffer_bytes: 16, max_transfer_bytes: 65536, close_timeout_secs: 120 }
        : { entries: [], next_name: '' },
    })))
    api.listProjectFiles.mockResolvedValue({ files: [] })
    api.listProjects.mockResolvedValue({ projects: catalog, total_count: 3, max_depth: 3 })
    api.listProjectCatalog.mockResolvedValue({ projects: catalog, max_depth: 3 })
    api.listTasks.mockImplementation(async ({ project_id }) => ({
      tasks: [{ task_id: `task-${project_id}`, project_id, name: `Task ${project_id}`, registered_at: 0 }],
      total_count: 1,
    }))
    api.createProject.mockResolvedValue({ project_id: 'p-2' })
    api.updateProject.mockResolvedValue({ project_id: 'p-1' })
  })
  afterEach(() => { cleanup(); vi.unstubAllGlobals(); setLanguagePreference('en') })

  it('creates and edits metadata through explicit requests', async () => {
    renderPage()
    await screen.findByRole('button', { name: 'Alpha' })
    // Both creation entrypoints share the same dialog; exercise the toolbar here.
    // 两个创建入口共用弹窗，此处保留对顶栏入口的验证。
    fireEvent.click(screen.getAllByRole('button', { name: 'Create project' })[0])
    expect((screen.getByRole('button', { name: 'Save project' }) as HTMLButtonElement).disabled).toBe(true)
    fireEvent.change(screen.getByLabelText('Project name'), { target: { value: 'Beta' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save project' }))
    await waitFor(() => expect(api.createProject).toHaveBeenCalledWith({ name: 'Beta', description: '', parent_project_id: '' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    fireEvent.click(screen.getByRole('button', { name: 'Alpha' }))
    fireEvent.click(screen.getByRole('button', { name: 'Edit Alpha' }))
    fireEvent.change(screen.getByLabelText('Project description'), { target: { value: 'updated' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save project' }))
    await waitFor(() => expect(api.updateProject).toHaveBeenCalledWith('p-1', { name: 'Alpha', description: 'updated' }))
  })

  it('keeps the confirmation open when deletion is blocked', async () => {
    api.deleteProject.mockRejectedValue({ message: 'Project still contains tasks' })
    renderPage('/projects?project_id=p-1')
    fireEvent.click(await screen.findByRole('button', { name: 'Delete Alpha' }))
    expect(api.deleteProject).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm delete' }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).toBe('Project still contains tasks'))
    expect(api.deleteProject).toHaveBeenCalledWith('p-1')
    expect(screen.getByRole('dialog')).toBeTruthy()
  })

  it('shows directory navigation on the left and only the selected project tasks on the right', async () => {
    renderPage()
    const tree = await screen.findByRole('navigation', { name: 'Project directory' })
    expect(api.listTasks).not.toHaveBeenCalled()
    fireEvent.click(within(tree).getByRole('button', { name: 'Beta' }))
    const content = screen.getByRole('region', { name: 'Selected project' })
    expect(await within(content).findByText('Task p-2')).toBeTruthy()
    expect(within(content).getByRole('heading', { name: 'Alpha / Beta' })).toBeTruthy()
    expect(screen.queryByLabelText('Filter by project')).toBeNull()
    // Assert list pagination and summary scope independently.
    // 独立验证列表分页与概况范围。
    expect(api.listTasks.mock.calls.filter(([params]) => params.limit === 20).at(-1)?.[0]).toEqual(expect.objectContaining({ project_id: 'p-2', offset: 0 }))
    expect(api.listTasks).toHaveBeenCalledWith({ project_id: 'p-2', limit: 1 })
    fireEvent.change(screen.getByPlaceholderText('Search task/name/endpoint'), { target: { value: 'search' } })
    fireEvent.click(within(tree).getByRole('button', { name: 'Gamma' }))
    expect(await within(content).findByText('Task p-3')).toBeTruthy()
    expect(within(content).queryByText('Task p-2')).toBeNull()
    expect(api.listTasks.mock.calls.filter(([params]) => params.limit === 20).at(-1)?.[0]).toEqual(expect.objectContaining({ project_id: 'p-3', q: '', offset: 0 }))
    expect(api.listTasks).toHaveBeenCalledWith({ project_id: 'p-3', limit: 1 })
    expect((screen.getByRole('button', { name: 'Create subproject' }) as HTMLButtonElement).disabled).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: 'Collapse Alpha' }))
    expect(within(tree).queryByRole('button', { name: 'Beta' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Expand Alpha' }))
    expect(within(tree).getByRole('button', { name: 'Beta' })).toBeTruthy()
  })

  it('creates a child under the selected project and defaults task creation to that project', async () => {
    renderPage('/projects?project_id=p-2')
    fireEvent.click(await screen.findByRole('button', { name: 'Create subproject' }))
    expect(screen.getByText('Parent: Beta')).toBeTruthy()
    fireEvent.change(screen.getByLabelText('Project name'), { target: { value: 'new child' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save project' }))
    await waitFor(() => expect(api.createProject).toHaveBeenCalledWith({
      name: 'new child', description: '', parent_project_id: 'p-2',
    }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    fireEvent.click(screen.getByTestId('tasks-open-create'))
    fireEvent.click(screen.getByTestId('task-template-wasm'))
    expect((await screen.findByLabelText('Project') as HTMLSelectElement).value).toBe('p-2')
  })

  it('selects the parent after successful leaf deletion', async () => {
    api.deleteProject.mockResolvedValue({ success: true })
    renderPage('/projects?project_id=p-3')
    fireEvent.click(await screen.findByRole('button', { name: 'Delete Gamma' }))
    api.listProjectCatalog.mockResolvedValue({ projects: catalog.slice(0, 2), max_depth: 3 })
    fireEvent.click(screen.getByRole('button', { name: 'Confirm delete' }))
    expect(await screen.findByRole('heading', { name: 'Alpha / Beta' })).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(api.deleteProject).toHaveBeenCalledWith('p-3')
  })

  it('does not fall back to all tasks for a missing project or a failed catalog', async () => {
    renderPage('/projects?project_id=missing')
    expect(await screen.findByRole('heading', { name: 'Project not found' })).toBeTruthy()
    expect(api.listTasks).not.toHaveBeenCalled()
    cleanup()
    api.listProjectCatalog.mockRejectedValue(new Error('Offline'))
    renderPage()
    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toBe('Offline Retry')
    expect(api.listTasks).not.toHaveBeenCalled()
  })

  it('guides selection in both languages without fetching project resources', async () => {
    renderPage()
    expect(await screen.findByRole('heading', { name: 'Select a project' })).toBeTruthy()
    const region = screen.getByRole('region', { name: 'Selected project' })
    expect(within(region).getByText('Choose a project from the directory on the left to view tasks, files, and storage settings.')).toBeTruthy()
    expect(within(region).getByText('Choose a project from the directory above to view tasks, files, and storage settings.')).toBeTruthy()
    expect(api.listTasks).not.toHaveBeenCalled()
    expect(api.listProjectFiles).not.toHaveBeenCalled()
    expect(fetch).not.toHaveBeenCalled()
    act(() => setLanguagePreference('zh'))
    expect(within(region).getByRole('heading').textContent).toBe('选择一个项目')
    expect(within(region).getByText('从左侧项目目录中选择一个项目，即可查看任务、管理文件与存储设置。')).toBeTruthy()
    expect(within(region).getByRole('button', { name: '创建项目' })).toBeTruthy()
    expect(api.listProjectCatalog).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByRole('button', { name: 'Beta' }))
    expect(await within(region).findByText('Task p-2')).toBeTruthy()
    expect(within(region).queryByRole('heading', { name: '选择一个项目' })).toBeNull()
    expect(api.listTasks).toHaveBeenLastCalledWith(expect.objectContaining({ project_id: 'p-2' }))
  })

  it('creates the first root project from the empty directory guidance', async () => {
    api.listProjectCatalog.mockResolvedValue({ projects: [], max_depth: 3 })
    renderPage()
    expect(await screen.findByRole('heading', { name: 'Create your first project' })).toBeTruthy()
    expect(screen.queryByRole('heading', { name: 'Select a project' })).toBeNull()
    expect(api.listTasks).not.toHaveBeenCalled()
    expect(fetch).not.toHaveBeenCalled()
    const region = screen.getByRole('region', { name: 'Selected project' })
    fireEvent.click(within(region).getByRole('button', { name: 'Create project' }))
    expect(screen.getByRole('dialog')).toBeTruthy()
    expect(screen.getByText('Parent: Root')).toBeTruthy()
    expect(api.createProject).not.toHaveBeenCalled()
    fireEvent.change(screen.getByLabelText('Project name'), { target: { value: 'First <&> project' } })
    api.listProjectCatalog.mockResolvedValue({ projects: [project('p-2', 'First <&> project')], max_depth: 3 })
    fireEvent.click(screen.getByRole('button', { name: 'Save project' }))
    await waitFor(() => expect(api.createProject).toHaveBeenCalledWith({
      name: 'First <&> project', description: '', parent_project_id: '',
    }))
    expect(await within(region).findByText('Task p-2')).toBeTruthy()
    expect(within(region).getByRole('heading', { name: 'First <&> project' }).textContent).toBe('First <&> project')
  })

  it.each([
    { label: 'populated', projects: catalog },
    { label: 'empty', projects: [] },
  ])('keeps a missing URL distinct from an $label directory', async ({ projects }) => {
    api.listProjectCatalog.mockResolvedValue({ projects, max_depth: 3 })
    renderPage('/projects?project_id=missing')
    expect(await screen.findByRole('heading', { name: 'Project not found' })).toBeTruthy()
    expect(screen.queryByRole('heading', { name: 'Create your first project' })).toBeNull()
    expect(api.listTasks).not.toHaveBeenCalled()
    expect(fetch).not.toHaveBeenCalled()
    const region = screen.getByRole('region', { name: 'Selected project' })
    fireEvent.click(within(region).getByRole('button', { name: 'Create project' }))
    expect(screen.getByText('Parent: Root')).toBeTruthy()
    expect(api.createProject).not.toHaveBeenCalled()
  })

  it('waits for the catalog before deciding whether there are projects', async () => {
    let resolve!: (value: { projects: typeof catalog; max_depth: number }) => void
    api.listProjectCatalog.mockReturnValue(new Promise(done => { resolve = done }))
    renderPage()
    expect(screen.getByText('Loading projects...')).toBeTruthy()
    expect(screen.queryByRole('region', { name: 'Selected project' })).toBeNull()
    expect(api.listTasks).not.toHaveBeenCalled()
    await act(async () => resolve({ projects: catalog, max_depth: 3 }))
    expect(await screen.findByRole('heading', { name: 'Select a project' })).toBeTruthy()
    expect(api.listTasks).not.toHaveBeenCalled()
  })

  it('shows catalog errors with retry instead of empty directory guidance', async () => {
    api.listProjectCatalog.mockRejectedValueOnce(new Error('Catalog unavailable'))
    renderPage()
    expect((await screen.findByRole('alert')).textContent).toBe('Catalog unavailable Retry')
    expect(screen.queryByRole('region', { name: 'Selected project' })).toBeNull()
    expect(api.listTasks).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }))
    expect(await screen.findByRole('heading', { name: 'Select a project' })).toBeTruthy()
    expect(api.listTasks).not.toHaveBeenCalled()
  })
})
