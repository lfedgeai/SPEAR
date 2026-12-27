// One live transport per conversation. The conversation store alone owns messages.
// 每个会话独占一个活动连接；消息只归会话 store 管理。
import { useCallback, useEffect, useRef } from 'react'
import { i18n } from '../i18n'
import { newId, type Conversation, type ChatMessage } from '../models/conversation'
import { appendAssistantChunkToConversation, disconnected, finalizeAssistantTurnInConversation, startAssistantTurn } from '../models/assistantTurn'
import { SpearStreamClient } from '../spearStream'
import { SsfMsgType } from '../ssf'
import { openEndpoint, sendTextTurn, TEXT_STREAM, VOICE_STREAM } from '../streamProtocol'
import { formatDisconnectError } from '../utils/connection'
import { decodeAsUtf8 } from '../utils/text'
import type { VoiceConfig } from '../voice'

type Session = { client: SpearStreamClient; pendingReply: string | null }
type ConnectionTarget = { kind: 'endpoint'; gatewayEndpoint: string }

export function useSpearConnection({ getVoiceConfig, updateConversation, patchConversation, onBeforeDisconnect }: {
  getVoiceConfig: () => VoiceConfig
  updateConversation: (id: string, fn: (conversation: Conversation) => Conversation) => void
  patchConversation: (id: string, patch: Partial<Pick<Conversation, 'conn_status' | 'conn_error'>>) => void
  onBeforeDisconnect?: (id: string) => void
}) {
  const sessions = useRef(new Map<string, Session>())
  const autoKeys = useRef(new Map<string, string>())
  useEffect(() => {
    const live = sessions.current
    const keys = autoKeys.current
    return () => {
      for (const [id, session] of live) {
        live.delete(id)
        session.client.disconnect()
      }
      keys.clear()
    }
  }, [])

  const disconnectConversation = useCallback((id: string) => {
    onBeforeDisconnect?.(id)
    const previous = sessions.current.get(id)
    sessions.current.delete(id)
    autoKeys.current.delete(id)
    previous?.client.disconnect()
    updateConversation(id, c => disconnected(c, ''))
  }, [onBeforeDisconnect, updateConversation])

  const connectTo = useCallback(async (id: string, target: ConnectionTarget) => {
    disconnectConversation(id)
    const endpoint = target.gatewayEndpoint.trim()
    if (!endpoint) {
      patchConversation(id, { conn_error: i18n.t('console:message_no_endpoint_selected') })
      return
    }
    autoKeys.current.set(id, `endpoint:${endpoint}`)
    patchConversation(id, { conn_status: 'connecting', conn_error: '' })

    const current = () => sessions.current.get(id) === session
    const client: SpearStreamClient = new SpearStreamClient({
      onOpen: () => {
        if (current()) patchConversation(id, { conn_status: 'connected', conn_error: '' })
      },
      onError: () => {
        if (current()) patchConversation(id, { conn_error: 'websocket error' })
      },
      onClose: event => {
        if (!current()) return
        sessions.current.delete(id)
        const error = formatDisconnectError(event)
        updateConversation(id, c => disconnected(c, error))
      },
      onFrame: ({ streamId, msgType, data, meta }) => {
        if (!current() || (streamId !== TEXT_STREAM && streamId !== VOICE_STREAM)) return
        // React may apply the updater after COMMIT or the next send.
        // React 可能在 COMMIT 或下一次发送后才应用更新，必须先固定回复 ID。
        const reply = session.pendingReply
        if (msgType === SsfMsgType.COMMIT) {
          session.pendingReply = null
          updateConversation(id, c => finalizeAssistantTurnInConversation(c, reply))
          return
        }
        const chunk = decodeAsUtf8(data)
        if (!chunk) return
        const metadata = decodeAsUtf8(meta).trim()
        const incoming = { id: reply ?? newId(), createdAt: Date.now() }
        updateConversation(id, c => appendAssistantChunkToConversation(c, reply, msgType, metadata, chunk, incoming))
      },
    })
    const session: Session = { client, pendingReply: null }
    sessions.current.set(id, session)
    try {
      await openEndpoint(client, endpoint, getVoiceConfig())
    } catch (cause) {
      if (!current()) return
      sessions.current.delete(id)
      client.disconnect()
      const error = cause instanceof Error ? cause.message : String(cause)
      updateConversation(id, c => disconnected(c, error))
    }
  }, [disconnectConversation, getVoiceConfig, patchConversation, updateConversation])

  const sendUserText = useCallback((id: string, text: string) => {
    const session = sessions.current.get(id)
    if (!session?.client.isConnected()) {
      patchConversation(id, { conn_error: i18n.t('console:message_not_connected') })
      return false
    }
    if (session.pendingReply) return false
    const createdAt = Date.now()
    const user: ChatMessage = { id: newId(), role: 'user', text, createdAt }
    const assistant: ChatMessage = { id: newId(), role: 'assistant', text: '', createdAt, streaming: true }
    try {
      sendTextTurn(session.client, text)
    } catch (cause) {
      sessions.current.delete(id)
      session.client.disconnect()
      const error = cause instanceof Error ? cause.message : String(cause)
      updateConversation(id, c => disconnected(c, error))
      return false
    }
    session.pendingReply = assistant.id
    updateConversation(id, c => startAssistantTurn(c, user, assistant))
    return true
  }, [patchConversation, updateConversation])

  const getClient = useCallback((id: string) => sessions.current.get(id)?.client, [])
  const isConnected = useCallback((id: string) => !!getClient(id)?.isConnected(), [getClient])
  const markAutoConnectKey = useCallback((id: string, key: string) => {
    if (autoKeys.current.get(id) === key) return false
    autoKeys.current.set(id, key)
    return true
  }, [])
  return { connectTo, disconnectConversation, getClient, isConnected, markAutoConnectKey, sendUserText }
}
