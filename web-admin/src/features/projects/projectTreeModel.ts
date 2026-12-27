// Resolve local UI messages at invocation time, not module initialization.
// 本地界面文案在调用时解析，不在模块初始化时固化。
import { i18n } from '../../i18n'
/** Derive a directory from immutable parent links / 从不可变父引用构建目录 */
import type { Project } from '@/api/projects'

export type ProjectNode = {
  project: Project
  children: ProjectNode[]
  depth: number
  path: string[]
}

export function buildProjectTree(projects: Project[], maxDepth: number) {
  const nodes = new Map<string, ProjectNode>()
  const roots: ProjectNode[] = []
  for (const project of projects) {
    nodes.set(project.project_id, { project, children: [], depth: 0, path: [] })
  }
  if (nodes.size !== projects.length) throw new Error(i18n.t('projects:message_project_listing_changed_refresh_and_try_again'))
  for (const node of nodes.values()) {
    const parentId = node.project.parent_project_id
    if (!parentId) roots.push(node)
    else {
      const parent = nodes.get(parentId)
      if (!parent) throw new Error(i18n.t('projects:message_project_listing_changed_refresh_and_try_again'))
      parent.children.push(node)
    }
  }
  let visited = 0
  function visit(siblings: ProjectNode[], path: string[]) {
    siblings.sort((a, b) => a.project.name.localeCompare(b.project.name) || a.project.project_id.localeCompare(b.project.project_id))
    for (const node of siblings) {
      if (path.length >= maxDepth) throw new Error(i18n.t('projects:message_invalid_project_hierarchy'))
      node.path = [...path, node.project.name]
      node.depth = node.path.length
      visited++
      visit(node.children, node.path)
    }
  }
  visit(roots, [])
  // Never hide disconnected cycles or orphaned records as an empty tree.
  // 不把断开的环或孤立记录隐藏成空目录。
  if (visited !== projects.length) throw new Error(i18n.t('projects:message_invalid_project_hierarchy'))
  return { roots, nodes }
}
