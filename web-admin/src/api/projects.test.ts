/** Exercise real HTTP wrappers and multi-page catalog loading / 验证真实 HTTP 包装与多页目录加载 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createProject, listProjectCatalog, listProjectFiles, removeProjectFile } from './projects'

describe('projects api', () => {
  const fetchMock = vi.fn()
  beforeEach(() => { vi.stubGlobal('fetch', fetchMock); localStorage.clear() })
  afterEach(() => { vi.unstubAllGlobals(); vi.resetAllMocks() })

  it('lists legacy grants and revokes by binding identity, not path', async () => {
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({ files: [], success: true }) })
    await listProjectFiles('project')
    await removeProjectFile('project', 'binding')
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      '/admin/api/projects/project/files', '/admin/api/projects/project/files/binding',
    ])
    expect(fetchMock.mock.calls[1][1].method).toBe('DELETE')
  })

  it('loads later pages without dropping children or the server depth limit', async () => {
    const first = Array.from({ length: 200 }, (_, i) => ({ project_id: `p-${i}` }))
    const last = { project_id: 'child', parent_project_id: 'p-0' }
    fetchMock.mockResolvedValueOnce({ ok: true, json: async () => ({ projects: first, total_count: 201, max_depth: 3 }) })
      .mockResolvedValueOnce({ ok: true, json: async () => ({ projects: [last], total_count: 201, max_depth: 3 }) })
    expect(await listProjectCatalog()).toEqual({ projects: [...first, last], max_depth: 3 })
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      '/admin/api/projects?offset=0&limit=200', '/admin/api/projects?offset=200&limit=200',
    ])
  })

  it('fails rather than displaying a partial directory when a later page fails', async () => {
    fetchMock.mockResolvedValueOnce({ ok: true, json: async () => ({ projects: [{ project_id: 'root' }], total_count: 2, max_depth: 3 }) })
      .mockResolvedValueOnce({ ok: false, status: 503, text: async () => 'unavailable' })
    await expect(listProjectCatalog()).rejects.toEqual({ status: 503, message: 'unavailable' })
  })

  it('stops an inconsistent empty page instead of looping', async () => {
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({ projects: [], total_count: 1, max_depth: 3 }) })
    await expect(listProjectCatalog()).rejects.toEqual(new Error('Project listing changed. Refresh and try again.'))
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })

  it('sends the parent only as an explicit create field', async () => {
    const body = { name: 'child', description: 'line\nnext', parent_project_id: 'parent' }
    fetchMock.mockResolvedValue({ ok: true, json: async () => ({ ...body, project_id: 'child' }) })
    await createProject(body)
    expect(fetchMock.mock.calls[0][0]).toBe('/admin/api/projects')
    expect(fetchMock.mock.calls[0][1].method).toBe('POST')
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual(body)
  })
})
