/** One browser-local typography preference for Admin and Console.
 * Admin 与 Console 共用一份浏览器本地字号偏好。 */
export const FONT_SIZE_KEY = 'SP_FONT_SIZE'
export type FontSize = 'small' | 'standard' | 'large' | 'extra-large'

const scales: Record<FontSize, string> = {
  small: '87.5%',
  standard: '100%',
  large: '112.5%',
  'extra-large': '125%',
}

export function parseFontSize(value: string | null): FontSize {
  return value === 'small' || value === 'large' || value === 'extra-large'
    ? value
    : 'standard'
}

function readFontSize(): FontSize {
  try {
    return parseFontSize(localStorage.getItem(FONT_SIZE_KEY))
  } catch {
    return 'standard'
  }
}

let preference = readFontSize()
const listeners = new Set<() => void>()

export function getFontSize() {
  return preference
}

export function subscribeFontSize(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

function applyFontSize(next: FontSize) {
  preference = next
  // Percentages preserve the browser's default font size and native zoom.
  // 百分比保留浏览器默认字号与原生缩放能力。
  document.documentElement.style.fontSize = scales[next]
  for (const listener of listeners) listener()
}

export function setFontSize(next: FontSize) {
  try {
    localStorage.setItem(FONT_SIZE_KEY, next)
  } catch {
    // Storage restrictions must not prevent the current page from updating.
    // 存储受限时仍允许当前页面立即更新。
  }
  applyFontSize(next)
}

/** Start before React mounts; the entry point owns cleanup for HMR.
 * React 挂载前初始化，由应用入口管理热更新时的清理。 */
export function startFontSizeSync() {
  const onStorage = (event: StorageEvent) => {
    if (event.key !== FONT_SIZE_KEY && event.key !== null) return
    try {
      if (event.storageArea !== null && event.storageArea !== localStorage) return
    } catch {
      // Keep the current value when storage access is revoked.
      // 存储权限被撤销时保留当前值。
      return
    }
    applyFontSize(event.key === null ? 'standard' : parseFontSize(event.newValue))
  }
  applyFontSize(readFontSize())
  window.addEventListener('storage', onStorage)
  return () => window.removeEventListener('storage', onStorage)
}
