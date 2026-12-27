/** Test browser boundaries without replacing preference logic.
 * 仅模拟浏览器边界，不替换偏好逻辑。 */
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  FONT_SIZE_KEY, getFontSize, parseFontSize, setFontSize,
  startFontSizeSync, subscribeFontSize,
} from '@spear/web-ui/font-size'

afterEach(() => {
  vi.restoreAllMocks()
  setFontSize('standard')
  localStorage.clear()
  document.documentElement.style.removeProperty('font-size')
})

describe('shared font size', () => {
  it('accepts only the four named sizes and defaults invalid stored values', () => {
    for (const size of ['small', 'standard', 'large', 'extra-large'] as const) {
      expect(parseFontSize(size)).toBe(size)
    }
    for (const value of [null, '', '125', 'constructor', 'toString', 'large\n']) {
      expect(parseFontSize(value)).toBe('standard')
    }
  })

  it('restores each stored size before rendering without rewriting storage', () => {
    const choices = [
      ['small', '87.5%'], ['standard', '100%'],
      ['large', '112.5%'], ['extra-large', '125%'],
    ] as const
    for (const [size, scale] of choices) {
      localStorage.setItem(FONT_SIZE_KEY, size)
      const write = vi.spyOn(Storage.prototype, 'setItem')
      const stop = startFontSizeSync()
      expect(getFontSize()).toBe(size)
      expect(document.documentElement.style.fontSize).toBe(scale)
      expect(write).not.toHaveBeenCalled()
      stop()
      write.mockRestore()
    }
  })

  it('persists changes, notifies same-page consumers and releases subscriptions', () => {
    const notify = vi.fn()
    const unsubscribe = subscribeFontSize(notify)
    setFontSize('large')
    expect(localStorage.getItem(FONT_SIZE_KEY)).toBe('large')
    expect(document.documentElement.style.fontSize).toBe('112.5%')
    expect(notify).toHaveBeenCalledTimes(1)
    unsubscribe()
    setFontSize('standard')
    expect(notify).toHaveBeenCalledTimes(1)
    expect(localStorage.getItem(FONT_SIZE_KEY)).toBe('standard')
    expect(document.documentElement.style.fontSize).toBe('100%')
  })

  it('keeps the page usable when reading or writing storage is blocked', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('blocked') })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked') })
    const stop = startFontSizeSync()
    expect(getFontSize()).toBe('standard')
    setFontSize('extra-large')
    expect(getFontSize()).toBe('extra-large')
    expect(document.documentElement.style.fontSize).toBe('125%')
    stop()
  })

  it('synchronizes local storage changes, removal and clear without write-back loops', () => {
    const stop = startFontSizeSync()
    const write = vi.spyOn(Storage.prototype, 'setItem')
    const dispatch = (key: string | null, newValue: string | null, storageArea: Storage | null = localStorage) =>
      window.dispatchEvent(new StorageEvent('storage', { key, newValue, storageArea }))
    dispatch(FONT_SIZE_KEY, 'large', sessionStorage)
    dispatch('OTHER', 'large')
    expect(getFontSize()).toBe('standard')
    dispatch(FONT_SIZE_KEY, 'extra-large')
    expect(getFontSize()).toBe('extra-large')
    expect(document.documentElement.style.fontSize).toBe('125%')
    dispatch(FONT_SIZE_KEY, 'invalid')
    expect(getFontSize()).toBe('standard')
    dispatch(FONT_SIZE_KEY, 'small')
    dispatch(FONT_SIZE_KEY, null)
    expect(document.documentElement.style.fontSize).toBe('100%')
    dispatch(FONT_SIZE_KEY, 'large')
    dispatch(null, null)
    expect(getFontSize()).toBe('standard')
    expect(write).not.toHaveBeenCalled()
    stop()
    dispatch(FONT_SIZE_KEY, 'small')
    expect(getFontSize()).toBe('standard')
  })

  it('tolerates revoked storage access and cleans up entry-point listeners', () => {
    const add = vi.spyOn(window, 'addEventListener')
    const remove = vi.spyOn(window, 'removeEventListener')
    const stop = startFontSizeSync()
    const storage = localStorage
    setFontSize('large')
    vi.spyOn(window, 'localStorage', 'get').mockImplementation(() => { throw new Error('revoked') })
    window.dispatchEvent(new StorageEvent('storage', {
      key: FONT_SIZE_KEY, newValue: 'small', storageArea: storage,
    }))
    expect(getFontSize()).toBe('large')
    stop()
    expect(remove).toHaveBeenCalledWith('storage', add.mock.calls.find(([type]) => type === 'storage')![1])
  })
})
