// Spear user stream client (browser).
// Spear 用户流客户端（浏览器）。

import { decodeSsfV1Frame, encodeSsfV1Frame, SsfMsgType } from './ssf'

type AutoOpenStream = {
  streamId: number
  meta: unknown
}

type SpearStreamClientCallbacks = {
  onOpen?: () => void
  onClose?: (ev: CloseEvent) => void
  onError?: (ev: Event) => void
  onFrame?: (frame: { streamId: number; msgType: number; data: Uint8Array; meta: Uint8Array }) => void
}

export function sameOriginWebSocketUrl(path: string): string {
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
  return new URL(path, `${protocol}//${window.location.host}`).toString()
}

export class SpearStreamClient {
  private ws: WebSocket | null = null
  private seq: bigint = 1n
  private callbacks: SpearStreamClientCallbacks

  constructor(callbacks: SpearStreamClientCallbacks) {
    this.callbacks = callbacks
  }

  isConnected(): boolean {
    return this.ws?.readyState === WebSocket.OPEN
  }

  disconnect(): void {
    const ws = this.ws
    this.ws = null
    if (!ws) return
    // Release this socket's listeners before close can notify a replacement owner.
    // 先解绑当前套接字的监听，避免关闭事件通知替代连接。
    ws.onopen = ws.onclose = ws.onerror = ws.onmessage = null
    if (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING) {
      ws.close()
    }
  }

  async connect(wsUrl: string, options?: { subprotocol?: string; autoOpenStreams?: AutoOpenStream[] }): Promise<void> {
    this.disconnect()
    const ws = options?.subprotocol ? new WebSocket(wsUrl, options.subprotocol) : new WebSocket(wsUrl)
    ws.binaryType = 'arraybuffer'
    this.ws = ws

    ws.onopen = () => {
      if (this.ws !== ws) return
      this.callbacks.onOpen?.()
      const streams = options?.autoOpenStreams ?? []
      for (const s of streams) {
        if (!s || typeof s.streamId !== 'number' || !Number.isFinite(s.streamId) || s.streamId <= 0) continue
        try {
          this.openStream(s.streamId, s.meta)
        } catch {
          // ignore
        }
      }
    }
    ws.onclose = (ev) => {
      if (this.ws !== ws) return
      this.disconnect()
      this.callbacks.onClose?.(ev)
    }
    ws.onerror = (ev) => { if (this.ws === ws) this.callbacks.onError?.(ev) }
    ws.onmessage = async (ev) => {
      const data = await toUint8Array(ev.data)
      if (this.ws !== ws) return
      try {
        const frame = decodeSsfV1Frame(data)
        this.callbacks.onFrame?.({
          streamId: frame.streamId,
          msgType: frame.msgType,
          meta: frame.meta,
          data: frame.data,
        })
      } catch {
        this.callbacks.onFrame?.({
          streamId: 0,
          msgType: 0,
          meta: new Uint8Array(),
          data,
        })
      }
    }
  }

  openStream(streamId: number, metaObj: unknown): void {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) throw new Error('ws not connected')
    const meta = encodeMeta(metaObj)
    const payload = encodeSsfV1Frame({
      streamId,
      msgType: SsfMsgType.CTRL,
      seq: this.seq++,
      meta,
      data: new Uint8Array(),
    })
    this.ws.send(payload)
  }

  sendText(streamId: number, text: string, metaObj: unknown): void {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) throw new Error('ws not connected')
    const data = new TextEncoder().encode(text)
    const meta = encodeMeta(metaObj)
    const payload = encodeSsfV1Frame({
      streamId,
      msgType: SsfMsgType.DATA,
      seq: this.seq++,
      meta,
      data,
    })
    this.ws.send(payload)
  }

  sendBinary(streamId: number, data: Uint8Array, metaObj: unknown): void {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) throw new Error('ws not connected')
    const meta = encodeMeta(metaObj)
    const payload = encodeSsfV1Frame({
      streamId,
      msgType: SsfMsgType.DATA,
      seq: this.seq++,
      meta,
      data,
    })
    this.ws.send(payload)
  }

  sendCommit(streamId: number, metaObj: unknown): void {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) throw new Error('ws not connected')
    const meta = encodeMeta(metaObj)
    const payload = encodeSsfV1Frame({
      streamId,
      msgType: SsfMsgType.COMMIT,
      seq: this.seq++,
      meta,
      data: new Uint8Array(),
    })
    this.ws.send(payload)
  }
}

async function toUint8Array(data: unknown): Promise<Uint8Array> {
  if (data instanceof ArrayBuffer) return new Uint8Array(data)
  if (data instanceof Uint8Array) return data
  if (data instanceof Blob) return new Uint8Array(await data.arrayBuffer())
  if (typeof data === 'string') return new TextEncoder().encode(data)
  return new Uint8Array()
}

function encodeMeta(metaObj: unknown): Uint8Array {
  if (metaObj instanceof Uint8Array) return metaObj
  const meta = metaObj ?? {}
  try {
    const json = JSON.stringify(meta)
    return new TextEncoder().encode(json)
  } catch {
    return new TextEncoder().encode('{}')
  }
}
