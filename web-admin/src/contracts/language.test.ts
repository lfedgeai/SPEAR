/** Preference contracts are independent of the rendering framework.
 * 偏好契约独立于渲染框架。 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import { LANGUAGE_KEY, parsePreference, readPreference, resolveLanguage } from '@spear/web-ui/i18n/language'
import {
  getPreference, i18n, locale, setLanguagePreference, startLanguageSync,
  statusLabel, subscribePreference,
} from '@spear/web-ui/i18n/runtime'

afterEach(() => {
  vi.restoreAllMocks()
  localStorage.clear()
  setLanguagePreference('en')
})

describe('language preference', () => {
  it('honors explicit choices and browser priority with English fallback', () => {
    expect(resolveLanguage('en', ['zh-CN'])).toBe('en')
    expect(resolveLanguage('zh', ['en-US'])).toBe('zh')
    expect(resolveLanguage('auto', ['fr-FR', 'ZH-TW', 'en-US'])).toBe('zh')
    expect(resolveLanguage('auto', ['en-GB', 'zh-CN'])).toBe('en')
    expect(resolveLanguage('auto', ['fr-FR'])).toBe('en')
    expect(resolveLanguage('auto', [])).toBe('en')
    expect(parsePreference('invalid')).toBe('auto')
    expect(parsePreference(null)).toBe('auto')
  })

  it('survives blocked storage while switching in memory', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('blocked') })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked') })
    expect(readPreference()).toBe('auto')
    setLanguagePreference('zh')
    expect(getPreference()).toBe('zh')
    expect(i18n.resolvedLanguage).toBe('zh')
  })

  it('persists preferences and unsubscribes same-page listeners', () => {
    const changed = vi.fn()
    const stop = subscribePreference(changed)
    setLanguagePreference('zh')
    expect(localStorage.getItem(LANGUAGE_KEY)).toBe('zh')
    expect(changed).toHaveBeenCalledTimes(1)
    stop()
    setLanguagePreference('en')
    expect(changed).toHaveBeenCalledTimes(1)
  })

  it('synchronizes storage, clear and browser changes without leaking listeners', () => {
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['zh-CN'])
    localStorage.setItem(LANGUAGE_KEY, 'en')
    const stop = startLanguageSync('admin')
    expect(document.documentElement.lang).toBe('en')
    window.dispatchEvent(new StorageEvent('storage', { key: LANGUAGE_KEY, newValue: 'zh', storageArea: sessionStorage }))
    expect(getPreference()).toBe('en')
    window.dispatchEvent(new StorageEvent('storage', { key: 'OTHER', newValue: 'zh' }))
    expect(getPreference()).toBe('en')
    window.dispatchEvent(new StorageEvent('storage', { key: LANGUAGE_KEY, newValue: 'zh', storageArea: localStorage }))
    expect(document.documentElement.lang).toBe('zh-CN')
    expect(document.title).toBe('SPEAR 管理台')
    window.dispatchEvent(new StorageEvent('storage', { key: null }))
    expect(getPreference()).toBe('auto')
    vi.spyOn(navigator, 'languages', 'get').mockReturnValue(['en-US'])
    window.dispatchEvent(new Event('languagechange'))
    expect(i18n.resolvedLanguage).toBe('en')
    setLanguagePreference('zh')
    window.dispatchEvent(new Event('languagechange'))
    expect(i18n.resolvedLanguage).toBe('zh')
    stop()
    window.dispatchEvent(new StorageEvent('storage', { key: LANGUAGE_KEY, newValue: 'en' }))
    expect(getPreference()).toBe('zh')
  })

  it('localizes known status and metadata without changing unknown server values', () => {
    setLanguagePreference('zh')
    const stop = startLanguageSync('console')
    expect(document.title).toBe('SPEAR 控制台')
    expect(locale()).toBe('zh-CN')
    expect(statusLabel('RUNNING')).toBe('运行中')
    expect(statusLabel('Vendor<&>State')).toBe('Vendor<&>State')
    stop()
  })
})
