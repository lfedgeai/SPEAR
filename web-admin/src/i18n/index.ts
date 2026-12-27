/** Application catalogs; browser preference logic lives in the shared runtime.
 * 应用文案目录；浏览器偏好逻辑集中于共享运行时。 */
import { i18n } from '@spear/web-ui/i18n/runtime'
import navigationEn from './locales/navigation-en.json'
import navigationZh from './locales/navigation-zh.json'
import aiBackendsEn from './locales/ai-backends-en.json'
import aiBackendsZh from './locales/ai-backends-zh.json'
import aiCredentialsEn from './locales/ai-credentials-en.json'
import aiCredentialsZh from './locales/ai-credentials-zh.json'
import aiModelsEn from './locales/ai-models-en.json'
import aiModelsZh from './locales/ai-models-zh.json'
import credentialsEn from './locales/credentials-en.json'
import credentialsZh from './locales/credentials-zh.json'
import dashboardEn from './locales/dashboard-en.json'
import dashboardZh from './locales/dashboard-zh.json'
import executionsEn from './locales/executions-en.json'
import executionsZh from './locales/executions-zh.json'
import instancesEn from './locales/instances-en.json'
import instancesZh from './locales/instances-zh.json'
import mcpEn from './locales/mcp-en.json'
import mcpZh from './locales/mcp-zh.json'
import nodesEn from './locales/nodes-en.json'
import nodesZh from './locales/nodes-zh.json'
import objectsEn from './locales/objects-en.json'
import objectsZh from './locales/objects-zh.json'
import projectsEn from './locales/projects-en.json'
import projectsZh from './locales/projects-zh.json'
import settingsEn from './locales/settings-en.json'
import settingsZh from './locales/settings-zh.json'
import sharedEn from './locales/shared-en.json'
import sharedZh from './locales/shared-zh.json'
import tasksEn from './locales/tasks-en.json'
import tasksZh from './locales/tasks-zh.json'

export const catalogs = {
  'navigation': { en: navigationEn, zh: navigationZh },
  'ai-backends': { en: aiBackendsEn, zh: aiBackendsZh },
  'ai-credentials': { en: aiCredentialsEn, zh: aiCredentialsZh },
  'ai-models': { en: aiModelsEn, zh: aiModelsZh },
  'credentials': { en: credentialsEn, zh: credentialsZh },
  'dashboard': { en: dashboardEn, zh: dashboardZh },
  'executions': { en: executionsEn, zh: executionsZh },
  'instances': { en: instancesEn, zh: instancesZh },
  'mcp': { en: mcpEn, zh: mcpZh },
  'nodes': { en: nodesEn, zh: nodesZh },
  'objects': { en: objectsEn, zh: objectsZh },
  'projects': { en: projectsEn, zh: projectsZh },
  'settings': { en: settingsEn, zh: settingsZh },
  'shared': { en: sharedEn, zh: sharedZh },
  'tasks': { en: tasksEn, zh: tasksZh },
}
for (const [namespace, messages] of Object.entries(catalogs)) {
  i18n.addResourceBundle('en', namespace, messages.en)
  i18n.addResourceBundle('zh', namespace, messages.zh)
}
export { i18n, locale, statusLabel, startLanguageSync } from '@spear/web-ui/i18n/runtime'
export { useTranslation } from '@spear/web-ui/i18n/react'
