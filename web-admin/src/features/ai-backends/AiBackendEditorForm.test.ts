/**
 * Covers form serialization and rehydration for AI backend editor flows.
 * 覆盖 AI backend 编辑表单的序列化与回填逻辑。
 */

import { describe, expect, it } from 'vitest'

import type { AiBackendSummary } from '@/api/ai-backends'
import {
  buildPayload,
  emptyForm,
  formFromBackend,
  validateForm,
} from '@/features/ai-backends/AiBackendEditorForm'
import {
  AI_BACKEND_FAMILIES,
  AI_BACKEND_PROVIDER_FAMILIES,
  OPENAI_COMPATIBLE_PROVIDER_ALIASES,
} from '@/features/ai-backends/backendFamilyRegistry'

describe('buildPayload', () => {
  it('defaults canonical remote provider families to their family-level chat features', () => {
    const openAiForm = emptyForm('remote')
    const qwenForm = emptyForm('remote')
    qwenForm.provider = AI_BACKEND_PROVIDER_FAMILIES.QWEN
    qwenForm.backend_kind = AI_BACKEND_FAMILIES.CHAT_HTTP
    qwenForm.base_url = 'https://dashscope.aliyuncs.com/compatible-mode/v1'
    qwenForm.model = 'qwen3.7-plus'
    qwenForm.features = 'supports_tools'

    expect(openAiForm.features).toBe('supports_tools')
    expect(qwenForm.features).toBe('supports_tools')
  })

  it('serializes local llamacpp inputs into structured local config and removes duplicate metadata keys', () => {
    const form = emptyForm('local')
    form.display_name = 'Local llama.cpp'
    form.provider = AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
    form.model = 'llama3.1'
    form.backend_kind = AI_BACKEND_FAMILIES.LLAMACPP
    form.base_url = 'http://127.0.0.1:8080/v1'
    form.operations = 'chat_completions'
    form.transports = 'http'
    form.model_url = 'https://models.example.com/llama3.1.gguf'
    form.threads = '8'
    form.ctx_size = '4096'
    form.metadata = JSON.stringify(
      {
        model_url: 'stale-url',
        threads: '4',
        ctx_size: '2048',
        region: 'lab-a',
      },
      null,
      2,
    )

    const payload = buildPayload(form)

    expect(payload.local).toEqual({
      provider_family: AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
      config: {
        model_url: 'https://models.example.com/llama3.1.gguf',
        model_path: undefined,
        skip_download: undefined,
        download_timeout_s: undefined,
        threads: 8,
        ctx_size: 4096,
      },
    })
    expect(payload.metadata).toEqual({
      region: 'lab-a',
    })
    expect(payload.spec).toEqual(
      expect.objectContaining({
        base_url: 'http://127.0.0.1:8080/v1',
        operations: ['chat_completions'],
        transports: ['http'],
      }),
    )
  })

  it('serializes remote openai inputs into structured remote config and clears duplicate legacy spec fields', () => {
    const form = emptyForm('remote')
    form.display_name = 'Remote OpenAI'
    form.provider = AI_BACKEND_PROVIDER_FAMILIES.OPENAI
    form.model = 'gpt-4o-mini'
    form.backend_kind = AI_BACKEND_FAMILIES.CHAT_HTTP
    form.credential_ref = 'openai-prod'
    form.base_url = 'https://api.openai.com/v1'
    form.operations = 'chat_completions, embeddings'
    form.features = 'stream'
    form.transports = 'http'
    form.weight = '120'
    form.priority = '5'
    form.metadata = JSON.stringify(
      {
        region: 'us-east-1',
      },
      null,
      2,
    )

    const payload = buildPayload(form)

    expect(payload.credential_ref).toBeUndefined()
    expect(payload.remote).toEqual({
      provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      config: {
        base_url: 'https://api.openai.com/v1',
        credential_ref: 'openai-prod',
        operations: ['chat_completions', 'embeddings'],
        features: ['stream'],
        transports: ['http'],
      },
    })
    expect(payload.spec).toEqual({
      base_url: undefined,
      operations: [],
      features: [],
      transports: [],
      weight: 120,
      priority: 5,
    })
    expect(payload.metadata).toEqual({
      region: 'us-east-1',
    })
  })

  it('serializes remote qwen inputs through top-level spec fields without structured remote config', () => {
    const form = emptyForm('remote')
    form.display_name = 'Remote Qwen Realtime ASR'
    form.provider = AI_BACKEND_PROVIDER_FAMILIES.QWEN
    form.model = 'qwen3-asr-flash-realtime'
    form.backend_kind = AI_BACKEND_FAMILIES.RT_ASR_QWEN_WS
    form.credential_ref = 'dashscope-prod'
    form.base_url = 'https://maas.qianwenaiapi.com/compatible-mode/v1'
    form.operations = 'speech_to_text'
    form.features = ''
    form.transports = 'websocket'
    form.weight = '150'
    form.priority = '3'
    form.metadata = JSON.stringify(
      {
        region: 'cn-beijing',
      },
      null,
      2,
    )

    const payload = buildPayload(form)

    expect(payload.credential_ref).toBe('dashscope-prod')
    expect(payload.remote).toBeUndefined()
    expect(payload.spec).toEqual({
      base_url: 'https://maas.qianwenaiapi.com/compatible-mode/v1',
      operations: ['speech_to_text'],
      features: [],
      transports: ['websocket'],
      weight: 150,
      priority: 3,
    })
    expect(payload.metadata).toEqual({
      region: 'cn-beijing',
    })
  })

  it('serializes deepseek-style OpenAI-compatible inputs through the canonical openai family', () => {
    const form = emptyForm('remote')
    form.display_name = 'Remote DeepSeek'
    form.provider = AI_BACKEND_PROVIDER_FAMILIES.OPENAI
    form.model = 'deepseek-chat'
    form.backend_kind = AI_BACKEND_FAMILIES.CHAT_HTTP
    form.credential_ref = 'deepseek-prod'
    form.base_url = 'https://api.deepseek.com/v1'
    form.operations = 'chat_completions'
    form.features = 'supports_tools'
    form.transports = 'http'

    const payload = buildPayload(form)

    expect(payload.provider).toBe(AI_BACKEND_PROVIDER_FAMILIES.OPENAI)
    expect(payload.credential_ref).toBeUndefined()
    expect(payload.remote).toEqual({
      provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      config: {
        base_url: 'https://api.deepseek.com/v1',
        credential_ref: 'deepseek-prod',
        operations: ['chat_completions'],
        features: ['supports_tools'],
        transports: ['http'],
      },
    })
    expect(payload.spec).toEqual({
      base_url: undefined,
      operations: [],
      features: [],
      transports: [],
      weight: 100,
      priority: 0,
    })
  })

  it('rejects unsupported providers instead of preserving legacy transition payloads', () => {
    const form = emptyForm('remote')
    form.display_name = 'Custom Remote'
    form.provider = 'anthropic-compatible'
    form.model = 'claude-compatible'
    form.backend_kind = 'custom_http'
    form.credential_ref = 'custom-secret'
    form.base_url = 'https://custom.example.com/v1'
    form.operations = 'chat_completions'
    form.features = 'supports_tools'
    form.transports = 'http'
    form.metadata = JSON.stringify(
      {
        tenant: 'lab',
      },
      null,
      2,
    )

    expect(validateForm(form)).toContain(
      'Provider anthropic-compatible is not supported for remote backends',
    )
    expect(() => buildPayload(form)).toThrow(
      'Unsupported provider for remote backends: anthropic-compatible',
    )
  })

  it('rehydrates local llamacpp form fields from typed local config before legacy metadata fallback', () => {
    const backend: AiBackendSummary = {
      backend_id: 'backend-local-1',
      display_name: 'Local llama.cpp',
      provider: AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
      model: 'llama3.1',
      hosting: 'local',
      backend_kind: AI_BACKEND_FAMILIES.LLAMACPP,
      desired_state: 'enabled',
      management_mode: 'sms_local',
      credential_ref: null,
      spec: {
        name: 'backend-local-1',
        kind: AI_BACKEND_FAMILIES.LLAMACPP,
        operations: ['chat_completions'],
        features: [],
        transports: ['http'],
        weight: 100,
        priority: 0,
        base_url: 'http://127.0.0.1:8080/v1',
        provider: AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
        model: 'llama3.1',
        credential_ref: null,
        origin: 0,
        deployment_id: '',
      },
      local: {
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
        config: {
          model_url: 'https://models.example.com/llama3.1.gguf',
          model_path: '/models/llama3.1.gguf',
          skip_download: false,
          download_timeout_s: 90,
          threads: 8,
          ctx_size: 4096,
        },
      },
      metadata: {
        model_url: 'stale-url',
        model_path: '/legacy/path.gguf',
        skip_download: true,
        download_timeout_s: '15',
        threads: '2',
        ctx_size: '1024',
      },
      labels: {},
      generation: 1,
      created_at_ms: 0,
      updated_at_ms: 0,
    }

    const form = formFromBackend(backend)

    expect(form.model_url).toBe('https://models.example.com/llama3.1.gguf')
    expect(form.model_path).toBe('/models/llama3.1.gguf')
    expect(form.skip_download).toBe(false)
    expect(form.download_timeout_s).toBe('90')
    expect(form.threads).toBe('8')
    expect(form.ctx_size).toBe('4096')
  })

  it('rehydrates remote openai form fields from typed remote config before legacy spec fallback', () => {
    const backend: AiBackendSummary = {
      backend_id: 'backend-remote-1',
      display_name: 'Remote OpenAI',
      provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
      model: 'gpt-4o-mini',
      hosting: 'remote',
      backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
      desired_state: 'enabled',
      management_mode: 'sms_remote',
      credential_ref: null,
      spec: {
        name: 'backend-remote-1',
        kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
        operations: ['legacy_operation'],
        features: ['legacy_feature'],
        transports: ['legacy_transport'],
        weight: 120,
        priority: 5,
        base_url: 'https://legacy.example.com/v1',
        provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
        model: 'gpt-4o-mini',
        credential_ref: 'legacy-credential',
        origin: 0,
        deployment_id: '',
      },
      remote: {
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
        config: {
          base_url: 'https://api.openai.com/v1',
          credential_ref: 'openai-prod',
          operations: ['chat_completions', 'embeddings'],
          features: ['stream'],
          transports: ['http'],
        },
      },
      metadata: {},
      labels: {},
      generation: 1,
      created_at_ms: 0,
      updated_at_ms: 0,
    }

    const form = formFromBackend(backend)

    expect(form.credential_ref).toBe('openai-prod')
    expect(form.base_url).toBe('https://api.openai.com/v1')
    expect(form.operations).toBe('chat_completions, embeddings')
    expect(form.features).toBe('stream')
    expect(form.transports).toBe('http')
    expect(form.weight).toBe('120')
    expect(form.priority).toBe('5')
  })

  it('rehydrates remote qwen form fields from top-level spec fields', () => {
    const backend: AiBackendSummary = {
      backend_id: 'backend-qwen-1',
      display_name: 'Remote Qwen Realtime ASR',
      provider: AI_BACKEND_PROVIDER_FAMILIES.QWEN,
      model: 'qwen3-asr-flash-realtime',
      hosting: 'remote',
      backend_kind: AI_BACKEND_FAMILIES.RT_ASR_QWEN_WS,
      desired_state: 'enabled',
      management_mode: 'sms_remote',
      credential_ref: 'dashscope-prod',
      spec: {
        name: 'backend-qwen-1',
        kind: AI_BACKEND_FAMILIES.RT_ASR_QWEN_WS,
        operations: ['speech_to_text'],
        features: [],
        transports: ['websocket'],
        weight: 150,
        priority: 3,
        base_url: 'https://maas.qianwenaiapi.com/compatible-mode/v1',
        provider: 'qwen',
        model: 'qwen3-asr-flash-realtime',
        credential_ref: 'dashscope-prod',
        origin: 0,
        deployment_id: '',
      },
      metadata: {},
      labels: {},
      generation: 1,
      created_at_ms: 0,
      updated_at_ms: 0,
    }

    const form = formFromBackend(backend)

    expect(validateForm(form)).not.toContain(
      'Provider qwen is not supported for remote backends',
    )
    expect(form.credential_ref).toBe('dashscope-prod')
    expect(form.base_url).toBe('https://maas.qianwenaiapi.com/compatible-mode/v1')
    expect(form.operations).toBe('speech_to_text')
    expect(form.features).toBe('')
    expect(form.transports).toBe('websocket')
    expect(form.weight).toBe('150')
    expect(form.priority).toBe('3')
  })

  it('rehydrates remote deepseek form fields from typed remote config', () => {
    const backend: AiBackendSummary = {
      backend_id: 'backend-deepseek-1',
      display_name: 'Remote DeepSeek',
      provider: OPENAI_COMPATIBLE_PROVIDER_ALIASES.DEEPSEEK,
      model: 'deepseek-chat',
      hosting: 'remote',
      backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
      desired_state: 'enabled',
      management_mode: 'sms_remote',
      credential_ref: null,
      spec: {
        name: 'backend-deepseek-1',
        kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
        operations: ['legacy_operation'],
        features: ['legacy_feature'],
        transports: ['legacy_transport'],
        weight: 100,
        priority: 0,
        base_url: 'https://legacy.deepseek.example/v1',
        provider: OPENAI_COMPATIBLE_PROVIDER_ALIASES.DEEPSEEK,
        model: 'deepseek-chat',
        credential_ref: 'legacy-deepseek',
        origin: 0,
        deployment_id: '',
      },
      remote: {
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
        config: {
          base_url: 'https://api.deepseek.com/v1',
          credential_ref: 'deepseek-prod',
          operations: ['chat_completions'],
          features: ['supports_tools'],
          transports: ['http'],
        },
      },
      metadata: {},
      labels: {},
      generation: 1,
      created_at_ms: 0,
      updated_at_ms: 0,
    }

    const form = formFromBackend(backend)

    expect(form.provider).toBe(AI_BACKEND_PROVIDER_FAMILIES.OPENAI)
    expect(form.credential_ref).toBe('deepseek-prod')
    expect(form.base_url).toBe('https://api.deepseek.com/v1')
    expect(form.operations).toBe('chat_completions')
    expect(form.features).toBe('supports_tools')
    expect(form.transports).toBe('http')
  })
})
