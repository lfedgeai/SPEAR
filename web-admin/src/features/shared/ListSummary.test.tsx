/** Exercise real summary markup and locale changes, without mocking presentation.
 * 使用真实概况标记和语言切换，不模拟展示组件。 */
import { act, cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'
import { ListSummary } from './ListSummary'

beforeEach(() => setLanguagePreference('en'))
afterEach(() => { cleanup(); setLanguagePreference('en') })

describe('ListSummary', () => {
  it('renders compact semantic metrics with real zero and neutral disabled status', () => {
    render(<ListSummary total={1200} scope="All credentials" metrics={[
      { id: 'disabled', label: 'Disabled', value: 0, tone: 'neutral' },
    ]} />)
    const summary = screen.getByLabelText('Resource summary')
    expect(summary.tagName).toBe('DL')
    expect(within(summary).getByText('1,200').tagName).toBe('DD')
    expect(within(summary).getByText('0').tagName).toBe('DD')
    expect(within(summary).queryByRole('button')).toBeNull()
    expect(within(summary).getByText('Disabled').querySelector('span')?.className)
      .toBe('h-1.5 w-1.5 rounded-full bg-[hsl(var(--muted-foreground))]')
  })

  it.each([undefined, null, -1, NaN, Infinity, 1.5])('keeps unavailable count %s distinct from zero', value => {
    render(<ListSummary total={value} scope="All nodes" />)
    expect(screen.getByLabelText('Statistics unavailable').textContent).toBe('-')
    expect(screen.queryByText('0')).toBeNull()
  })

  it('hides retained counts during failure and shows loading separately', () => {
    const { rerender } = render(<ListSummary total={8} scope="All nodes" loading />)
    expect(screen.getByLabelText('Loading count').textContent).toBe('...')
    expect(screen.getByLabelText('Resource summary').getAttribute('aria-busy')).toBe('true')
    rerender(<ListSummary total={8} scope="All nodes" error />)
    expect(screen.getByLabelText('Statistics unavailable').textContent).toBe('-')
    expect(screen.queryByText('8')).toBeNull()
    expect(screen.getByText('Statistics unavailable')).toBeTruthy()
  })

  it('switches shared labels immediately while retaining the supplied count', () => {
    render(<ListSummary total={42} scope="Scope <&>" />)
    act(() => setLanguagePreference('zh'))
    expect(screen.getByLabelText('资源概况').querySelector('dt')?.textContent).toBe('总计')
    expect(screen.getByText('42').textContent).toBe('42')
    expect(screen.getByText('Scope <&>').textContent).toBe('Scope <&>')
  })
})
