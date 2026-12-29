/**
 * Verifies guided AI backend template ordering and provider semantics.
 * 校验 AI backend guided template 的排序与 provider 语义。
 */

import { describe, expect, it } from 'vitest'
import { buildInitialGuidedTemplateFormState } from './guidedTemplateSchema'
import { buildGuidedTemplatePayload, resolveGuidedTemplateValidationErrors } from './guidedTemplateStrategies'
import type { NodeSummary } from '@/api/types'

import {
  AI_BACKEND_TEMPLATES,
  listAiBackendTemplatesByScenario,
} from '@/features/ai-backends/backendTemplates'
import {
  AI_BACKEND_API_PROFILES,
  AI_BACKEND_PROVIDERS,
} from '@/features/ai-backends/backendProfiles'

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

  it('preserves vendor identities independently of shared protocol presets', () => {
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
      provider_name: AI_BACKEND_PROVIDERS.OPENAI,
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
    })
    expect(deepSeekTemplate).toMatchObject({
      provider_name: 'deepseek',
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
      defaults_override: {
        base_url: 'https://api.deepseek.com/v1',
        features: ['supports_tools'],
      },
    })
    expect(tokenRhythmTemplate).toMatchObject({
      provider_name: 'tokenrhythm',
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
      defaults_override: {
        base_url: 'https://tokenrhythm.studio/v1',
      },
    })
    expect(qwenTemplate).toMatchObject({
      provider_name: AI_BACKEND_PROVIDERS.QWEN,
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
    })
    expect(genericCompatibleTemplate).toMatchObject({
      provider_name: 'custom',
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
      defaults_override: {
        base_url: '',
      },
    })
    for (const [template, expected] of [
      [deepSeekTemplate, 'deepseek-flash'],
      [genericCompatibleTemplate, ''],
    ] as const) {
      if (template?.input_mode !== 'guided') throw new Error('Expected a guided template')
      expect(buildInitialGuidedTemplateFormState(template).model).toBe(expected)
    }
  })

  it('offers only implemented profiles with compatible default capabilities', () => {
    // A visible template must be able to produce a valid protocol configuration.
    // 可见模板必须能够生成有效的协议配置。
    expect(AI_BACKEND_TEMPLATES.some((template) => ['openai-asr', 'qwen-asr'].includes(template.id))).toBe(false)
    for (const template of AI_BACKEND_TEMPLATES) {
      if (template.input_mode !== 'guided') continue
      const form = {
        ...buildInitialGuidedTemplateFormState(template),
        display_name: 'test',
        provider_name: 'my-company-gateway',
        model: 'test-model',
        base_url: 'http://127.0.0.1:8080/v1',
        node_uuid: 'node-1',
        model_path: '/models/model.gguf',
      }
      expect(resolveGuidedTemplateValidationErrors(template, form, [{ uuid: 'node-1' } as NodeSummary])).toEqual([])
      const payload = buildGuidedTemplatePayload(template, form)
      if (template.id === 'vllm-local') {
        expect(payload.local).toEqual({ runtime: 'vllm', config: { mode: 'external_endpoint' } })
        expect(payload.spec.base_url).toBe(form.base_url)
      }
      if (template.id === 'openai-compatible') {
        expect(payload.provider_name).toBe('my-company-gateway')
      }
    }
  })
})
