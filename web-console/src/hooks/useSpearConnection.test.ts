// Pure message transitions used by the connection hook / 连接 hook 使用的纯消息变换。

import { describe, expect, it } from 'vitest'

import {
  appendAssistantChunkToConversation,
  finalizeAssistantTurnInConversation,
} from '../models/assistantTurn'
import type { Conversation } from '../models/conversation'

const incoming = { id: 'server-turn', createdAt: 5 }

function buildConversation(): Conversation {
  return {
    id: 'conv-1',
    title: 'Chat',
    taskId: 'task-1',
    gatewayEndpoint: 'demo-agent',
    conn_status: 'connected',
    conn_error: '',
    createdAt: 0,
    messages: [
      { id: 'user-1', role: 'user', text: 'first', createdAt: 1 },
      { id: 'assistant-1', role: 'assistant', text: '', createdAt: 2, streaming: true },
      { id: 'user-2', role: 'user', text: 'second', createdAt: 3 },
      { id: 'assistant-2', role: 'assistant', text: '', createdAt: 4, streaming: true },
    ],
  }
}

describe('useSpearConnection helpers', () => {
  it('appends chunks to the bound assistant placeholder instead of the last streaming bubble', () => {
    const updated = appendAssistantChunkToConversation(buildConversation(), 'assistant-1', 0, '', 'hello', incoming)

    expect(updated.messages.find((message) => message.id === 'assistant-1')?.text).toBe('hello')
    expect(updated.messages.find((message) => message.id === 'assistant-2')?.text).toBe('')
  })

  it('reuses the latest streaming assistant bubble when no placeholder is bound', () => {
    const once = appendAssistantChunkToConversation(buildConversation(), null, 0, '', '[19:02:47] ', incoming)
    const twice = appendAssistantChunkToConversation(once, null, 0, '', 'hello', incoming)

    expect(twice.messages.find((message) => message.id === 'assistant-2')?.text).toBe('[19:02:47] hello')
    expect(twice.messages).toHaveLength(buildConversation().messages.length)
  })

  it('finalizes the bound assistant placeholder without touching later placeholders', () => {
    const updated = finalizeAssistantTurnInConversation(
      appendAssistantChunkToConversation(buildConversation(), 'assistant-1', 0, '', 'hello', incoming),
      'assistant-1',
    )

    expect(updated.messages.find((message) => message.id === 'assistant-1')?.streaming).toBe(false)
    expect(updated.messages.find((message) => message.id === 'assistant-2')?.streaming).toBe(true)
  })

  it('drops empty assistant placeholders instead of surfacing a fallback bubble', () => {
    const updated = finalizeAssistantTurnInConversation(buildConversation(), 'assistant-1')

    expect(updated.messages.find((message) => message.id === 'assistant-1')).toBeUndefined()
    expect(updated.messages.find((message) => message.id === 'assistant-2')?.streaming).toBe(true)
  })

  it('does not redirect a missing bound turn to a different reply', () => {
    const conversation = buildConversation()
    expect(appendAssistantChunkToConversation(conversation, 'removed', 0, '', 'late', incoming)).toBe(conversation)
    expect(finalizeAssistantTurnInConversation(conversation, 'removed')).toBe(conversation)
  })
})
