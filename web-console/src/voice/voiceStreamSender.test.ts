// Observe the SSF client boundary, preserving per-utterance metadata and payloads.
// 在 SSF 客户端边界验证每段话的元数据与音频载荷。
import { afterEach, expect, it, vi } from 'vitest'
import { SpearStreamClient } from '../spearStream'
import { createVoiceStreamSender } from './voiceStreamSender'

afterEach(() => { vi.restoreAllMocks() })

it.each([false, true])('uses one audio stream and restarts numbering per utterance (preopened=%s)', preopened => {
  const client = new SpearStreamClient({})
  const open = vi.spyOn(client, 'openStream').mockImplementation(() => {})
  const data = vi.spyOn(client, 'sendBinary').mockImplementation(() => {})
  const commit = vi.spyOn(client, 'sendCommit').mockImplementation(() => {})
  vi.spyOn(Date, 'now').mockReturnValue(90)
  const sender = createVoiceStreamSender({
    client, config: { sampleRateHz: 16000, channels: 1, chunkMs: 100 }, streamId: 2,
    ...(preopened ? { assumeStreamOpened: true } : {}),
  })
  const bytes = Uint8Array.of(1, 128)
  const a = sender.beginUtterance(100, 'a')
  sender.sendChunk(a, { tsMs: 101, pcm16le: bytes })
  sender.sendChunk(a, { tsMs: 102, pcm16le: bytes })
  sender.commitUtterance(a, 103)
  sender.sendChunk(sender.beginUtterance(104, 'b'), { tsMs: 105, pcm16le: bytes })
  expect(open.mock.calls).toEqual([
    ...preopened ? [] : [[2, { v: 1, kind: 'open', modality: 'audio', audio: {
      format: 'pcm_s16le', sample_rate_hz: 16000, channels: 1,
    }, ts_ms: 90 }]],
    [2, { v: 1, kind: 'utterance_begin', modality: 'audio', utterance_id: 'a', ts_ms: 100 }],
    [2, { v: 1, kind: 'utterance_begin', modality: 'audio', utterance_id: 'b', ts_ms: 104 }],
  ])
  expect(data.mock.calls).toEqual([
    [2, bytes, { v: 1, utterance_id: 'a', chunk_index: 1, ts_ms: 101 }],
    [2, bytes, { v: 1, utterance_id: 'a', chunk_index: 2, ts_ms: 102 }],
    [2, bytes, { v: 1, utterance_id: 'b', chunk_index: 1, ts_ms: 105 }],
  ])
  expect(commit.mock.calls).toEqual([[2, { v: 1, utterance_id: 'a', ts_ms: 103 }]])
})
