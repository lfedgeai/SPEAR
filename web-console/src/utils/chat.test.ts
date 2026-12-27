import { describe, expect, it } from 'vitest'

import {
  TOOL_CALLS_NOT_EXECUTED_TEXT,
  finalizeAssistantTurnText,
  normalizeAssistantChunkText,
} from './chat'

describe('chat utils', () => {
  it('normalizes tool-call-only assistant payloads into a readable fallback', () => {
    const raw = JSON.stringify({
      choices: [
        {
          message: {
            role: 'assistant',
            content: null,
            tool_calls: [
              {
                id: 'call_1',
                type: 'function',
                function: {
                  name: 'mcp__fs__read_file',
                  arguments: '{}',
                },
              },
            ],
          },
        },
      ],
    })

    expect(normalizeAssistantChunkText(raw)).toBe(TOOL_CALLS_NOT_EXECUTED_TEXT)
  })

  it('keeps ordinary assistant chunks unchanged', () => {
    expect(normalizeAssistantChunkText('hello world')).toBe('hello world')
  })

  it('keeps empty assistant turns empty so callers can drop them', () => {
    expect(finalizeAssistantTurnText('   ')).toBe('')
    expect(finalizeAssistantTurnText('done')).toBe('done')
  })
})
