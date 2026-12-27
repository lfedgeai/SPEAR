/** Catalog parity prevents silent fallback and preserves interpolation contracts.
 * 目录一致性避免静默回退，并保护插值契约。 */
import { describe, expect, it } from 'vitest'
import { catalogs, i18n } from './index'
import { catalogContract } from '../../../frontend-test/catalog-parity'
import { TASK_TEMPLATES } from '../features/tasks/taskTemplates'

describe('bilingual catalogs', () => {
  it('provides matching nonempty keys and interpolation parameters in both languages', () => {
    const common = { en: i18n.getResourceBundle('en', 'common'), zh: i18n.getResourceBundle('zh', 'common') }
    for (const pair of Object.values({ ...catalogs, common })) {
      const en = catalogContract(pair.en)
      expect(en.length).toBeGreaterThan(0)
      expect(en.every(entry => entry.nonempty)).toBe(true)
      expect(catalogContract(pair.zh)).toEqual(en)
    }
  })

  it('resolves template labels by stable IDs without mutating presets', () => {
    const before = JSON.stringify(TASK_TEMPLATES)
    for (const template of TASK_TEMPLATES) {
      for (const lng of ['en', 'zh']) {
        expect(i18n.exists(`tasks:templates.${template.id}.title`, { lng })).toBe(true)
      }
    }
    expect(JSON.stringify(TASK_TEMPLATES)).toBe(before)
  })
})
