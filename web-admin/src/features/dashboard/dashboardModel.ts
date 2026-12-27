// Format display values with the selected UI locale.
// 使用所选界面语言格式化展示值。
import { locale } from '../../i18n'
/** Presentation rules shared by cards, charts and tests.
 * 卡片、图表与测试共享的展示规则。 */
export type Segment = { label: string; count: number; color: string; detail?: string; inspect?: () => void; expanded?: boolean }
export const colors = {
  healthy: '#299f77', warning: '#dca443', offline: '#dc777e',
  terminating: '#819ab9', unknown: '#a6b1c2', builtin: '#a78bca', external: '#607491',
}

export function validCount(value: unknown): number | null {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null
}

export function formatCount(value: unknown): string {
  const count = validCount(value)
  return count === null ? '-' : count.toLocaleString(locale())
}

export function percentage(count: number, total: number): string | null {
  if (validCount(count) === null || validCount(total) === null || total === 0 || count > total) return null
  return new Intl.NumberFormat(locale(), {
    style: 'percent', minimumFractionDigits: 1, maximumFractionDigits: 1,
  }).format(count / total)
}

/** Refuse incomplete distributions instead of drawing a misleading full ring.
 * 拒绝不完整分布，避免画出误导性的满环。 */
export function completeDistribution(total: unknown, segments: Segment[]): boolean {
  return validCount(total) !== null
    && segments.every((segment) => validCount(segment.count) !== null)
    && segments.reduce((sum, segment) => sum + segment.count, 0) === total
}
