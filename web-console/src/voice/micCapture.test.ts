// Only browser-owned resources are simulated; all buffering and encoding is real.
// 只模拟浏览器资源，使用真实的缓冲与编码逻辑。
import { afterEach, expect, it, vi } from 'vitest'
import { createMicCapture } from './micCapture'
import type { MicChunk } from './types'

function device(nativeRate = 16000, fallback = false) {
  const tracks = [{ stop: vi.fn() }, { stop: vi.fn() }]
  const getUserMedia = vi.fn().mockResolvedValue({ getTracks: () => tracks })
  const source = { channelCount: 2, connect: vi.fn(), disconnect: vi.fn() }
  type Frame = { inputBuffer: { numberOfChannels: number; getChannelData(i: number): Float32Array } }
  const processor = { onaudioprocess: null as ((e: Frame) => void) | null, connect: vi.fn(), disconnect: vi.fn() }
  const gain = { gain: { value: 1 }, connect: vi.fn() }
  const close = vi.fn()
  vi.stubGlobal('navigator', { mediaDevices: { getUserMedia } })
  class Context {
    constructor(options?: AudioContextOptions) {
      if (fallback && options) throw new Error('unsupported sample rate')
    }
    sampleRate = nativeRate
    destination = {}
    createMediaStreamSource = () => source
    createScriptProcessor = () => processor
    createGain = () => gain
    close = close
  }
  vi.stubGlobal('AudioContext', fallback ? undefined : Context)
  if (fallback) vi.stubGlobal('webkitAudioContext', Context)
  function emit(...channels: number[][]) {
    processor.onaudioprocess!({ inputBuffer: {
      numberOfChannels: channels.length, getChannelData: i => Float32Array.from(channels[i]),
    } })
  }
  return { emit, tracks, close, getUserMedia, source, processor, gain }
}

afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals() })

it('buffers across callbacks, emits complete chunks only and releases every resource once', async () => {
  const d = device()
  const mic = createMicCapture({ sampleRateHz: 16000, channels: 2, chunkMs: 1 })
  const receive = vi.fn<(c: MicChunk) => void>()
  mic.onChunk(() => { throw new Error('listener failed') })
  const unsubscribe = mic.onChunk(receive)
  await mic.start()
  await mic.start()
  expect(d.getUserMedia).toHaveBeenCalledTimes(1)
  expect(d.gain.gain.value).toBe(0)
  const frame = (n: number) => d.emit(Array(n).fill(1), Array(n).fill(0))
  frame(8)
  expect(receive).not.toHaveBeenCalled()
  frame(26)
  const expected = Array.from({ length: 16 }, () => [0, 64]).flat()
  expect(receive.mock.calls.map(([c]) => [...c.pcm16le])).toEqual([expected, expected])
  unsubscribe()
  frame(16)
  await mic.stop()
  frame(16)
  await mic.stop()
  expect(receive).toHaveBeenCalledTimes(2)
  for (const track of d.tracks) expect(track.stop).toHaveBeenCalledOnce()
  expect(d.close).toHaveBeenCalledOnce()
  expect(d.source.disconnect).toHaveBeenCalledOnce()
  expect(d.processor.disconnect).toHaveBeenCalledOnce()
  mic.onChunk(receive)
  await mic.start()
  frame(14)
  expect(receive).toHaveBeenCalledTimes(2)
  await mic.stop()
})

it('resamples the native fallback rate and continues teardown after a resource fails', async () => {
  const d = device(32000, true)
  const mic = createMicCapture({ sampleRateHz: 16000, channels: 1, chunkMs: 1 })
  const receive = vi.fn<(c: MicChunk) => void>()
  mic.onChunk(receive)
  await mic.start()
  d.emit(Array.from({ length: 32 }, (_, i) => i % 2 === 0 ? -1 : 1))
  expect([...receive.mock.calls[0][0].pcm16le]).toEqual(Array.from({ length: 16 }, () => [0, 128]).flat())
  d.tracks[0].stop.mockImplementation(() => { throw new Error('track already ended') })
  await mic.stop()
  expect(d.tracks[1].stop).toHaveBeenCalledOnce()
  expect(d.close).toHaveBeenCalledOnce()
})

it('propagates denied permission and allows stop before or after a failed start', async () => {
  const d = device()
  const denied = new DOMException('permission denied', 'NotAllowedError')
  d.getUserMedia.mockRejectedValueOnce(denied)
  const mic = createMicCapture({ sampleRateHz: 16000, channels: 1, chunkMs: 100 })
  await mic.stop()
  await expect(mic.start()).rejects.toBe(denied)
  await mic.stop()
  expect(d.close).not.toHaveBeenCalled()
  await mic.start()
  await mic.stop()
  expect(d.close).toHaveBeenCalledOnce()
})
