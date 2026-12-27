// Conversation transitions take their IDs and timestamps from the event boundary.
// 会话变换只使用事件处理时传入的 ID 与时间戳。
import { type ChatMessage, type Conversation, guessTitleFromText } from './conversation'
import { formatFramePrefix } from '../utils/text'
import { finalizeAssistantTurnText, normalizeAssistantChunkText } from '../utils/chat'

export function startAssistantTurn(conversation: Conversation, user: ChatMessage, assistant: ChatMessage): Conversation {
  return { ...conversation, title: conversation.title.trim() ? conversation.title : guessTitleFromText(user.text),
    messages: [...conversation.messages, user, assistant] }
}

export function disconnected(conversation: Conversation, error: string): Conversation {
  return { ...conversation, conn_status: 'disconnected', conn_error: error,
    messages: conversation.messages.map(m => m.streaming ? { ...m, streaming: false } : m) }
}

function findReusableStreamingAssistantIndex(conversation: Conversation): number {
  // Reuse the latest streaming assistant bubble for server-pushed chunks that
  // did not start from a local send action. / 对于不是由本地发送动作预先创建占位的
  // 服务端流式分片，复用最新的 streaming assistant 气泡，避免把同一轮输出拆成多个气泡。
  for (let index = conversation.messages.length - 1; index >= 0; index -= 1) {
    const message = conversation.messages[index]
    if (message?.role === 'assistant' && message.streaming) {
      return index
    }
  }
  return -1
}

export function appendAssistantChunkToConversation(
  conversation: Conversation,
  assistantMessageId: string | null,
  msgType: number,
  meta: string,
  chunk: string,
  incoming: Pick<ChatMessage, 'id' | 'createdAt'>,
): Conversation {
  if (!chunk) return conversation
  const normalizedChunk = normalizeAssistantChunkText(chunk)
  const boundTargetIndex = assistantMessageId
    ? conversation.messages.findIndex((message) => message.id === assistantMessageId)
    : -1
  if (assistantMessageId && !conversation.messages[boundTargetIndex]?.streaming) return conversation
  const targetIndex = assistantMessageId ? boundTargetIndex : findReusableStreamingAssistantIndex(conversation)
  if (targetIndex >= 0) {
    const targetMessage = conversation.messages[targetIndex]
    if (targetMessage?.role === 'assistant') {
      return {
        ...conversation,
        messages: conversation.messages.map((message, index) =>
          index === targetIndex
            ? {
                ...message,
                text: message.text + normalizedChunk,
                streaming: true,
              }
            : message,
        ),
      }
    }
  }
  const prefix = msgType || meta ? formatFramePrefix(msgType, meta) : ''
  const text = prefix ? `${prefix}${normalizedChunk}` : normalizedChunk
  return {
    ...conversation,
    messages: [
      ...conversation.messages,
      { ...incoming, role: 'assistant', text, streaming: true },
    ],
  }
}

export function finalizeAssistantTurnInConversation(
  conversation: Conversation,
  assistantMessageId: string | null,
): Conversation {
  const targetIndex = assistantMessageId
    ? conversation.messages.findIndex((message) => message.id === assistantMessageId)
    : findReusableStreamingAssistantIndex(conversation)
  if (targetIndex >= 0) {
    const targetMessage = conversation.messages[targetIndex]
    if (targetMessage?.role === 'assistant' && targetMessage.streaming) {
      const finalizedText = finalizeAssistantTurnText(targetMessage.text)
      if (!finalizedText) {
        return {
          ...conversation,
          messages: conversation.messages.filter((_, index) => index !== targetIndex),
        }
      }
      return {
        ...conversation,
        messages: conversation.messages.map((message, index) =>
          index === targetIndex
            ? {
                ...targetMessage,
                text: finalizedText,
                streaming: false,
              }
            : message,
        ),
      }
    }
  }
  return conversation
}
