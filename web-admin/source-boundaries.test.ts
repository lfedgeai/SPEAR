// Check shared and Admin ownership without reading Console sources. / 不读取 Console 源码即可验证共享包与 Admin 的边界。
import { resolve } from 'node:path'
import ts from 'typescript'
import { expect, it } from 'vitest'
import { checkSources, sourceBoundary } from '../frontend-test/source-boundaries'

const root = resolve('..')
it.each(['web-admin', 'packages/web-ui'] as const)('%s uses only its own sources and public dependencies', owner => {
  expect(checkSources(root, owner, text => ts.preProcessFile(text, true, true).importedFiles)).toEqual([])
})

it('rejects app aliases in shared UI, sibling sources and private package subpaths', () => {
  const allowed = sourceBoundary(root)
  const ui = resolve(root, 'packages/web-ui/src/theme-mode.ts')
  const admin = resolve(root, 'web-admin/src/index.css')
  expect(allowed('packages/web-ui', ui, '@/api/tasks')).toBe(false)
  expect(allowed('packages/web-ui', ui, '../../../web-console/src/App')).toBe(false)
  expect(allowed('web-admin', admin, '../../web-console/src/main.css')).toBe(false)
  expect(allowed('web-admin', admin, '@spear/web-ui/src/theme.css')).toBe(false)
  expect(allowed('web-admin', admin, '@spear/web-ui/theme.css')).toBe(true)
})
