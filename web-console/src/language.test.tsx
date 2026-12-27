/** Keep the real App, store and connection hook; replace only browser transport.
 * 保留真实 App、存储和连接 hook，仅替换浏览器传输边界。 */
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import App from './App'
import { setLanguagePreference } from '@spear/web-ui/i18n/runtime'
import { FONT_SIZE_KEY, setFontSize, startFontSizeSync } from '@spear/web-ui/font-size'
import { encodeSsfV1Frame, SsfMsgType } from './ssf'

class TestSocket {
  static OPEN = 1
  static CONNECTING = 0
  static instances: TestSocket[] = []
  readyState = 0
  binaryType = ''
  onopen?: () => void
  onmessage?: (event: { data: Uint8Array }) => void
  onclose?: (event: { code: number; reason: string; wasClean: boolean }) => void
  url: string
  send = vi.fn()
  close = vi.fn()
  constructor(url: string) { this.url = url; TestSocket.instances.push(this) }
}
let root: Root
let container: HTMLDivElement
let stopFontSizeSync: () => void
const scrollDescriptor = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollIntoView')
beforeEach(() => {
  localStorage.clear()
  setLanguagePreference('en')
  setFontSize('standard')
  stopFontSizeSync = startFontSizeSync()
  TestSocket.instances = []
  vi.stubGlobal('WebSocket', TestSocket)
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('test transport offline')))
  Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: vi.fn() })
  container = document.createElement('div')
  document.body.appendChild(container)
  root = createRoot(container)
})
afterEach(() => {
  act(() => root.unmount())
  container.remove()
  stopFontSizeSync()
  setFontSize('standard')
  setLanguagePreference('en')
  vi.unstubAllGlobals()
  if (scrollDescriptor) Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', scrollDescriptor)
  else Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView')
})
function changeLanguage(select: HTMLSelectElement, value: string) {
  act(() => {
    select.value = value
    select.dispatchEvent(new Event('change', { bubbles: true }))
  })
}

