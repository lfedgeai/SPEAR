// Adapt the shared preference to Console settings / 将共享偏好映射到 Console 设置。
import {
  useSharedThemeMode,
  type ThemeMode,
} from '@spear/web-ui/theme-mode'

export type Theme = ThemeMode

export function useTheme() {
  const { mode: theme, setMode: setTheme } = useSharedThemeMode('light')

  return { theme, setTheme }
}
