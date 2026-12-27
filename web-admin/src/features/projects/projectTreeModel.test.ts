/** Tree derivation is independent of page order / 目录构建不依赖分页返回顺序 */
import { describe, expect, it } from 'vitest'
import { buildProjectTree } from './projectTreeModel'
import type { Project } from '@/api/projects'

function project(id: string, parent = ''): Project {
  return { project_id: id, name: id, description: '', parent_project_id: parent, created_at_ms: 0, updated_at_ms: 0 }
}

describe('buildProjectTree', () => {
  it('links children returned before their parents and computes exact paths', () => {
    const leaf = project('leaf', 'child')
    const tree = buildProjectTree([leaf, project('other'), project('child', 'root'), project('root')], 3)
    expect(tree.roots.map(n => n.project.project_id)).toEqual(['other', 'root'])
    expect(tree.nodes.get('leaf')?.path).toEqual(['root', 'child', 'leaf'])
    expect(tree.nodes.get('leaf')?.depth).toBe(3)
    expect(tree.nodes.get('root')?.children.map(n => n.project.project_id)).toEqual(['child'])
    expect(tree.nodes.get('leaf')?.project).toBe(leaf)
  })

  it('accepts an empty catalog without inventing a default project', () => {
    expect(buildProjectTree([], 3)).toEqual({ roots: [], nodes: new Map() })
  })

  it('rejects orphans, duplicate IDs, cycles and over-depth trees', () => {
    for (const projects of [[project('a', 'missing')], [project('a'), project('a')]]) {
      expect(() => buildProjectTree(projects, 3)).toThrow(new Error('Project listing changed. Refresh and try again.'))
    }
    for (const projects of [
      [project('a', 'b'), project('b', 'a')],
      [project('a'), project('b', 'a'), project('c', 'b'), project('d', 'c')],
    ]) {
      expect(() => buildProjectTree(projects, 3)).toThrow(new Error('Invalid project hierarchy'))
    }
  })
})
