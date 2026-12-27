// Console stream IDs and SSF metadata; the client still owns the wire encoding.
// Console 的流编号与 SSF 元数据；二进制编码仍由客户端负责。
import { newId } from './models/conversation'
import { sameOriginWebSocketUrl, type SpearStreamClient } from './spearStream'
import type { AudioOpenMetaV1, TextCommitMetaV1, TextDataMetaV1, TextOpenMetaV1, VoiceConfig } from './voice'

export const TEXT_STREAM = 1
export const VOICE_STREAM = 2

export function openEndpoint(client: SpearStreamClient, endpoint: string, voice: VoiceConfig) {
  const ts_ms = Date.now()
  const text: TextOpenMetaV1 = { v: 1, kind: 'open', modality: 'text', encoding: 'utf-8', ts_ms }
  const audio: AudioOpenMetaV1 = { v: 1, kind: 'open', modality: 'audio', ts_ms,
    audio: { format: 'pcm_s16le', sample_rate_hz: voice.sampleRateHz, channels: voice.channels } }
  return client.connect(sameOriginWebSocketUrl(`/e/${encodeURIComponent(endpoint)}/ws`), {
    subprotocol: 'ssf.v1', autoOpenStreams: [{ streamId: TEXT_STREAM, meta: text }, { streamId: VOICE_STREAM, meta: audio }],
  })
}

export function sendTextTurn(client: SpearStreamClient, text: string) {
  const message_id = newId()
  const ts_ms = Date.now()
  const data: TextDataMetaV1 = { v: 1, message_id, ts_ms, seq_in_message: 1 }
  const commit: TextCommitMetaV1 = { v: 1, message_id, ts_ms }
  client.sendText(TEXT_STREAM, text, data)
  client.sendCommit(TEXT_STREAM, commit)
}
