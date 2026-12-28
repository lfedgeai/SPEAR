// Exercise real presentation components; mock only the browser clipboard boundary.
// 验证真实展示组件，仅替换浏览器剪贴板边界。
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ChatBubble } from './ChatBubble'
import { ChatHeader } from './ChatHeader'
import { ChatSidebar } from './ChatSidebar'
import { CopyIdentifier } from './CopyIdentifier'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'

let container: HTMLDivElement
let root: Root
const clipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  setLanguagePreference('en')
  container = document.createElement('div')
  document.body.appendChild(container)
  root = createRoot(container)
})
afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.unstubAllGlobals()
  if (clipboard) Object.defineProperty(navigator, 'clipboard', clipboard)
  else Reflect.deleteProperty(navigator, 'clipboard')
})
const render = (node: ReactNode) => act(() => root.render(node))

describe('Console presentation', () => {
  it('collapses only explicit system roles and preserves complete raw text', () => {
    const text = 'Connected <&>\nCommands: /help\n'
    render(<ChatBubble message={{ id: 'm', role: 'system', text, createdAt: 1 }} />)
    expect(container.querySelector('details')?.open).toBe(false)
    expect(container.querySelector('.cw-text')?.textContent).toBe(text)
    render(<ChatBubble message={{ id: 'm', role: 'assistant', text, createdAt: 1 }} />)
    expect(container.querySelector('details')).toBeNull()
    expect(container.querySelector('.cw-markdown p')?.textContent).toBe('Connected <&>\nCommands: /help')
  })

  it('formats assistant quotes, lists and inline code without formatting user prose', () => {
    const text = '> Run `cargo test`\n\n- **First**'
    render(<ChatBubble message={{ id: 'm', role: 'assistant', text, createdAt: 1 }} />)
    expect(container.querySelector('blockquote code')?.textContent).toBe('cargo test')
    expect(container.querySelector('ul li strong')?.textContent).toBe('First')
    render(<ChatBubble message={{ id: 'm', role: 'user', text, createdAt: 1 }} />)
    expect(container.querySelector('.cw-text')?.textContent).toBe(text)
    expect(container.querySelector('blockquote')).toBeNull()
  })

  it('renders a fence split across streaming updates and resumes prose after it', () => {
    const show = (text: string, streaming: boolean) => render(
      <ChatBubble message={{ id: 'm', role: 'assistant', text, streaming, createdAt: 1 }} />,
    )
    show('``', true)
    expect(container.querySelector('pre')).toBeNull()
    show('```ts\nconst x = 1', true)
    expect(container.querySelector('pre code')?.textContent).toBe('const x = 1\n')
    show('```ts\nconst x = 1\n```\n\nDone', false)
    expect(container.querySelector('.cw-codeLang')?.textContent).toBe('ts')
    expect(container.querySelector('pre code')?.textContent).toBe('const x = 1\n')
    expect(container.querySelector('.cw-markdown > p')?.textContent).toBe('Done')
  })

  it('keeps safe links and image descriptions without mounting embedded resources', () => {
    const text = '[ok](https://example.org) [blocked](data:text/plain,test) ![diagram](https://example.org/a.png) <iframe></iframe>'
    render(<ChatBubble message={{ id: 'm', role: 'assistant', text, createdAt: 1 }} />)
    expect(container.querySelector('img, iframe')).toBeNull()
    expect(Array.from(container.querySelectorAll('a'), a => a.getAttribute('href'))).toEqual(['https://example.org'])
    expect(container.querySelector('.cw-markdown p')?.textContent).toBe('ok blocked diagram ')
  })

  it('copies complete code including special characters and its trailing newline', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    // Clipboard output includes the final LF without any Markdown delimiters.
    // 剪贴板应保留末尾换行，不包含 Markdown 围栏。
    const code = 'print("<&>")\n'
    render(<ChatBubble message={{ id: 'm', role: 'assistant', text: '```python\n' + code + '```', createdAt: 1 }} />)
    expect(container.querySelector('code')?.textContent).toBe(code)
    await act(async () => container.querySelector('button')!.click())
    expect(writeText).toHaveBeenCalledExactlyOnceWith(code)
  })

  it('abbreviates long identifiers but copies the original value', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    const value = '123456789012345678901234'
    render(<CopyIdentifier value={value} />)
    expect(container.querySelector('button span')?.textContent).toBe(value)
    const long = value + '<&>\n'
    render(<CopyIdentifier value={long} />)
    expect(container.querySelector('button')?.title).toBe(long)
    expect(container.querySelector('button span')?.textContent).toBe('12345678…34<&>\n')
    await act(async () => container.querySelector('button')!.click())
    expect(writeText).toHaveBeenCalledExactlyOnceWith(long)
    expect(container.querySelector('[role="status"]')?.textContent).toBe('Copied')
    render(<CopyIdentifier value="different" />)
    expect(container.querySelector('[role="status"]')).toBeNull()
  })

  it.each(['unavailable', 'denied'])('offers complete selectable ID when clipboard is %s', async reason => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: reason === 'unavailable' ? undefined : { writeText: vi.fn().mockRejectedValue(new Error('denied')) },
    })
    const value = 'long-identifier-123456789012345<&>\n'
    render(<CopyIdentifier value={value} />)
    await act(async () => container.querySelector('button')!.click())
    expect(container.querySelector('[role="status"]')?.textContent).toBe('Copy failed. Select the identifier manually.')
    expect(container.querySelector('code')?.textContent).toBe(value)
  })

  it('keeps reconnect and details actions explicit while hiding raw header errors', () => {
    const onReconnect = vi.fn()
    const onToggleInspector = vi.fn()
    const props = {
      title: 'Original <&>', targetText: 'endpoint: test', status: 'disconnected' as const,
      error: 'raw secret-free diagnostic\n', hasActiveChat: true, inspectorOpen: false,
      onReconnect, onToggleInspector, onOpenConnect: vi.fn(), onDisconnect: vi.fn(),
    }
    render(<ChatHeader {...props} />)
    const buttons = Array.from(container.querySelectorAll('button'))
    act(() => buttons.find(b => b.textContent === 'Reconnect')!.click())
    expect(onReconnect).toHaveBeenCalledTimes(1)
    expect(container.querySelector('h1')?.textContent).toBe('Original <&>')
    expect(container.querySelector('.cw-error')).toBeNull()
    expect(container.querySelector('#console-details-toggle')?.getAttribute('aria-expanded')).toBe('false')
    act(() => buttons.find(b => b.textContent === 'Errors')!.click())
    expect(onToggleInspector).toHaveBeenCalledTimes(1)
    render(<ChatHeader {...props} inspectorOpen hasActiveChat={false} />)
    expect(container.querySelector('select')).not.toBeNull()
    expect(container.querySelector('.cw-connectionMenu')).toBeNull()
    expect(container.querySelector('#console-details-toggle')?.getAttribute('aria-expanded')).toBe('true')
  })

  it.each(['expanded', 'collapsed'] as const)('keeps independent conversation actions in %s navigation', mode => {
    const onSwitch = vi.fn(), onRename = vi.fn(), onDelete = vi.fn()
    render(<ChatSidebar mode={mode} appTitle="SPEAR" activeId="c"
      conversations={[{ id: 'c', title: 'Title', gatewayEndpoint: 'ep', taskId: 't',
        conn_status: 'connected', conn_error: '', messages: [], createdAt: 1 }]}
      onToggle={vi.fn()} onNewChat={vi.fn()} onOpenSettings={vi.fn()}
      onSwitch={onSwitch} onRename={onRename} onDelete={onDelete} />)
    expect(container.querySelector('button button')).toBeNull()
    const trigger = container.querySelector('.cw-convMenu > button') as HTMLButtonElement
    act(() => trigger.click())
    act(() => (container.querySelector('.cw-convActions button') as HTMLButtonElement).click())
    expect(onRename).toHaveBeenCalledExactlyOnceWith('c', 'Title')
    expect(container.querySelector('.cw-convActions')).toBeNull()
    act(() => trigger.click())
    act(() => (container.querySelectorAll('.cw-convActions button')[1] as HTMLButtonElement).click())
    expect(onDelete).toHaveBeenCalledExactlyOnceWith('c')
    expect(container.querySelector('.cw-convActions')).toBeNull()
    expect(onSwitch).not.toHaveBeenCalled()
    act(() => (container.querySelector('.cw-convSelect') as HTMLButtonElement).click())
    expect(onSwitch).toHaveBeenCalledExactlyOnceWith('c')
  })
})
