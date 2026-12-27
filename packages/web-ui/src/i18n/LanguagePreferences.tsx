/** The settings entry uses the same preference as the header.
 * 设置页入口与顶栏共用同一份语言偏好。 */
import { LanguageSelect } from './LanguageSelect'
import { useTranslation } from './react'

export function LanguagePreferences() {
  const { t } = useTranslation()
  return (
    <section className="space-y-2">
      <h2 className="text-sm font-medium">{t('preferences')}</h2>
      <LanguageSelect />
      <p className="text-xs text-[hsl(var(--muted-foreground))]">{t('browserOnly')}</p>
    </section>
  )
}
