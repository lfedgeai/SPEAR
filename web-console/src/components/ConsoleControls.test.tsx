// Exercise native DOM events and shared button behavior without mocking components.
// 使用原生 DOM 事件验证共享按钮行为，不替换被测组件。
import { act, createRef, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ActionPopover } from './ActionPopover'
import { ConsoleButton } from './ConsoleButton'
import { ChatHeader } from './ChatHeader'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'

let container: HTMLDivElement
let root: Root
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  setLanguagePreference('en')
  container = document.createElement('div')
  document.body.append(container)
  root = createRoot(container)
})
afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})
const render = (node: ReactNode) => act(() => root.render(node))
const click = (element: Element) => act(() => (element as HTMLElement).click())
const trigger = () => container.querySelector('.test-popover > button') as HTMLButtonElement
const panel = () => container.querySelector('.test-panel')
const popup = (onSelect: () => void = vi.fn()) => (
  <ActionPopover label="Chat actions" trigger="More" className="test-popover" panelClassName="test-panel"
    actions={[{ label: 'Rename', onSelect }, { label: 'Delete', disabled: true, destructive: true, onSelect }]} />
)

describe('Console controls', () => {
  it.each(['default', 'sm', 'icon', 'icon-sm'] as const)('forwards native props and refs with %s density', size => {
    const ref = createRef<HTMLButtonElement>()
    const onClick = vi.fn()
    render(<ConsoleButton ref={ref} size={size} className="custom" aria-label="Action" disabled onClick={onClick}>Label</ConsoleButton>)
    expect(ref.current).toBe(container.querySelector('button'))
    expect(ref.current!.type).toBe('button')
    expect(ref.current!.classList.contains(`cw-control-${size}`)).toBe(true)
    expect(ref.current!.classList.contains('custom')).toBe(true)
    expect(ref.current!.getAttribute('aria-label')).toBe('Action')
    expect(ref.current!.textContent).toBe('Label')
    click(ref.current!)
    expect(onClick).not.toHaveBeenCalled()
    render(<ConsoleButton ref={ref} size={size} type="submit" onClick={onClick}>Label</ConsoleButton>)
    expect(ref.current!.type).toBe('submit')
    click(ref.current!)
    expect(onClick).toHaveBeenCalledTimes(1)
  })

  it.each(['pointerdown', 'click'])('dismisses on outside %s without swallowing the target action', event => {
    const outside = vi.fn()
    render(<>{popup()}<button onClick={outside}>Outside</button></>)
    expect(panel()).toBeNull()
    click(trigger())
    expect(trigger().getAttribute('aria-expanded')).toBe('true')
    expect(panel()!.id).toBe(trigger().getAttribute('aria-controls'))
    const target = container.lastElementChild!
    act(() => target.dispatchEvent(new MouseEvent(event, { bubbles: true })))
    expect(panel()).toBeNull()
    if (event === 'pointerdown') click(target)
    expect(outside).toHaveBeenCalledTimes(1)
  })

  it('keeps internal interactions and disabled actions open but closes after a single enabled action', () => {
    const onSelect = vi.fn()
    render(popup(onSelect))
    click(trigger())
    act(() => panel()!.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true })))
    click(panel()!)
    expect(panel()).not.toBeNull()
    click(panel()!.querySelectorAll('button')[1])
    expect(onSelect).not.toHaveBeenCalled()
    expect(panel()).not.toBeNull()
    click(panel()!.querySelector('button')!)
    expect(onSelect).toHaveBeenCalledTimes(1)
    expect(panel()).toBeNull()
    expect(document.activeElement).toBe(trigger())
  })

  it('returns focus on Escape without allowing a surrounding Escape handler to fire', () => {
    const parent = vi.fn()
    render(<div onKeyDown={parent}>{popup()}</div>)
    click(trigger())
    const item = panel()!.querySelector('button')!
    act(() => item.focus())
    act(() => item.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })))
    expect(panel()).toBeNull()
    expect(document.activeElement).toBe(trigger())
    expect(parent).not.toHaveBeenCalled()
  })

  it('closes when focus moves outside and lets the next popover open', () => {
    render(<>{popup()}<ActionPopover label="Second" trigger="Second" className="second" panelClassName="second-panel"
      actions={[{ label: 'Connect', onSelect: vi.fn() }]} /></>)
    click(trigger())
    act(() => panel()!.querySelector('button')!.focus())
    expect(panel()).not.toBeNull()
    const second = container.querySelector('.second > button') as HTMLButtonElement
    act(() => second.focus())
    expect(panel()).toBeNull()
    click(trigger())
    click(second)
    expect(panel()).toBeNull()
    expect(container.querySelector('.second-panel')).not.toBeNull()
  })

  it('does not steal focus from an action that opens an editor', () => {
    const input = createRef<HTMLInputElement>()
    render(<>{popup(() => input.current!.focus())}<input ref={input} /></>)
    click(trigger())
    click(panel()!.querySelector('button')!)
    expect(document.activeElement).toBe(input.current)
  })

  it('dismisses on viewport changes and removes its document listeners on unmount', () => {
    const add = vi.spyOn(document, 'addEventListener')
    const remove = vi.spyOn(document, 'removeEventListener')
    render(<>{popup()}<div className="unrelated-scroll" /></>)
    click(trigger())
    act(() => window.dispatchEvent(new Event('resize')))
    expect(panel()).toBeNull()
    click(trigger())
    act(() => container.querySelector('.unrelated-scroll')!.dispatchEvent(new Event('scroll')))
    expect(panel()).not.toBeNull()
    act(() => panel()!.dispatchEvent(new Event('scroll')))
    expect(panel()).not.toBeNull()
    act(() => document.dispatchEvent(new Event('scroll')))
    expect(panel()).toBeNull()
    click(trigger())
    const listeners = add.mock.calls.filter(([type]) => ['pointerdown', 'click', 'focusin', 'keydown', 'scroll'].includes(type))
    render(null)
    for (const args of listeners) expect(remove).toHaveBeenCalledWith(...args)
  })

  it('shares dismiss behavior with connection actions while respecting disconnected state', () => {
    const onOpenConnect = vi.fn(), onDisconnect = vi.fn()
    render(<ChatHeader title="Title" targetText="endpoint" status="disconnected" error="" hasActiveChat
      inspectorOpen={false} onToggleInspector={vi.fn()} onReconnect={vi.fn()}
      onOpenConnect={onOpenConnect} onDisconnect={onDisconnect} />)
    const connection = container.querySelector('.cw-connectionMenu > button')!
    click(connection)
    const actions = container.querySelectorAll('.cw-connectionActions button')
    click(actions[1])
    expect(onDisconnect).not.toHaveBeenCalled()
    expect(container.querySelector('.cw-connectionActions')).not.toBeNull()
    click(actions[0])
    expect(onOpenConnect).toHaveBeenCalledTimes(1)
    expect(container.querySelector('.cw-connectionActions')).toBeNull()
    click(connection)
    click(container.querySelector('#console-details-toggle')!)
    expect(container.querySelector('.cw-connectionActions')).toBeNull()
  })
})