describe('console language integration', () => {
  // Details are an on-demand view, not a new connection lifecycle.
  // 详情是按需展示视图，不应建立新的连接生命周期。
  it('opens details on demand without losing drafts and reconnects the retained endpoint', async () => {
    localStorage.setItem('spear.console.v1.conversations', JSON.stringify([{
      id: 'details-chat', title: 'Original', taskId: 'task-1', gatewayEndpoint: 'endpoint-original',
      conn_status: 'disconnected', conn_error: '', createdAt: 1, messages: [],
    }]))
    localStorage.setItem('spear.console.v1.activeId', 'details-chat')
    await act(async () => root.render(<App />))
    expect(container.querySelector('#console-inspector')).toBeNull()
    expect(fetch).not.toHaveBeenCalled()
    const socket = TestSocket.instances[0]
    act(() => { socket.readyState = 1; socket.onopen?.() })
    const input = container.querySelector('textarea')!
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, 'draft <&>\n')
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
    const toggle = container.querySelector<HTMLButtonElement>('#console-details-toggle')!
    await act(async () => toggle.click())
    expect(container.querySelector('#console-inspector')).not.toBeNull()
    expect(fetch).toHaveBeenCalledTimes(2)
    expect(TestSocket.instances).toHaveLength(1)
    expect(socket.close).not.toHaveBeenCalled()
    act(() => container.querySelector('#console-inspector')!.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
    ))
    expect(container.querySelector('#console-inspector')).toBeNull()
    expect(document.activeElement).toBe(toggle)
    expect(input.value).toBe('draft <&>\n')
    act(() => socket.onclose?.({ code: 1011, reason: 'backend <&>', wasClean: false }))
    expect(TestSocket.instances).toHaveLength(1)
    const reconnect = Array.from(container.querySelectorAll('button')).find(b => b.textContent === 'Reconnect')!
    await act(async () => reconnect.click())
    expect(TestSocket.instances).toHaveLength(2)
    expect(TestSocket.instances[1].url).toBe(socket.url)
    expect(input.value).toBe('draft <&>\n')
    expect(JSON.parse(localStorage.getItem('spear.console.v1.conversations')!)[0].id).toBe('details-chat')
  })

  it('offers language selection without an active conversation', () => {
    act(() => root.render(<App />))
    const select = container.querySelector('select')!
    changeLanguage(select, 'zh')
    expect(select.value).toBe('zh')
    expect(container.querySelector('textarea')?.disabled).toBe(true)
    expect(TestSocket.instances).toHaveLength(0)
  })

  it('preserves the socket, stream, draft and user content across both selectors', async () => {
    localStorage.setItem('spear.console.v1.conversations', JSON.stringify([{
      id: 'conv-language', title: 'User <&> title', taskId: 'task-1',
      gatewayEndpoint: 'endpoint-original', conn_status: 'disconnected',
      conn_error: '', createdAt: 1,
      messages: [{ id: 'message-1', role: 'user', text: 'Original 用户 <&>', createdAt: 1 }],
    }]))
    localStorage.setItem('spear.console.v1.activeId', 'conv-language')
    await act(async () => root.render(<App />))
    expect(TestSocket.instances).toHaveLength(1)
    const socket = TestSocket.instances[0]
    act(() => { socket.readyState = 1; socket.onopen?.() })
    const input = container.querySelector('textarea')!
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, 'draft <&> 草稿')
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
    changeLanguage(container.querySelector('select')!, 'zh')
    expect(container.querySelector('textarea')).toBe(input)
    expect(input.value).toBe('draft <&> 草稿')
    expect(TestSocket.instances).toHaveLength(1)
    expect(socket.close).not.toHaveBeenCalled()
    act(() => (container.querySelector('.cw-btnSidebarSettings') as HTMLButtonElement).click())
    const selectors = container.querySelectorAll<HTMLSelectElement>('select[aria-label$=" / Language"]')
    expect(selectors).toHaveLength(2)
    expect(selectors[1].value).toBe('zh')
    changeLanguage(selectors[1], 'en')
    expect(selectors[0].value).toBe('en')
    // Typography updates must preserve the live connection and draft, like language.
    // 字号更新与语言更新一样，必须保留活动连接和草稿。
    const fontSize = Array.from(container.querySelectorAll('select'))
      .find(select => select.querySelector('option[value="extra-large"]'))!
    changeLanguage(fontSize, 'extra-large')
    expect(document.documentElement.style.fontSize).toBe('125%')
    expect(localStorage.getItem(FONT_SIZE_KEY)).toBe('extra-large')
    act(() => window.dispatchEvent(new StorageEvent('storage', {
      key: FONT_SIZE_KEY, newValue: 'large', storageArea: localStorage,
    })))
    expect(fontSize.value).toBe('large')
    expect(document.documentElement.style.fontSize).toBe('112.5%')
    expect(container.querySelector('textarea')).toBe(input)
    const frame = encodeSsfV1Frame({
      streamId: 1, msgType: SsfMsgType.DATA, seq: 1n,
      meta: new TextEncoder().encode('{"v":1}'), data: new TextEncoder().encode('Streaming 原文'),
    })
    await act(async () => socket.onmessage?.({ data: frame }))
    const saved = JSON.parse(localStorage.getItem('spear.console.v1.conversations')!)
    expect(saved[0].title).toBe('User <&> title')
    expect(saved[0].messages[0].text).toBe('Original 用户 <&>')
    expect(saved[0].messages.at(-1).text).toBe('Streaming 原文')
    expect(saved[0].messages.at(-1).streaming).toBe(true)
    expect(input.value).toBe('draft <&> 草稿')
    expect(TestSocket.instances).toHaveLength(1)
    expect(socket.close).not.toHaveBeenCalled()
  })
})
