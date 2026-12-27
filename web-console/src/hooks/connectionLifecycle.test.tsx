// Exercise the real hook and SSF client; replace only the browser transport.
// 使用真实 hook 和 SSF 客户端，仅替换浏览器传输。
import { act, useLayoutEffect } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import { createConversation, type Conversation } from '../models/conversation'
import { decodeSsfV1Frame, encodeSsfV1Frame, SsfMsgType } from '../ssf'
import { useSpearConnection } from './useSpearConnection'

class Socket {
  static OPEN = 1
  static CONNECTING = 0
  static opened: Socket[] = []
  readyState = 0
  onopen: (() => void) | null = null
  onmessage: ((ev: MessageEvent) => Promise<void>) | null = null
  onclose: ((ev: CloseEvent) => void) | null = null
  onerror: ((ev: Event) => void) | null = null
  close = vi.fn(() => { this.readyState = 3 })
  send = vi.fn<(data: Uint8Array) => void>()
  readonly protocol: string
  constructor(url: string, protocol: string) {
    this.protocol = protocol
    if (url.endsWith('/invalid/ws')) throw new Error('invalid socket')
    Socket.opened.push(this)
  }
  open() { this.readyState = Socket.OPEN; this.onopen?.() }
  frame(type: number, text = '', streamId = 1) {
    const data = encodeSsfV1Frame({ streamId, msgType: type, seq: 1n, data: new TextEncoder().encode(text) })
    return this.onmessage?.(new MessageEvent('message', { data }))
  }
}

let root: Root | undefined
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('WebSocket', Socket)
  Socket.opened = []
})
afterEach(() => {
  act(() => root?.unmount())
  root = undefined
  vi.unstubAllGlobals()
})

function mount() {
  const state: Record<string, Conversation> = { a: createConversation(), b: createConversation() }
  const queued: Array<() => void> = []
  // React is allowed to defer functional updates past receipt of the next frame.
  // React 允许将函数式更新推迟到收到下一帧之后。
  const update = (id: string, fn: (c: Conversation) => Conversation) => {
    queued.push(() => { state[id] = fn(state[id]) })
  }
  let api!: ReturnType<typeof useSpearConnection>
  function Probe() {
    const connection = useSpearConnection({
      getVoiceConfig: () => ({ sampleRateHz: 16000, channels: 1, chunkMs: 300 }),
      updateConversation: update,
      patchConversation: (id, patch) => update(id, c => ({ ...c, ...patch })),
    })
    useLayoutEffect(() => { api = connection })
    return null
  }
  root = createRoot(document.createElement('div'))
  act(() => root!.render(<Probe />))
  return { api, state, flush: () => queued.splice(0).forEach(fn => fn()),
    connect: (id: string, endpoint = 'chat') => api.connectTo(id, { kind: 'endpoint', gatewayEndpoint: endpoint }) }
}

it('routes interleaved frames to their own session and captures the turn before deferred updates', async () => {
  const h = mount()
  await h.connect('a'); await h.connect('b')
  const [a, b] = Socket.opened
  a.open(); b.open()
  expect(a.protocol).toBe('ssf.v1')
  expect(a.send.mock.calls.map(([data]) => decodeSsfV1Frame(data).streamId)).toEqual([1, 2])
  expect(h.api.sendUserText('a', 'one')).toBe(true)
  expect(h.api.sendUserText('a', 'overlap')).toBe(false)
  expect(h.api.sendUserText('b', 'other')).toBe(true)
  await a.frame(SsfMsgType.DATA, 'first')
  await a.frame(SsfMsgType.COMMIT)
  expect(h.api.sendUserText('a', 'two')).toBe(true)
  await b.frame(SsfMsgType.DATA, 'separate')
  await a.frame(SsfMsgType.DATA, 'second')
  h.flush()
  expect(h.state.a.messages.map(m => [m.text, !!m.streaming])).toEqual([
    ['one', false], ['first', false], ['two', false], ['second', true],
  ])
  expect(h.state.b.messages.map(m => m.text)).toEqual(['other', 'separate'])
})

