/** One translation runtime; language changes never remount the application.
 * 单一翻译运行时；语言切换不会重新挂载应用。 */
import { createInstance } from 'i18next'
import { initReactI18next } from 'react-i18next'
import { LANGUAGE_KEY, parsePreference, readPreference, resolveLanguage } from './language'
import type { LanguagePreference } from './language'
import en from './common-en.json'
import zh from './common-zh.json'

export const i18n = createInstance()
let preference = readPreference()
const listeners = new Set<() => void>()

void i18n.use(initReactI18next).init({
  lng: resolveLanguage(preference, navigator.languages),
  fallbackLng: 'en',
  supportedLngs: ['en', 'zh'],
  defaultNS: 'common',
  initAsync: false,
  interpolation: { escapeValue: false },
  react: { useSuspense: false },
  resources: { en: { common: en }, zh: { common: zh } },
})

function applyPreference(next: LanguagePreference) {
  preference = next
  void i18n.changeLanguage(resolveLanguage(next, navigator.languages))
  for (const listener of listeners) listener()
}

export function getPreference() {
  return preference
}

export function subscribePreference(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

export function setLanguagePreference(next: LanguagePreference) {
  try {
    localStorage.setItem(LANGUAGE_KEY, next)
  } catch {
    // A blocked storage must not prevent an in-memory language change.
    // 存储被禁用时仍允许在当前页面切换语言。
  }
  applyPreference(next)
}

/** Own browser listeners at the entry point, not in every language selector.
 * 在入口统一管理浏览器监听器，不在每个语言选择器重复注册。 */
export function startLanguageSync(title: 'admin' | 'console') {
  const updateDocument = () => {
    document.documentElement.lang = i18n.resolvedLanguage === 'zh' ? 'zh-CN' : 'en'
    document.title = title === 'admin'
      ? (i18n.resolvedLanguage === 'zh' ? 'SPEAR 管理台' : 'SPEAR Operations')
      : (i18n.resolvedLanguage === 'zh' ? 'SPEAR 控制台' : 'SPEAR Console')
  }
  const onStorage = (event: StorageEvent) => {
    try {
      if (event.storageArea !== null && event.storageArea !== localStorage) return
    } catch {
      // Storage access may be revoked after startup; keep the current preference.
      // 启动后存储权限可能被撤销，此时保留当前偏好。
      return
    }
    if (event.key === LANGUAGE_KEY || event.key === null) {
      applyPreference(event.key === null ? 'auto' : parsePreference(event.newValue))
    }
  }
  const onBrowserLanguage = () => {
    if (preference === 'auto') applyPreference('auto')
  }
  i18n.on('languageChanged', updateDocument)
  window.addEventListener('storage', onStorage)
  window.addEventListener('languagechange', onBrowserLanguage)
  applyPreference(readPreference())
  updateDocument()
  return () => {
    i18n.off('languageChanged', updateDocument)
    window.removeEventListener('storage', onStorage)
    window.removeEventListener('languagechange', onBrowserLanguage)
  }
}

export function locale() {
  return i18n.resolvedLanguage === 'zh' ? 'zh-CN' : 'en-US'
}

/** Preserve unknown server values verbatim; only known status labels are localized.
 * 未知服务端状态原样显示，仅翻译已知状态的标签。 */
export function statusLabel(status: string) {
  return i18n.t(`common:status.${status.toLowerCase()}`, { defaultValue: status })
}
