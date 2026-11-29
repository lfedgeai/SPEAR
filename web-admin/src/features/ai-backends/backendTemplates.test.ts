/**
 * Verifies guided AI backend template ordering and provider semantics.
 * 校验 AI backend guided template 的排序与 provider 语义。
 */

import { describe, expect, it } from 'vitest'

import {
  AI_BACKEND_TEMPLATES,
  listAiBackendTemplatesByScenario,
} from '@/features/ai-backends/backendTemplates'
import {
  AI_BACKEND_FAMILIES,
  AI_BACKEND_PROVIDER_FAMILIES,
} from '@/features/ai-backends/backendFamilyRegistry'

describe('AI_BACKEND_TEMPLATES', () => {
  it('keeps provider-specific chat templates ahead of the generic OpenAI-compatible option', () => {
    const chatTemplates = listAiBackendTemplatesByScenario('chat').map((template) => template.id)

    expect(chatTemplates.slice(0, 6)).toEqual([
      'openai-api',
      'deepseek-api',
      'tokenrhythm-api',
      'qwen-api',
      'openai-compatible',
      'ollama-remote',
    ])
  })

  it('maps remote presets onto canonical provider families', () => {
    const openAiTemplate = AI_BACKEND_TEMPLATES.find((template) => template.id === 'openai-api')
    const deepSeekTemplate = AI_BACKEND_TEMPLATES.find((template) => template.id === 'deepseek-api')
    const tokenRhythmTemplate = AI_BACKEND_TEMPLATES.find(
      (template) => template.id === 'tokenrhythm-api',
    )
    const qwenTemplate = AI_BACKEND_TEMPLATES.find((template) => template.id === 'qwen-api')
    const genericCompatibleTemplate = AI_BACKEND_TEMPLATES.find(
      (template) => template.id === 'openai-compatible',
    )

    expect(openAiTemplate).toMatchObject({
      provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    })
    expect(deepSeekTemplate).toMatchObject({
      provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
      defaults_override: {
        base_url: 'https://api.deepseek.com/v1',
        model: 'deepseek-chat',
        features: ['supports_tools'],
      },
    })
    expect(tokenRhythmTemplate).toMatchObject({
      provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
      defaults_override: {
        base_url: 'https://tokenrhythm.studio/v1',
      },
    })
    expect(qwenTemplate).toMatchObject({
      provider: AI_BACKEND_PROVIDER_FAMILIES.QWEN,
      backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    })
    expect(genericCompatibleTemplate).toMatchObject({
      provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
      defaults_override: {
        base_url: '',
        model: '',
      },
    })
  })
})
