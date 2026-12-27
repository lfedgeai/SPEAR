/** Shared accessible selector; changing typography never remounts either app.
 * 两端共用的无障碍选择器；字号变化不重新挂载应用。 */
import { useId, useSyncExternalStore } from 'react'
import { getFontSize, parseFontSize, setFontSize, subscribeFontSize } from './font-size'
import { useTranslation } from './i18n/react'

export function FontSizePreference() {
  const { t } = useTranslation()
  const value = useSyncExternalStore(subscribeFontSize, getFontSize, getFontSize)
  const hintId = useId()
  return (
    <section className="space-y-2">
      <label className="flex flex-wrap items-center gap-3 text-sm">
        <span className="font-medium">{t('fontSize.label')}</span>
        <select
          value={value}
          aria-describedby={hintId}
          onChange={(event) => setFontSize(parseFontSize(event.target.value))}
          className="spear-field min-w-0 rounded-md border border-[hsl(var(--border))] bg-[hsl(var(--background))] px-2 text-[hsl(var(--foreground))]"
        >
          <option value="small">{t('fontSize.small')}</option>
          <option value="standard">{t('fontSize.standard')}</option>
          <option value="large">{t('fontSize.large')}</option>
          <option value="extra-large">{t('fontSize.extraLarge')}</option>
        </select>
      </label>
      <p id={hintId} className="text-xs text-[hsl(var(--muted-foreground))]">
        {t('fontSize.hint')}
      </p>
    </section>
  )
}
