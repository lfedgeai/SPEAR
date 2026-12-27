import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Routes, Route, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mockListTasks = vi.fn()
const mockTaskTotal = vi.fn()
const mockCreateTask = vi.fn()
const mockDeleteTask = vi.fn()
const mockListObjects = vi.fn()
const mockListMcpServers = vi.fn()
const mockListProjects = vi.fn()

// Explicit project fixtures preserve the original task scenarios / 显式项目夹具保留原任务测试场景
vi.mock('@/api/projects', () => ({
  listProjects: () => mockListProjects(),
}))

vi.mock('@/api/tasks', () => ({
  // Count requests must not consume pagination fixtures.
  // 计数请求不能消耗分页夹具。
  listTasks: (input: { limit?: number }) => input.limit === 1 ? mockTaskTotal(input) : mockListTasks(input),
  createTask: (input: unknown) => mockCreateTask(input),
  deleteTask: (input: unknown) => mockDeleteTask(input),
}))

vi.mock('@/api/objects', () => ({
  listObjects: (input: unknown) => mockListObjects(input),
}))

vi.mock('@/api/mcp', () => ({
  listMcpServers: () => mockListMcpServers(),
}))

import TasksPage from '@/features/tasks/TasksPage'

// Read the router's public state, not component internals / 验证公开路由状态，而非组件内部变量。
function CurrentSearch() {
  return <output data-testid="current-search">{useLocation().search}</output>
}

function renderPage(initialEntry = '/tasks') {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[initialEntry]}>
        <CurrentSearch />
        <Routes>
          <Route path="/tasks" element={<TasksPage />} />
          <Route path="/tasks/:taskId" element={<div>task detail</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  )
}

