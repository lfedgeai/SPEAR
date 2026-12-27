/** Project management API; not a tenant authorization layer / Project 管理 API，不是租户授权层 */
import { fetchJson } from '@/api/client'
import { buildAdminPath } from '@/api/query'

export type Project = {
  project_id: string
  name: string
  description: string
  created_at_ms: number
  updated_at_ms: number
  parent_project_id: string
}
export type ProjectWrite = Pick<Project, 'name' | 'description'>
export type ProjectCreate = ProjectWrite & Pick<Project, 'parent_project_id'>
export type ProjectList = { projects: Project[]; total_count: number; max_depth: number }

export function listProjects(offset = 0, limit = 100) {
  return fetchJson<ProjectList>(
    buildAdminPath('/admin/api/projects', { offset, limit }),
  )
}

/** Assemble all pages before rendering a tree / 目录渲染前收齐分页，避免遗漏父节点 */
export async function listProjectCatalog() {
  const projects: Project[] = []
  let page: ProjectList
  do {
    page = await listProjects(projects.length, 200)
    if (!page.projects.length && projects.length < page.total_count) {
      throw new Error('Project listing changed. Refresh and try again.')
    }
    projects.push(...page.projects)
  } while (projects.length < page.total_count)
  return { projects, max_depth: page.max_depth }
}

export function createProject(body: ProjectCreate) {
  return fetchJson<Project>('/admin/api/projects', {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body),
  })
}

export function updateProject(id: string, body: ProjectWrite) {
  return fetchJson<Project>(`/admin/api/projects/${encodeURIComponent(id)}`, {
    method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body),
  })
}

export function deleteProject(id: string) {
  return fetchJson<{ success: boolean }>(`/admin/api/projects/${encodeURIComponent(id)}`, { method: 'DELETE' })
}

/** Persisted legacy grants support inspection and revocation only / 持久化旧授权仅支持查询与撤销。 */
export type ProjectFile = { binding_id: string; path: string; object_key: string }

export function listProjectFiles(id: string) {
  return fetchJson<{ files: ProjectFile[] }>(`/admin/api/projects/${encodeURIComponent(id)}/files`)
}

export function removeProjectFile(id: string, bindingId: string) {
  return fetchJson<{ success: boolean }>(
    `/admin/api/projects/${encodeURIComponent(id)}/files/${encodeURIComponent(bindingId)}`, { method: 'DELETE' },
  )
}
