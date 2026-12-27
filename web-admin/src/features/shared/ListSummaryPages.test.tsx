/** Page integrations keep unfiltered counts independent from result pagination.
 * 页面集成保证未筛选总数与结果分页相互独立。 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'
import NodesPage from '@/features/nodes/NodesPage'
import TasksPage from '@/features/tasks/TasksPage'
import ObjectsPage from '@/features/objects/ObjectsPage'
import McpPage from '@/features/mcp/McpPage'
import AiBackendsPage from '@/features/ai-backends/AiBackendsPage'
import AiModelsPage from '@/features/ai-models/AiModelsPage'
import ProjectsPage from '@/features/projects/ProjectsPage'

const api = vi.hoisted(() => ({
  nodes: vi.fn(), tasks: vi.fn(), objects: vi.fn(), mcp: vi.fn(),
  backends: vi.fn(), models: vi.fn(), projects: vi.fn(),
}))
vi.mock('@/api/nodes', async original => ({ ...await original<typeof import('@/api/nodes')>(), listNodes: api.nodes }))
vi.mock('@/api/tasks', async original => ({ ...await original<typeof import('@/api/tasks')>(), listTasks: api.tasks }))
vi.mock('@/api/objects', async original => ({ ...await original<typeof import('@/api/objects')>(), listObjects: api.objects }))
vi.mock('@/api/mcp', async original => ({ ...await original<typeof import('@/api/mcp')>(), listMcpServers: api.mcp }))
vi.mock('@/api/ai-backends', async original => ({ ...await original<typeof import('@/api/ai-backends')>(), listAiBackends: api.backends, listAiModelViews: api.models }))
vi.mock('@/api/projects', async original => ({ ...await original<typeof import('@/api/projects')>(), listProjectCatalog: api.projects }))

beforeEach(() => {
  vi.resetAllMocks()
  setLanguagePreference('en')
  api.nodes.mockImplementation(async ({ limit }) => ({ nodes: [], total_count: limit === 1 ? 73 : 2 }))
  api.tasks.mockImplementation(async ({ limit }) => ({ tasks: [], total_count: limit === 1 ? 73 : 2 }))
  api.objects.mockImplementation(async ({ limit }) => ({ items: [], totalCount: limit === 1 ? 73 : 2 }))
  api.mcp.mockImplementation(async ({ limit } = {}) => ({ success: true, servers: [], total_count: limit === 1 ? 73 : 2 }))
  api.backends.mockImplementation(async ({ limit }) => ({ success: true, backends: [], total_count: limit === 1 ? 73 : 2 }))
  api.models.mockImplementation(async ({ limit }) => ({ success: true, views: [], total_count: limit === 1 ? 81 : 2 }))
  api.projects.mockResolvedValue({ projects: [], max_depth: 3 })
})
afterEach(() => { cleanup(); setLanguagePreference('en') })

function mount(page: React.ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(<QueryClientProvider client={client}><MemoryRouter>{page}</MemoryRouter></QueryClientProvider>)
}

describe('list summary page integration', () => {
  it.each([
    { name: 'nodes', page: <NodesPage />, api: 'nodes', params: { limit: 1 }, count: '73' },
    { name: 'project tasks', page: <TasksPage projectId="p-1" />, api: 'tasks', params: { project_id: 'p-1', limit: 1 }, count: '73' },
    { name: 'objects', page: <ObjectsPage />, api: 'objects', params: { source: 'user_uploaded', limit: 1 }, count: '73' },
    { name: 'MCP', page: <McpPage />, api: 'mcp', params: { limit: 1 }, count: '73' },
    { name: 'backends', page: <AiBackendsPage />, api: 'backends', params: { limit: 1 }, count: '73' },
    { name: 'local models', page: <AiModelsPage hosting="local" />, api: 'models', params: { hosting: 'local', limit: 1 }, count: '81' },
    { name: 'remote models', page: <AiModelsPage hosting="remote" />, api: 'models', params: { hosting: 'remote', limit: 1 }, count: '81' },
  ] as const)('uses a scoped total rather than page length for $name', async row => {
    mount(row.page)
    const summary = screen.getByLabelText('Resource summary')
    await within(summary).findByText(row.count)
    expect(api[row.api]).toHaveBeenCalledWith(row.params)
    expect(within(summary).queryByText('2')).toBeNull()
  })

  it('keeps node total stable during search and refreshes it explicitly', async () => {
    mount(<NodesPage />)
    const summary = screen.getByLabelText('Resource summary')
    await within(summary).findByText('73')
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'worker' } })
    await waitFor(() => expect(api.nodes).toHaveBeenCalledWith(expect.objectContaining({ q: 'worker', limit: 20 })))
    expect(api.nodes.mock.calls.filter(([p]) => p.limit === 1)).toHaveLength(1)
    expect(summary.querySelector('dd')?.textContent).toBe('73')
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    await waitFor(() => expect(api.nodes.mock.calls.filter(([p]) => p.limit === 1)).toHaveLength(2))
  })

  it('does not report a builtin-only MCP fallback as the complete total', async () => {
    api.mcp.mockResolvedValue({ success: true, servers: [], total_count: 1, message: 'External registry unavailable' })
    mount(<McpPage />)
    await screen.findByText('External registry unavailable')
    await waitFor(() => expect(within(screen.getByLabelText('Resource summary')).getByLabelText('Statistics unavailable').textContent).toBe('-'))
  })

  it('switches the backend summary to model totals with the selected view', async () => {
    mount(<AiBackendsPage />)
    const summary = screen.getByLabelText('Resource summary')
    await within(summary).findByText('73')
    fireEvent.click(screen.getByRole('button', { name: 'Model Views' }))
    await within(summary).findByText('81')
    expect(api.models).toHaveBeenCalledWith({ limit: 1 })
  })

  it('counts every catalog project including children without fetching tasks', async () => {
    api.projects.mockResolvedValue({ max_depth: 3, projects: [
      { project_id: 'root', parent_project_id: '', name: 'Root', description: '' },
      { project_id: 'child', parent_project_id: 'root', name: 'Child', description: '' },
    ] })
    mount(<ProjectsPage />)
    await within(screen.getByLabelText('Resource summary')).findByText('2')
    expect(api.projects).toHaveBeenCalledTimes(1)
    expect(api.tasks).not.toHaveBeenCalled()
  })
})
