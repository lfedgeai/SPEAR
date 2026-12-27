/** Browser-only preferences shared by both applications.
 * 两个应用共用的浏览器语言偏好，不写入服务端配置。 */
export const LANGUAGE_KEY = 'SP_LANGUAGE'
export type LanguagePreference = 'auto' | 'en' | 'zh'
export type Language = 'en' | 'zh'

export function parsePreference(value: string | null): LanguagePreference {
  return value === 'en' || value === 'zh' ? value : 'auto'
}

export function readPreference(): LanguagePreference {
  try {
    return parsePreference(localStorage.getItem(LANGUAGE_KEY))
  } catch {
    return 'auto'
  }
}

export function resolveLanguage(
  preference: LanguagePreference,
  languages: readonly string[],
): Language {
  if (preference !== 'auto') return preference
  for (const language of languages) {
    const base = language.toLowerCase().split('-')[0]
    if (base === 'en' || base === 'zh') return base
  }
  return 'en'
}
