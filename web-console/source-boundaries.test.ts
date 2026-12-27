// Console validates its side independently. / Console 独立验证自身的依赖方向。
import { resolve } from 'node:path'
import ts from 'typescript'
import { expect, it } from 'vitest'
import { checkSources } from '../frontend-test/source-boundaries'

it('uses its own sources and only public shared UI entry points', () => {
  expect(checkSources(resolve('..'), 'web-console', text => ts.preProcessFile(text, true, true).importedFiles)).toEqual([])
})
