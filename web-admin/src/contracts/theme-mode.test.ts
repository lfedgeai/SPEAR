// Observe the public hook and the actual document / 从公共 Hook 及真实文档元素验证主题。
import { act, cleanup, renderHook } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { useSharedThemeMode } from '@spear/web-ui/theme-mode'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  localStorage.clear()
})

it('ignores old keys and persists explicit choices for a fresh mount', () => {
  localStorage.setItem('ADMIN_THEME', 'dark')
  localStorage.setItem('cw-theme', 'dark')
  const { result, unmount } = renderHook(() => useSharedThemeMode())
  expect(result.current.mode).toBe('light')
  expect(localStorage.getItem('SP_THEME')).toBeNull()
  act(() => result.current.setMode('dark'))
  expect(localStorage.getItem('SP_THEME')).toBe('dark')
  unmount()
  expect(renderHook(() => useSharedThemeMode()).result.current.mode).toBe('dark')
})

it('applies peer changes and clears without writing them back', () => {
  const { result } = renderHook(() => useSharedThemeMode())
  localStorage.setItem('SP_THEME', 'dark')
  const write = vi.spyOn(Storage.prototype, 'setItem')
  act(() => window.dispatchEvent(new StorageEvent('storage', { key: 'SP_THEME', storageArea: localStorage })))
  expect(result.current.mode).toBe('dark')
  expect(document.documentElement.style.colorScheme).toBe('dark')
  expect(document.documentElement.classList.contains('dark')).toBe(true)
  localStorage.clear()
  act(() => window.dispatchEvent(new StorageEvent('storage', { storageArea: localStorage })))
  expect(result.current.mode).toBe('light')
  expect(document.documentElement.classList.contains('dark')).toBe(false)
  expect(write).not.toHaveBeenCalled()
})
