/** Zero is data; invalid or incomplete counts are not.
 * 零是有效数据；无效或不完整的计数不是。 */
import { describe, expect, it } from 'vitest'
import { completeDistribution, formatCount, percentage, validCount } from './dashboardModel'

describe('dashboard model', () => {
  it('rejects missing and invalid values without inventing zero', () => {
    for (const value of [null, undefined, NaN, Infinity, -1, 1.5, '0', Number.MAX_SAFE_INTEGER + 1]) {
      expect(validCount(value)).toBeNull()
      expect(formatCount(value)).toBe('-')
    }
    expect(formatCount(0)).toBe('0')
    expect(formatCount(1234)).toBe('1,234')
  })
  it('requires a complete exclusive distribution', () => {
    const segments = [{ label: 'A', color: '#000', count: 3 }, { label: 'B', color: '#fff', count: 1 }]
    expect(completeDistribution(4, segments)).toBe(true)
    expect(completeDistribution(5, segments)).toBe(false)
    expect(completeDistribution(null, [])).toBe(false)
    expect(completeDistribution(0, [])).toBe(true)
    expect(completeDistribution(0, [{ ...segments[0], count: -1 }])).toBe(false)
  })
  it('does not calculate percentages for empty or invalid totals', () => {
    expect(percentage(3, 4)).toBe('75.0%')
    expect(percentage(0, 4)).toBe('0.0%')
    for (const [count, total] of [[0, 0], [5, 4], [-1, 4], [1, NaN]]) {
      expect(percentage(count, total)).toBeNull()
    }
  })
})
