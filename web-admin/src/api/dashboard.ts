/** Server-owned global snapshot; null means unavailable, never zero.
 * 服务端全局快照；null 表示不可用，绝不等价于零。 */
import { fetchJson } from '@/api/client'

export type DashboardSource<T> = { data: T | null; error: string | null }
export type InstanceCounts = {
  total: number
  healthy: number
  running: number
  idle: number
  stale: number
  terminating: number
  unknown: number
}
export type NodeCounts = {
  total: number
  online: number
  offline: number
  maintenance: number
  unknown: number
}
export type DashboardSnapshot = {
  sampled_at_ms: number
  instances: DashboardSource<InstanceCounts>
  nodes: DashboardSource<NodeCounts>
  projects: DashboardSource<number>
  tasks: DashboardSource<number>
  objects: DashboardSource<number>
  mcp: { builtin: number; external: DashboardSource<number> }
}

export function getDashboard(signal?: AbortSignal) {
  return fetchJson<DashboardSnapshot>('/admin/api/dashboard', { signal })
}
