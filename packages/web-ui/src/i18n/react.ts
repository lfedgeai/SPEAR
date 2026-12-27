/** Share the same i18next instance even when applications have separate dependencies.
 * 两个应用依赖目录独立，但始终使用同一翻译实例。 */
import { useSyncExternalStore } from 'react'
import { useTranslation as useI18nextTranslation } from 'react-i18next'
import { getPreference, i18n, subscribePreference } from './runtime'

export function useTranslation(namespace = 'common') {
  return useI18nextTranslation(namespace, { i18n })
}

export function useLanguagePreference() {
  return useSyncExternalStore(subscribePreference, getPreference, getPreference)
}
