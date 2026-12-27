/** Application catalogs; browser preference logic lives in the shared runtime.
 * 应用文案目录；浏览器偏好逻辑集中于共享运行时。 */
import { i18n } from '@spear/web-ui/i18n/runtime'
import consoleEn from './locales/console-en.json'
import consoleZh from './locales/console-zh.json'

export const catalogs = {
  'console': { en: consoleEn, zh: consoleZh },
}
for (const [namespace, messages] of Object.entries(catalogs)) {
  i18n.addResourceBundle('en', namespace, messages.en)
  i18n.addResourceBundle('zh', namespace, messages.zh)
}
export { i18n, locale, statusLabel, startLanguageSync } from '@spear/web-ui/i18n/runtime'
export { useTranslation } from '@spear/web-ui/i18n/react'
