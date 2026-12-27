// Console owns its catalog; exercise it without loading Admin.
// Console 独立验证自身文案，无需加载 Admin。
import { expect, it } from 'vitest'
import { catalogContract } from '../../../frontend-test/catalog-parity'
import { catalogs, i18n } from './index'

it('preserves Console catalog keys, tokens and endpoint text', () => {
  const en = catalogContract(catalogs.console.en)
  expect(en.length).toBeGreaterThan(0)
  expect(en.every(entry => entry.nonempty)).toBe(true)
  expect(catalogContract(catalogs.console.zh)).toEqual(en)
  expect(i18n.t('console:target_endpoint', { lng: 'en', endpoint: '<x>&"a"' })).toBe('endpoint: <x>&"a"')
  expect(i18n.t('console:target_endpoint', { lng: 'zh', endpoint: '<x>&"a"' })).toBe('端点：<x>&"a"')
})
