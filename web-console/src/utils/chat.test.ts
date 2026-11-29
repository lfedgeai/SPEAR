import { describe, expect, it } from 'vitest'

import {
  EMPTY_ASSISTANT_TURN_TEXT,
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

  it('fills empty assistant turns with a user-visible fallback', () => {
    expect(finalizeAssistantTurnText('   ')).toBe(EMPTY_ASSISTANT_TURN_TEXT)
    expect(finalizeAssistantTurnText('done')).toBe('done')
  })
})
