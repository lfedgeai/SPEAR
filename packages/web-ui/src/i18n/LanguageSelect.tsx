/** Native select preserves keyboard/mobile accessibility; language names stay native.
 * 原生下拉框保留键盘和移动端可访问性，语言名称始终使用自身语言。 */
import { useLanguagePreference, useTranslation } from './react'
import { setLanguagePreference } from './runtime'
import { parsePreference } from './language'

export function LanguageSelect() {
  const { t } = useTranslation()
  const preference = useLanguagePreference()
  return (
    <label className="inline-flex max-w-full items-center gap-2 rounded-md border border-[hsl(var(--border))] bg-[hsl(var(--background))] px-2 py-1.5 text-sm text-[hsl(var(--foreground))]">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5">
        <path d="M3 5h12M9 3v2M5 5c1 6 4 8 8 10M13 5c-1 6-4 8-8 10M14 21l4-10 4 10M15.5 17h5" />
      </svg>
      <select
        aria-label={`${t('language')} / Language`}
        value={preference}
        onChange={(event) => setLanguagePreference(parsePreference(event.target.value))}
        className="min-w-0 bg-[hsl(var(--background))] text-[hsl(var(--foreground))] outline-offset-2"
      >
        <option value="auto">跟随浏览器 / Browser Default</option>
        <option value="zh" lang="zh-CN">简体中文</option>
        <option value="en" lang="en">English</option>
      </select>
    </label>
  )
}
