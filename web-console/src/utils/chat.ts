/**
 * Normalizes raw assistant payloads so the console can surface actionable
 * fallback text when a chat turn stops at tool_calls instead of user-visible text.
 * 标准化 assistant 原始载荷，让 console 在对话停在 tool_calls 而非用户可见文本时，
 * 仍能展示可操作的兜底提示。
 */

export const TOOL_CALLS_NOT_EXECUTED_TEXT =
  'Assistant requested tool calls, but this chat path did not execute them.'

export const EMPTY_ASSISTANT_TURN_TEXT =
  'No assistant text was produced for this turn. The chat path may have stopped after a tool call.'

type OpenAiToolCallPayload = {
  choices?: Array<{
    message?: {
      content?: unknown
      tool_calls?: unknown[]
    }
  }>
}

export function normalizeAssistantChunkText(raw: string): string {
  const normalized = parseToolCallOnlyPayload(raw)
  return normalized ?? raw
}

export function finalizeAssistantTurnText(current: string): string {
  return current.trim() ? current : EMPTY_ASSISTANT_TURN_TEXT
}

function parseToolCallOnlyPayload(raw: string): string | null {
  try {
    const parsed = JSON.parse(raw) as OpenAiToolCallPayload
    const message = parsed.choices?.[0]?.message
    const hasToolCalls = Array.isArray(message?.tool_calls) && message.tool_calls.length > 0
    const content = message?.content
    const hasVisibleContent =
      typeof content === 'string'
        ? content.trim().length > 0
        : Array.isArray(content)
          ? content.length > 0
          : false

    if (hasToolCalls && !hasVisibleContent) {
      return TOOL_CALLS_NOT_EXECUTED_TEXT
    }
  } catch {
    return null
  }

  return null
}
