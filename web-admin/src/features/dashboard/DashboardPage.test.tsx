/** Synthetic records exist only in tests, never in the shipped dashboard.
 * 合成记录只存在于测试中，绝不进入发布的 Dashboard。 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { getDashboard, getTerminations, type DashboardSnapshot } from '@/api/dashboard'
import DashboardPage from './DashboardPage'
import { HealthChart } from './HealthChart'

vi.mock('@/api/dashboard', () => ({ getDashboard: vi.fn(), getTerminations: vi.fn() }))
const request = vi.mocked(getDashboard)
const source = <T,>(data: T) => ({ data, error: null })
function snapshot(): DashboardSnapshot {
  return {
    sampled_at_ms: 1_700_000_000_000,
    instances: source({ total: 4, healthy: 2, running: 1, idle: 1, stale: 1, terminating: 0, stale_terminating: 1, unknown: 0 }),
    nodes: source({ total: 3, online: 1, offline: 1, maintenance: 1, unknown: 0 }),
    projects: source(2), tasks: source(7), objects: source(9),
    mcp: { builtin: 1, external: source(2) },
  }
}
const clients: QueryClient[] = []
function mount() {
  const client = new QueryClient({ defaultOptions: { queries: { retryDelay: 0, gcTime: 0 } } })
  clients.push(client)
  return render(<QueryClientProvider client={client}><MemoryRouter><DashboardPage /></MemoryRouter></QueryClientProvider>)
}
afterEach(() => {
  cleanup()
  clients.splice(0).forEach((client) => client.clear())
  vi.resetAllMocks()
})

describe('DashboardPage', () => {
  it('shows loading without zero counts or invented distributions', () => {
    request.mockReturnValue(new Promise(() => {}))
    const { container } = mount()
    expect(screen.getByLabelText('Instances count').textContent).toBe('-')
    expect(screen.getByRole('img', { name: 'Instance health: loading' })).not.toBeNull()
    expect(container.querySelectorAll('circle[stroke-dasharray]').length).toBe(0)
  })
  it('renders actual inventory, exclusive health segments, and resource links', async () => {
    request.mockResolvedValue(snapshot())
    mount()
    await waitFor(() => expect(screen.getByLabelText('Tasks count').textContent).toBe('7'))
    expect(screen.getByLabelText('MCP count').textContent).toBe('3')
    expect(screen.getByText('50.0% healthy')).not.toBeNull()
    expect(screen.getByText('Instances with stale heartbeats')).not.toBeNull()
    expect(screen.getByRole('link', { name: 'Browse tasks' }).getAttribute('href')).toBe('/tasks')
    expect(screen.getByRole('link', { name: 'View nodes' }).getAttribute('href')).toBe('/nodes')
  })
  it('shows real zeros with empty rings, not a fabricated health rate', async () => {
    const data = snapshot()
    data.instances = source({ total: 0, healthy: 0, running: 0, idle: 0, stale: 0, terminating: 0, stale_terminating: 0, unknown: 0 })
    data.nodes = source({ total: 0, online: 0, offline: 0, maintenance: 0, unknown: 0 })
    data.projects = source(0)
    request.mockResolvedValue(data)
    const { container } = mount()
    await waitFor(() => expect(screen.getByLabelText('Instances count').textContent).toBe('0'))
    expect(screen.getAllByText('No records').length).toBe(2)
    expect(container.querySelectorAll('circle[stroke-dasharray]').length).toBe(0)
    expect(screen.queryByText('100.0% healthy')).toBeNull()
  })
  it('opens stale termination records on demand with heartbeat and encoded detail link', async () => {
    request.mockResolvedValue(snapshot())
    vi.mocked(getTerminations).mockResolvedValue({ records: [{ instance_id: 'old/a', last_seen_ms: 1000 }], next: '' })
    mount()
    const group = await screen.findByRole('button', { name: 'Heartbeat expired while terminating' })
    expect(getTerminations).not.toHaveBeenCalled()
    fireEvent.click(group)
    expect((await screen.findByRole('link', { name: 'old/a' })).getAttribute('href')).toBe('/instances/old%2Fa')
    expect(screen.getByText(/^Last heartbeat:/)).toBeVisible()
    expect(getTerminations).toHaveBeenCalledWith(true, '', expect.any(AbortSignal))
    fireEvent.click(group)
    expect(screen.queryByRole('link', { name: 'old/a' })).toBeNull()
  })
  it('resets pagination when switching from expired to fresh terminations', async () => {
    const data = snapshot()
    data.instances = source({ total: 23, healthy: 1, running: 1, idle: 0, stale: 0, terminating: 1, stale_terminating: 21, unknown: 0 })
    request.mockResolvedValue(data)
    vi.mocked(getTerminations).mockImplementation(async (stale, after) => ({
      records: [{ instance_id: stale ? after ? 'old-21' : 'old-01' : 'fresh', last_seen_ms: 1000 }],
      next: stale && !after ? 'old-20' : '',
    }))
    mount()
    fireEvent.click(await screen.findByRole('link', { name: /Inspect instance records/ }))
    fireEvent.click(await screen.findByRole('button', { name: 'Next page' }))
    expect(await screen.findByRole('link', { name: 'old-21' })).toBeVisible()
    expect(getTerminations).toHaveBeenCalledWith(true, 'old-20', expect.any(AbortSignal))
    fireEvent.click(screen.getByRole('button', { name: 'Terminating' }))
    expect(await screen.findByRole('link', { name: 'fresh' })).toBeVisible()
    expect(getTerminations).toHaveBeenCalledWith(false, '', expect.any(AbortSignal))
    expect(screen.queryByRole('button', { name: 'Previous page' })).toBeNull()
  })
  it('keeps successful sources but does not use builtin MCP as an unknown total', async () => {
    const data = snapshot()
    data.instances = { data: null, error: 'Temporarily unavailable' }
    data.mcp.external = { data: null, error: 'Temporarily unavailable' }
    request.mockResolvedValue(data)
    mount()
    await waitFor(() => expect(screen.getByLabelText('Projects count').textContent).toBe('2'))
    expect(screen.getByLabelText('Instances count').textContent).toBe('-')
    expect(screen.getByLabelText('MCP count').textContent).toBe('-')
    expect(screen.getByText('External catalog unavailable; total is unknown.')).not.toBeNull()
    expect(screen.getByText('Some runtime checks are unavailable. Missing data is not treated as healthy.')).not.toBeNull()
    expect(screen.queryByText('No attention items in the current snapshot.')).toBeNull()
  })
  it('reports total request failure without estimating counts', async () => {
    request.mockRejectedValue(new Error('offline'))
    mount()
    expect(await screen.findByText('Dashboard is temporarily unavailable. No counts have been estimated.')).not.toBeNull()
    expect(screen.getByLabelText('Nodes count').textContent).toBe('-')
  })
  it('marks retained data stale after a failed manual refresh', async () => {
    request.mockResolvedValueOnce(snapshot()).mockRejectedValue(new Error('offline'))
    mount()
    await waitFor(() => expect(screen.getByLabelText('Tasks count').textContent).toBe('7'))
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    expect(await screen.findByText('Refresh failed. Showing the last successful snapshot; values may be stale.')).not.toBeNull()
    expect(screen.getByLabelText('Tasks count').textContent).toBe('7')
  })
  it('refuses an inconsistent distribution instead of drawing a partial ring', () => {
    const { container } = render(<MemoryRouter><HealthChart
      title="Test health" description="" total={4}
      segments={[{ label: 'Healthy', count: 3, color: '#000' }]}
      centerLabel="TOTAL" summary="75.0% healthy" note="" to="/tasks"
      linkLabel="Tasks" loading={false} /></MemoryRouter>)
    expect(screen.getByRole('img', { name: 'Test health: unavailable' })).not.toBeNull()
    expect(container.querySelectorAll('circle[stroke-dasharray]').length).toBe(0)
    expect(screen.queryByText('75.0% healthy')).toBeNull()
  })
})
