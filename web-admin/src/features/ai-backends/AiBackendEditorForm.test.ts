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
  AI_BACKEND_API_PROFILES,
  AI_BACKEND_PROVIDERS,
} from '@/features/ai-backends/backendProfiles'

describe('buildPayload', () => {
  it('requires and serializes an existing vLLM endpoint with a custom identity', () => {
    // The full editor and guided template expose the same supported runtime mode.
    // 完整编辑器与 guided 模板提供相同的受支持运行时模式。
    const form = emptyForm('local')
    form.display_name = 'My vLLM'
    form.provider_name = 'my-company-gateway'
    form.model = 'test-model'
    form.api_profile = AI_BACKEND_API_PROFILES.VLLM
    expect(validateForm(form, { isEditing: true })).toContain(
      'Existing endpoint is required for vLLM; managed process launch is not supported',
    )
    form.base_url = 'http://127.0.0.1:8000/v1'
    expect(validateForm(form, { isEditing: true })).toEqual([])
    expect(buildPayload(form)).toMatchObject({
      provider_name: 'my-company-gateway',
      api_profile: 'vllm',
      local: { runtime: 'vllm', config: { mode: 'external_endpoint' } },
      spec: { base_url: form.base_url },
    })
  })

  // Profile constraints apply equally to built-in and custom identities.
  // Profile 约束同等适用于内置和自定义身份。
  it('rejects incompatible realtime operations and transports for custom providers', () => {
    const form = emptyForm('remote')
    form.display_name = 'Custom ASR'
    form.provider_name = 'my-asr-proxy'
    form.model = 'custom-model'
    form.api_profile = AI_BACKEND_API_PROFILES.RT_ASR_QWEN_WS
    expect(validateForm(form, { isEditing: true })).toEqual([
      'API profile rt_asr_qwen_ws requires operations: speech_to_text',
      'API profile rt_asr_qwen_ws requires transport: websocket',
    ])
    form.operations = 'speech_to_text'
    form.transports = 'websocket'
    expect(validateForm(form, { isEditing: true })).toEqual([])
  })

  it('offers tool-calling defaults for the OpenAI and Qwen chat presets', () => {
    const openAiForm = emptyForm('remote')
    const qwenForm = emptyForm('remote')
    qwenForm.provider_name = AI_BACKEND_PROVIDERS.QWEN
    qwenForm.api_profile = AI_BACKEND_API_PROFILES.CHAT_HTTP
    qwenForm.base_url = 'https://cn-beijing.maas.qianwenaiapi.com/compatible-mode/v1'
    qwenForm.model = 'qwen4-max'
    qwenForm.features = 'supports_tools'

    expect(openAiForm.features).toBe('supports_tools')
    expect(qwenForm.features).toBe('supports_tools')
  })

  it('serializes local llamacpp inputs into structured local config and removes duplicate metadata keys', () => {
    const form = emptyForm('local')
    form.display_name = 'Local llama.cpp'
    form.provider_name = AI_BACKEND_PROVIDERS.LLAMACPP
    form.model = 'llama3.1'
    form.api_profile = AI_BACKEND_API_PROFILES.LLAMACPP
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
      runtime: AI_BACKEND_PROVIDERS.LLAMACPP,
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
    form.provider_name = AI_BACKEND_PROVIDERS.OPENAI
    form.model = 'gpt-4o-mini'
    form.api_profile = AI_BACKEND_API_PROFILES.CHAT_HTTP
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

  it('serializes remote qwen inputs into structured remote config and clears duplicate legacy spec fields', () => {
    const form = emptyForm('remote')
    form.display_name = 'Remote Qwen Realtime ASR'
    form.provider_name = AI_BACKEND_PROVIDERS.QWEN
    form.model = 'qwen3-asr-flash-realtime'
    form.api_profile = AI_BACKEND_API_PROFILES.RT_ASR_QWEN_WS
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

    expect(payload.credential_ref).toBeUndefined()
    expect(payload.remote).toEqual({
      config: {
        base_url: 'https://maas.qianwenaiapi.com/compatible-mode/v1',
        credential_ref: 'dashscope-prod',
        operations: ['speech_to_text'],
        features: [],
        transports: ['websocket'],
      },
    })
    expect(payload.spec).toEqual({
      base_url: undefined,
      operations: [],
      features: [],
      transports: [],
      weight: 150,
      priority: 3,
    })
    expect(payload.metadata).toEqual({
      region: 'cn-beijing',
    })
  })

  it('serializes DeepSeek identity independently of the shared chat protocol', () => {
    const form = emptyForm('remote')
    form.display_name = 'Remote DeepSeek'
    form.provider_name = 'deepseek'
    form.model = 'deepseek-chat'
    form.api_profile = AI_BACKEND_API_PROFILES.CHAT_HTTP
    form.credential_ref = 'deepseek-prod'
    form.base_url = 'https://api.deepseek.com/v1'
    form.operations = 'chat_completions'
    form.features = 'supports_tools'
    form.transports = 'http'

    const payload = buildPayload(form)

    expect(payload.provider_name).toBe('deepseek')
    expect(payload.credential_ref).toBeUndefined()
    expect(payload.remote).toEqual({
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

  it('accepts custom provider identities but rejects unimplemented profiles', () => {
    const form = emptyForm('remote')
    form.display_name = 'Custom Remote'
    form.provider_name = 'anthropic-compatible'
    form.model = 'claude-compatible'
    form.api_profile = 'custom_http'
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

    expect(validateForm(form, { isEditing: true })).toContain(
      'API profile custom_http is not supported for remote hosting',
    )
    form.api_profile = AI_BACKEND_API_PROFILES.CHAT_HTTP
    expect(validateForm(form, { isEditing: true })).toEqual([])
    expect(buildPayload(form).provider_name).toBe('anthropic-compatible')
    form.provider_name = 'Invalid Provider'
    expect(() => buildPayload(form)).toThrow('Provider must be a lowercase identifier')
  })

  it('rehydrates local llamacpp form fields from typed local config before legacy metadata fallback', () => {
    const backend: AiBackendSummary = {
      backend_id: 'backend-local-1',
      display_name: 'Local llama.cpp',
      provider_name: AI_BACKEND_PROVIDERS.LLAMACPP,
      model: 'llama3.1',
      hosting: 'local',
      api_profile: AI_BACKEND_API_PROFILES.LLAMACPP,
      desired_state: 'enabled',
      management_mode: 'sms_local',
      credential_ref: null,
      spec: {
        name: 'backend-local-1',
        api_profile: AI_BACKEND_API_PROFILES.LLAMACPP,
        operations: ['chat_completions'],
        features: [],
        transports: ['http'],
        weight: 100,
        priority: 0,
        base_url: 'http://127.0.0.1:8080/v1',
        provider_name: AI_BACKEND_PROVIDERS.LLAMACPP,
        model: 'llama3.1',
        credential_ref: null,
        origin: 0,
        deployment_id: '',
      },
      local: {
        runtime: 'llamacpp',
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
      provider_name: AI_BACKEND_PROVIDERS.OPENAI,
      model: 'gpt-4o-mini',
      hosting: 'remote',
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
      desired_state: 'enabled',
      management_mode: 'sms_remote',
      credential_ref: null,
      spec: {
        name: 'backend-remote-1',
        api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
        operations: ['legacy_operation'],
        features: ['legacy_feature'],
        transports: ['legacy_transport'],
        weight: 120,
        priority: 5,
        base_url: 'https://legacy.example.com/v1',
        provider_name: AI_BACKEND_PROVIDERS.OPENAI,
        model: 'gpt-4o-mini',
        credential_ref: 'legacy-credential',
        origin: 0,
        deployment_id: '',
      },
      remote: {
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

  it('rehydrates remote qwen form fields from typed remote config before legacy spec fallback', () => {
    const backend: AiBackendSummary = {
      backend_id: 'backend-qwen-1',
      display_name: 'Remote Qwen Realtime ASR',
      provider_name: AI_BACKEND_PROVIDERS.QWEN,
      model: 'qwen3-asr-flash-realtime',
      hosting: 'remote',
      api_profile: AI_BACKEND_API_PROFILES.RT_ASR_QWEN_WS,
      desired_state: 'enabled',
      management_mode: 'sms_remote',
      credential_ref: null,
      spec: {
        name: 'backend-qwen-1',
        api_profile: AI_BACKEND_API_PROFILES.RT_ASR_QWEN_WS,
        operations: ['legacy_operation'],
        features: ['legacy_feature'],
        transports: ['legacy_transport'],
        weight: 150,
        priority: 3,
        base_url: 'https://legacy.qwen.example/v1',
        provider_name: 'qwen',
        model: 'qwen3-asr-flash-realtime',
        credential_ref: 'legacy-credential',
        origin: 0,
        deployment_id: '',
      },
      remote: {
        config: {
          base_url: 'https://maas.qianwenaiapi.com/compatible-mode/v1',
          credential_ref: 'dashscope-prod',
          operations: ['speech_to_text'],
          features: [],
          transports: ['websocket'],
        },
      },
      metadata: {},
      labels: {},
      generation: 1,
      created_at_ms: 0,
      updated_at_ms: 0,
    }

    const form = formFromBackend(backend)

    expect(validateForm(form)).not.toContain('Provider qwen is not supported for remote backends')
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
      provider_name: 'deepseek',
      model: 'deepseek-chat',
      hosting: 'remote',
      api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
      desired_state: 'enabled',
      management_mode: 'sms_remote',
      credential_ref: null,
      spec: {
        name: 'backend-deepseek-1',
        api_profile: AI_BACKEND_API_PROFILES.CHAT_HTTP,
        operations: ['legacy_operation'],
        features: ['legacy_feature'],
        transports: ['legacy_transport'],
        weight: 100,
        priority: 0,
        base_url: 'https://legacy.deepseek.example/v1',
        provider_name: 'deepseek',
        model: 'deepseek-chat',
        credential_ref: 'legacy-deepseek',
        origin: 0,
        deployment_id: '',
      },
      remote: {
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

    expect(form.provider_name).toBe('deepseek')
    expect(form.credential_ref).toBe('deepseek-prod')
    expect(form.base_url).toBe('https://api.deepseek.com/v1')
    expect(form.operations).toBe('chat_completions')
    expect(form.features).toBe('supports_tools')
    expect(form.transports).toBe('http')
  })
})