it('ignores a replaced connect rejection and late data after intentional disconnect', async () => {
  const h = mount()
  const failed = h.connect('a', 'invalid')
  await h.connect('a')
  const [socket] = Socket.opened
  socket.open()
  await failed
  h.flush()
  expect(h.state.a.conn_status).toBe('connected')
  expect(h.state.a.conn_error).toBe('')
  const late = socket.frame(SsfMsgType.DATA, 'late')
  h.api.disconnectConversation('a')
  await late
  h.flush()
  expect(h.state.a.messages).toEqual([])
  expect(h.state.a.conn_error).toBe('')
  expect(h.state.a.conn_status).toBe('disconnected')
  expect(socket.onclose).toBeNull()
  expect(socket.close).toHaveBeenCalledOnce()
})

it('records an unexpected close only for its session and releases surviving sockets on unmount', async () => {
  const h = mount()
  await h.connect('a'); await h.connect('b')
  const [a, b] = Socket.opened
  a.open(); b.open()
  h.api.sendUserText('a', 'question')
  a.readyState = 3
  a.onclose!(new CloseEvent('close', { code: 1011, reason: 'backend unavailable' }))
  h.flush()
  expect(h.state.a.conn_error).toBe('websocket disconnected (code 1011): backend unavailable')
  expect(h.state.a.messages[h.state.a.messages.length - 1].streaming).toBe(false)
  expect(h.api.getClient('a')).toBeUndefined()
  expect(h.state.b.conn_status).toBe('connected')
  act(() => root!.unmount())
  root = undefined
  expect(b.close).toHaveBeenCalledOnce()
  expect([b.onopen, b.onmessage, b.onclose, b.onerror]).toEqual([null, null, null, null])
})

it('retires a partially sent turn without leaving a pending reply', async () => {
  const h = mount()
  await h.connect('a')
  const [socket] = Socket.opened
  socket.open()
  socket.send.mockImplementationOnce(() => {}).mockImplementationOnce(() => { throw new Error('send failed') })
  expect(h.api.sendUserText('a', 'keep this draft')).toBe(false)
  h.flush()
  expect(h.state.a.messages).toEqual([])
  expect(h.state.a.conn_error).toBe('send failed')
  expect(h.api.getClient('a')).toBeUndefined()
  await h.connect('a')
  Socket.opened[1].open()
  expect(h.api.sendUserText('a', 'retry')).toBe(true)
})

it('rejects a blank endpoint and disconnected sends without creating a turn', async () => {
  const h = mount()
  await h.connect('a', '  ')
  h.flush()
  expect(Socket.opened).toHaveLength(0)
  expect(h.state.a.conn_error).toBe(i18n.t('console:message_no_endpoint_selected'))
  expect(h.api.sendUserText('a', 'draft')).toBe(false)
  h.flush()
  expect(h.state.a.conn_error).toBe(i18n.t('console:message_not_connected'))
  expect(h.state.a.messages).toEqual([])
})

it('releases a failed connection so the same conversation can retry', async () => {
  const h = mount()
  await h.connect('a', 'invalid')
  h.flush()
  expect(h.api.getClient('a')).toBeUndefined()
  expect(h.state.a.conn_status).toBe('disconnected')
  expect(h.state.a.conn_error).toBe('invalid socket')
  await h.connect('a')
  Socket.opened[0].open()
  h.flush()
  expect(h.api.isConnected('a')).toBe(true)
  expect(h.state.a.conn_error).toBe('')
  expect(h.api.sendUserText('a', 'retry')).toBe(true)
})

it('isolates queued frames and socket errors across a reconnect', async () => {
  const h = mount()
  await h.connect('a')
  const [old] = Socket.opened
  old.open()
  // Reconnect before asynchronous frame decoding resumes. / 在异步解帧恢复前替换连接。
  const late = old.frame(SsfMsgType.DATA, 'obsolete')
  const staleError = old.onerror!
  await h.connect('a')
  const current = Socket.opened[1]
  current.open()
  staleError(new Event('error'))
  await late
  await current.frame(SsfMsgType.DATA, 'unrelated', 3)
  await current.frame(SsfMsgType.DATA, '')
  h.flush()
  expect(h.state.a.messages).toEqual([])
  expect(h.state.a.conn_error).toBe('')
  current.onerror!(new Event('error'))
  h.flush()
  expect(h.state.a.conn_error).toBe('websocket error')
  expect(h.state.b.conn_error).toBe('')
})
