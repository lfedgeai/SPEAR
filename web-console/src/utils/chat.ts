/**
 * Normalizes raw assistant payloads so the console can surface actionable
 * fallback text for explicit tool-call-only payloads while letting truly empty
 * turns be dropped by the caller.
 * 标准化 assistant 原始载荷，让 console 能为显式的仅 tool-call 载荷展示可操作的
 * 兜底提示，同时把真正的空 turn 交给调用方静默丢弃。
 */

export const TOOL_CALLS_NOT_EXECUTED_TEXT =
  'Assistant requested tool calls, but this chat path did not execute them.'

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
  return current.trim() ? current : ''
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
