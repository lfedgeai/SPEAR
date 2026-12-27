import { useEffect, useState } from 'react'

export type ThemeMode = 'light' | 'dark'

const THEME_KEY = 'SP_THEME'

function isThemeMode(value: string | null): value is ThemeMode {
  return value === 'light' || value === 'dark'
}

function resolveInitialThemeMode(defaultMode: ThemeMode): ThemeMode {
  try {
    const value = window.localStorage.getItem(THEME_KEY)
    return isThemeMode(value) ? value : defaultMode
  } catch {
    return defaultMode
  }
}

function applyThemeMode(mode: ThemeMode) {
  const root = document.documentElement
  root.dataset.theme = mode
  root.classList.toggle('dark', mode === 'dark')
  root.classList.toggle('light', mode === 'light')
  root.style.colorScheme = mode
}

/**
 * Shared theme mode hook for Admin and Console.
 * Admin 与 Console 共用的主题模式 Hook。
 */
export function useSharedThemeMode(defaultMode: ThemeMode = 'light') {
  const [mode, update] = useState<ThemeMode>(() => resolveInitialThemeMode(defaultMode))

  useEffect(() => {
    // Read the latest value; never echo remote changes back into storage.
    // 读取最新值，不将其他标签页的变化回写到存储。
    const sync = (event: StorageEvent) => {
      if (event.key === THEME_KEY || event.key === null) update(resolveInitialThemeMode(defaultMode))
    }
    window.addEventListener('storage', sync)
    update(resolveInitialThemeMode(defaultMode))
    return () => window.removeEventListener('storage', sync)
  }, [defaultMode])

  useEffect(() => applyThemeMode(mode), [mode])

  function setMode(next: ThemeMode) {
    update(next)
    try {
      window.localStorage.setItem(THEME_KEY, next)
    } catch {
      // Keep the current tab usable without storage / 存储不可用时仍更新当前页。
    }
  }

  return { mode, setMode }
}