describe('TasksPage', () => {
  it.each(['default', 'unselected', 'disabled', 'denied'])('persists catalog-based core selection: %s', async (mode) => {
    // The catalog, not a hardcoded UI id, supplies default selections.
    // 默认选择来自目录，而不是 UI 硬编码 ID。
    mockListMcpServers.mockResolvedValue({ success: true, servers: [
      { server_id: 'core', display_name: 'Core Builtin', kind: 'builtin', is_enabled_by_default: true },
      { server_id: 'external', display_name: 'External', kind: 'external', is_enabled_by_default: false },
    ] })
    renderPage()
    fireEvent.click(await screen.findByTestId('tasks-open-create'))
    fireEvent.click(await screen.findByTestId('task-template-wasm'))
    await screen.findByRole('option', { name: 'Project One' })
    fireEvent.change(screen.getByRole('combobox', { name: 'Project' }), { target: { value: 'p-1' } })
    fireEvent.change(screen.getByPlaceholderText('Name'), { target: { value: 'core-task' } })
    fireEvent.change(screen.getByTestId('task-executable-object-key'), { target: { value: 'app.wasm' } })
    expect((await screen.findByLabelText('Enable MCP tools') as HTMLInputElement).checked).toBe(true)
    expect((screen.getByLabelText('Allow core') as HTMLInputElement).checked).toBe(true)
    expect((screen.getByLabelText('Enabled by default core') as HTMLInputElement).checked).toBe(true)
    expect((screen.getByLabelText('Allow external') as HTMLInputElement).checked).toBe(false)
    if (mode === 'unselected') fireEvent.click(screen.getByLabelText('Enabled by default core'))
    if (mode === 'denied') fireEvent.click(screen.getByLabelText('Allow core'))
    if (mode === 'disabled') fireEvent.click(screen.getByLabelText('Enable MCP tools'))
    fireEvent.click(screen.getByRole('button', { name: 'Create' }))
    await waitFor(() => expect(mockCreateTask).toHaveBeenCalledTimes(1))
    expect(mockCreateTask.mock.calls[0][0].config).toEqual({
      'mcp.enabled': String(mode !== 'disabled'),
      'mcp.default_enabled_server_ids': ['unselected', 'denied'].includes(mode) ? '[]' : '["core"]',
      'mcp.allowed_server_ids': mode === 'denied' ? '[]' : '["core"]',
    })
  })
  beforeEach(() => {
    mockListTasks.mockReset()
    mockTaskTotal.mockReset().mockResolvedValue({ tasks: [], total_count: 25 })
    mockCreateTask.mockReset()
    mockDeleteTask.mockReset().mockResolvedValue({ success: true })
    mockListObjects.mockReset()
    mockListMcpServers.mockReset()
    mockListProjects.mockReset()
    mockListProjects.mockResolvedValue({ projects: [{ project_id: 'p-1', name: 'Project One' }], total_count: 1 })

    mockListTasks.mockResolvedValue({
      tasks: [
        {
          task_id: 't-1',
          name: 'demo-task',
          endpoint: 'demo',
          status: 'registered',
          priority: 'normal',
          desired_replicas: 3,
          active_instances: 1,
          ready_instances: 1,
          reconciling: true,
          underprovisioned: true,
          scheduling_strategy: 'spread',
          registered_at: 1_700_000_000,
          version: 'v1',
          last_heartbeat: 1_700_000_000,
        },
      ],
      total_count: 1,
    })
    mockListObjects.mockResolvedValue({ items: [], totalCount: 0 })
    mockListMcpServers.mockResolvedValue({ success: true, servers: [] })
    mockCreateTask.mockResolvedValue({ success: true, task_id: 'task-new' })
  })

  afterEach(() => {
    vi.clearAllMocks()
    cleanup()
  })

  it('renders replica convergence summary in task rows', async () => {
    renderPage()

    await screen.findByText('Observe workload specs, replica targets, and current replica convergence')
    await screen.findByText('Task / Endpoint')
    await screen.findByText('Replica state')
    await screen.findByText('demo-task')
    await screen.findByText('demo')
    await screen.findByText('reconciling')
    await screen.findByText('active 1 / ready 1')
    await screen.findByText('3 x spread')
  })

  it('shows cleaning up instead of at target for deleting tasks', async () => {
    mockListTasks.mockResolvedValueOnce({
      tasks: [
        {
          task_id: 't-del',
          name: 'deleting-task',
          endpoint: 'deleting-endpoint',
          status: 'deleting',
          priority: 'normal',
          desired_replicas: 1,
          active_instances: 0,
          ready_instances: 0,
          reconciling: false,
          underprovisioned: false,
          scheduling_strategy: 'spread',
          registered_at: 1_700_000_000,
          version: 'v1',
          last_heartbeat: 1_700_000_000,
        },
      ],
      total_count: 1,
    })

    renderPage()

    await screen.findByText('deleting-task')
    await screen.findByText('cleaning up')
    await screen.findByText('active 0 / ready 0')
    expect(screen.queryByText('at target')).toBeNull()
  })

  it('passes pagination parameters when browsing task pages', async () => {
    mockListTasks.mockResolvedValueOnce({
      tasks: Array.from({ length: 20 }, (_, index) => ({
        task_id: `t-${index + 1}`,
        name: `demo-task-${index + 1}`,
        endpoint: `demo-${index + 1}`,
        status: 'registered',
        priority: 'normal',
        desired_replicas: 1,
        active_instances: 1,
        ready_instances: 1,
        reconciling: false,
        underprovisioned: false,
        scheduling_strategy: 'spread',
        registered_at: 1_700_000_000,
        version: 'v1',
        last_heartbeat: 1_700_000_000,
      })),
      total_count: 25,
    })
    mockListTasks.mockResolvedValueOnce({
      tasks: Array.from({ length: 5 }, (_, index) => ({
        task_id: `t-${index + 21}`,
        name: `demo-task-${index + 21}`,
        endpoint: `demo-${index + 21}`,
        status: 'registered',
        priority: 'normal',
        desired_replicas: 1,
        active_instances: 1,
        ready_instances: 1,
        reconciling: false,
        underprovisioned: false,
        scheduling_strategy: 'spread',
        registered_at: 1_700_000_000,
        version: 'v1',
        last_heartbeat: 1_700_000_000,
      })),
      total_count: 25,
    })

    renderPage()

    await screen.findByText('demo-task-1')
    expect(mockListTasks).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({ limit: 20, offset: 0 }),
    )

    fireEvent.click(screen.getByRole('button', { name: 'Next' }))

    await screen.findByText('demo-task-21')
    expect(mockListTasks).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({ limit: 20, offset: 20 }),
    )
  })

  it('submits object executable references as structured payloads', async () => {
    renderPage()

    fireEvent.click(await screen.findByTestId('tasks-open-create'))
    fireEvent.click(await screen.findByTestId('task-template-wasm'))
    fireEvent.change(await screen.findByRole('combobox', { name: 'Project' }), { target: { value: 'p-1' } })
    fireEvent.change(await screen.findByPlaceholderText('Name'), {
      target: { value: 'demo object task' },
    })
    fireEvent.change(screen.getByTestId('task-executable-type'), {
      target: { value: 'wasm' },
    })
    fireEvent.change(screen.getByTestId('task-executable-object-key'), {
      target: { value: 'artifacts/demo.wasm' },
    })

    fireEvent.click(screen.getByRole('button', { name: 'Create' }))

    await waitFor(() => {
      expect(mockCreateTask).toHaveBeenCalledWith(
        expect.objectContaining({
          project_id: 'p-1',
          name: 'demo object task',
          executable: expect.objectContaining({
            type: 'wasm',
            reference: {
              kind: 'object',
              object_key: 'artifacts/demo.wasm',
            },
          }),
        }),
      )
    })
    // Successful creation refreshes both the visible list and its total.
    // 创建成功后同时刷新可见列表与总数。
    await waitFor(() => expect(mockTaskTotal).toHaveBeenCalledTimes(2))
    expect(mockListTasks).toHaveBeenCalledTimes(2)
  })

  it('refetches executable objects whenever the picker is reopened', async () => {
    mockListObjects.mockResolvedValue({
      items: [
        {
          key: 'objects/demo.wasm',
          name: 'demo.wasm',
          size: 128,
          updatedAt: 1_700_000_123,
        },
      ],
      totalCount: 1,
    })

    renderPage()

    fireEvent.click(await screen.findByTestId('tasks-open-create'))
    fireEvent.click(await screen.findByTestId('task-template-wasm'))

    fireEvent.click(await screen.findByTestId('task-choose-object'))
    await screen.findByText('demo.wasm')
    const initialCalls = mockListObjects.mock.calls.length
    await waitFor(() => {
      expect(initialCalls).toBeGreaterThanOrEqual(1)
    })

    fireEvent.click(screen.getByTestId('object-picker-use-objects/demo.wasm'))
    fireEvent.click(screen.getByTestId('task-choose-object'))

    await waitFor(() => {
      expect(mockListObjects.mock.calls.length).toBeGreaterThan(initialCalls)
    })
  })

  it('keeps routing defaults hidden until advanced is expanded', async () => {
    renderPage()

    fireEvent.click(await screen.findByTestId('tasks-open-create'))
    await screen.findByText('Choose a task template first, then fill in only the settings needed for that workload.')
    fireEvent.click(screen.getByTestId('task-template-wasm'))
    expect(screen.queryByTestId('task-advanced-content')).toBeNull()

    fireEvent.change(await screen.findByPlaceholderText('Name'), {
      target: { value: 'demo hidden routing task' },
    })
    fireEvent.click(screen.getByTestId('task-advanced-toggle'))

    await waitFor(() => {
      expect(screen.getByTestId('task-advanced-content')).toBeTruthy()
    })
    expect(screen.getByDisplayValue('demo-hidden-routing-task')).toBeTruthy()
  })

  it('opens the task template picker before the create form', async () => {
    renderPage()

    fireEvent.click(await screen.findByTestId('tasks-open-create'))
    expect(await screen.findByTestId('task-template-wasm')).toBeTruthy()
    expect(screen.getByTestId('task-template-scroll-region')).toBeTruthy()
    expect(screen.getByText('Advanced')).toBeTruthy()
    expect(screen.getByTestId('task-template-metadata-only')).toBeTruthy()
    expect(screen.queryByText('Create WASM Task')).toBeNull()

    fireEvent.click(screen.getByTestId('task-template-wasm'))

    await waitFor(() => {
      expect(screen.getByText('Create WASM Task')).toBeTruthy()
    })
  })

  it('treats custom task creation as an advanced path', async () => {
    renderPage()

    fireEvent.click(await screen.findByTestId('tasks-open-create'))
    fireEvent.click(await screen.findByTestId('task-template-metadata-only'))

    await waitFor(() => {
      expect(screen.getByText('Create Custom Task')).toBeTruthy()
    })
    expect(screen.getByTestId('task-advanced-content')).toBeTruthy()
  })

  it('requires explicit project selection and filters tasks by project', async () => {
    renderPage('/tasks?view=compact')
    await screen.findByRole('option', { name: 'Project One' })
    fireEvent.change(screen.getByRole('combobox', { name: 'Filter by project' }), { target: { value: 'p-1' } })
    await waitFor(() => expect(mockListTasks).toHaveBeenLastCalledWith(expect.objectContaining({ project_id: 'p-1', offset: 0 })))
    expect(screen.getByTestId('current-search').textContent).toBe('?view=compact&project_id=p-1')
    fireEvent.click(screen.getByTestId('tasks-open-create'))
    fireEvent.click(await screen.findByTestId('task-template-metadata-only'))
    expect((screen.getByRole('combobox', { name: 'Project' }) as HTMLSelectElement).value).toBe('p-1')
    fireEvent.change(screen.getByPlaceholderText('Name'), { target: { value: 'new task' } })
    fireEvent.change(screen.getByRole('combobox', { name: 'Project' }), { target: { value: '' } })
    expect((screen.getByRole('button', { name: 'Create' }) as HTMLButtonElement).disabled).toBe(true)
    expect(mockCreateTask).not.toHaveBeenCalled()
  })

  it('retains a rejected draft and retries the same payload only once', async () => {
    let rejectRequest!: (error: Error) => void
    mockCreateTask.mockImplementationOnce(() => new Promise((_, reject) => { rejectRequest = reject }))
    renderPage('/tasks?project_id=p-1')
    fireEvent.click(await screen.findByTestId('tasks-open-create'))
    fireEvent.click(await screen.findByTestId('task-template-wasm'))
    fireEvent.change(await screen.findByPlaceholderText('Name'), { target: { value: 'retry task' } })
    fireEvent.change(screen.getByTestId('task-executable-object-key'), { target: { value: 'retry.wasm' } })
    const button = screen.getByRole<HTMLButtonElement>('button', { name: 'Create' })
    await waitFor(() => expect(button.disabled).toBe(false))
    fireEvent.click(button)
    await waitFor(() => expect(button.disabled).toBe(true))
    fireEvent.click(button)
    expect(mockCreateTask).toHaveBeenCalledTimes(1)
    await act(async () => rejectRequest(new Error('temporary outage')))
    await waitFor(() => expect(button.disabled).toBe(false))
    expect(screen.getByDisplayValue('retry task')).toBeTruthy()
    expect(screen.getByDisplayValue('retry.wasm')).toBeTruthy()
    expect(mockListTasks).toHaveBeenCalledTimes(1)
    fireEvent.click(button)
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(mockCreateTask).toHaveBeenCalledTimes(2)
    expect(mockCreateTask.mock.calls[1][0]).toEqual(mockCreateTask.mock.calls[0][0])
    expect(mockTaskTotal).toHaveBeenCalledTimes(2)
  })

  it('loads the catalog only for a draft and starts fresh after switching templates', async () => {
    renderPage('/tasks?project_id=p-1')
    await screen.findByText('demo-task')
    fireEvent.click(screen.getByTestId('tasks-open-create'))
    expect(mockListMcpServers).not.toHaveBeenCalled()
    fireEvent.click(await screen.findByTestId('task-template-wasm'))
    fireEvent.change(await screen.findByPlaceholderText('Name'), { target: { value: 'old draft' } })
    expect(mockListMcpServers).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByRole('button', { name: 'Back' }))
    fireEvent.click(await screen.findByTestId('task-template-metadata-only'))
    expect((screen.getByPlaceholderText('Name') as HTMLInputElement).value).toBe('')
    expect(screen.queryByTestId('task-executable-object-key')).toBeNull()
    expect(screen.getByTestId('task-advanced-content')).toBeTruthy()
  })

  it('requests deletion only after confirmation without opening the detail route', async () => {
    renderPage()
    const trigger = await screen.findByTestId('task-delete-t-1')
    fireEvent.keyDown(trigger, { key: 'Enter' })
    expect(screen.queryByText('task detail')).toBeNull()
    fireEvent.click(trigger)
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Cancel' }))
    expect(mockDeleteTask).not.toHaveBeenCalled()
    fireEvent.click(trigger)
    const dialog = within(await screen.findByRole('dialog'))
    fireEvent.change(dialog.getByRole('textbox'), { target: { value: ' retired ' } })
    fireEvent.click(dialog.getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(mockDeleteTask.mock.calls).toEqual([[{ task_id: 't-1', reason: 'retired', force: true }]])
    expect(mockListTasks).toHaveBeenCalledTimes(2)
  })
})
