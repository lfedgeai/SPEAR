/**
 * Template-first backend creation presets and registry helpers.
 * Web Admin 的 template-first backend 创建预设与注册表辅助函数。
 */

import type { AiBackendHosting } from '@/api/ai-backends'

import { AI_BACKEND_FAMILIES, AI_BACKEND_PROVIDER_FAMILIES } from './backendFamilyRegistry'
import { guidedField, type GuidedTemplateFieldConfig } from './guidedTemplateSchema'

export type {
  GuidedTemplateFieldDefinition,
  GuidedTemplateFieldKey,
  GuidedTemplateFormState,
} from './guidedTemplateSchema'

export type AiBackendTemplateId =
  | 'openai-api'
  | 'deepseek-api'
  | 'tokenrhythm-api'
  | 'openai-compatible'
  | 'qwen-api'
  | 'openai-asr'
  | 'qwen-asr'
  | 'ollama-remote'
  | 'llama-cpp-local'
  | 'vllm-local'
  | 'openai-realtime-asr'
  | 'qwen-realtime-asr'
  | 'custom-backend'

export type AiBackendTemplateScenario = 'chat' | 'asr' | 'realtime_asr' | 'advanced'

type AiBackendTemplateBase = {
  id: AiBackendTemplateId
  title: string
  summary: string
  scenario: AiBackendTemplateScenario
  setup_hint: string
  editor_title: string
  editor_description: string
  submit_label: string
}

export type GuidedAiBackendTemplatePreset = AiBackendTemplateBase & {
  input_mode: 'guided'
  hosting: AiBackendHosting
  provider: string
  backend_kind: string
  defaults_override?: {
    operations?: string[]
    transports?: string[]
    features?: string[]
    base_url?: string
    model?: string
  }
  guided_fields: GuidedTemplateFieldConfig[]
  placement_scope: 'all_nodes' | 'single_node'
  strategy_id:
    | 'structured_openai_remote'
    | 'top_level_remote'
    | 'structured_ollama_remote'
    | 'llamacpp_local'
    | 'vllm_local'
}

export type CustomAiBackendTemplatePreset = AiBackendTemplateBase & {
  input_mode: 'custom'
}

export type AiBackendTemplatePreset =
  | GuidedAiBackendTemplatePreset
  | CustomAiBackendTemplatePreset

export const AI_BACKEND_TEMPLATES: AiBackendTemplatePreset[] = [
  {
    id: 'openai-api',
    title: 'OpenAI API',
    summary: 'Best for official OpenAI chat endpoints with tool-calling defaults enabled.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
    backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'structured_openai_remote',
    setup_hint: 'Base URL, model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the OpenAI API template with official endpoint defaults and tool-calling enabled by default.',
    submit_label: 'Create Backend',
  },
  {
    id: 'deepseek-api',
    title: 'DeepSeek API',
    summary: 'Best for official DeepSeek chat endpoints with tool-calling defaults enabled.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
    backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    defaults_override: {
      base_url: 'https://api.deepseek.com/v1',
      model: 'deepseek-chat',
      features: ['supports_tools'],
    },
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'structured_openai_remote',
    setup_hint: 'Base URL, model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the DeepSeek API template with official endpoint defaults and tool-calling enabled by default.',
    submit_label: 'Create Backend',
  },
  {
    id: 'tokenrhythm-api',
    title: 'TokenRhythm API',
    summary:
      'Use for TokenRhythm chat endpoints that expose an OpenAI-compatible /v1/chat/completions API with bearer-token auth.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
    backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    defaults_override: {
      base_url: 'https://tokenrhythm.studio/v1',
    },
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'structured_openai_remote',
    setup_hint: 'TokenRhythm base URL, model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the TokenRhythm template with the hosted /v1 endpoint prefilled, then provide the model and bearer-token credential reference before saving.',
    submit_label: 'Create Backend',
  },
  {
    id: 'qwen-api',
    title: 'Qwen API',
    summary: 'Best for DashScope-compatible Qwen chat backends with tool-calling defaults applied.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.QWEN,
    backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'top_level_remote',
    setup_hint: 'Model and credential reference for DashScope-compatible endpoints',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the Qwen API template with the standard chat defaults, then update the model or family if needed.',
    submit_label: 'Create Backend',
  },
  {
    id: 'openai-compatible',
    title: 'Other OpenAI Compatible',
    summary: 'Use for OpenAI-style gateways, hosted APIs, and internal proxies when the provider is not OpenAI or DeepSeek.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
    backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    defaults_override: {
      base_url: '',
      model: '',
    },
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'structured_openai_remote',
    setup_hint: 'Base URL, model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the generic OpenAI-compatible template, then adjust the endpoint, model, and credentials before saving.',
    submit_label: 'Create Backend',
  },
  {
    id: 'openai-asr',
    title: 'OpenAI ASR',
    summary: 'Use for OpenAI-compatible HTTP speech-to-text endpoints for file or request-based transcription.',
    scenario: 'asr',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
    backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    defaults_override: {
      operations: ['speech_to_text'],
      transports: ['http'],
      model: 'gpt-4o-mini-transcribe',
    },
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'structured_openai_remote',
    setup_hint: 'Base URL, transcription model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the OpenAI ASR template for standard HTTP speech-to-text flows without realtime websocket setup.',
    submit_label: 'Create Backend',
  },
  {
    id: 'qwen-asr',
    title: 'Qwen ASR',
    summary: 'Use for Qwen HTTP speech-to-text endpoints when you want non-realtime transcription.',
    scenario: 'asr',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.QWEN,
    backend_kind: AI_BACKEND_FAMILIES.CHAT_HTTP,
    defaults_override: {
      operations: ['speech_to_text'],
      transports: ['http'],
    },
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'top_level_remote',
    setup_hint: 'Base URL, transcription model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the Qwen ASR template for request-based speech-to-text flows over the standard HTTP API shape.',
    submit_label: 'Create Backend',
  },
  {
    id: 'ollama-remote',
    title: 'Ollama Endpoint',
    summary: 'Use for a reachable Ollama HTTP endpoint that should be placed onto selected nodes.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.OLLAMA,
    backend_kind: AI_BACKEND_FAMILIES.OLLAMA_CHAT,
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'structured_ollama_remote',
    setup_hint: 'Base URL and model for an Ollama server',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the Ollama template and point it at the endpoint that should serve requests through the control plane.',
    submit_label: 'Create Backend',
  },
  {
    id: 'llama-cpp-local',
    title: 'llama.cpp Runtime',
    summary: 'Use for node-local llama.cpp runtimes that download or mount one model per placement.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'local',
    provider: AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
    backend_kind: AI_BACKEND_FAMILIES.LLAMACPP,
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('node_uuid', { required: true }),
      guidedField('model_url'),
      guidedField('model_path'),
    ],
    placement_scope: 'single_node',
    strategy_id: 'llamacpp_local',
    setup_hint: 'Model URL or local model path on the target node',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the llama.cpp runtime template, then provide the model source and target node placement.',
    submit_label: 'Create Backend',
  },
  {
    id: 'vllm-local',
    title: 'vLLM Runtime',
    summary: 'Use for node-local vLLM runtimes when a lightweight scaffolded local backend is enough.',
    scenario: 'chat',
    input_mode: 'guided',
    hosting: 'local',
    provider: AI_BACKEND_PROVIDER_FAMILIES.VLLM,
    backend_kind: AI_BACKEND_FAMILIES.VLLM,
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('node_uuid', { required: true }),
    ],
    placement_scope: 'single_node',
    strategy_id: 'vllm_local',
    setup_hint: 'Model name and the node that should host the runtime',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the vLLM runtime template and keep only the minimal placement and routing settings you need.',
    submit_label: 'Create Backend',
  },
  {
    id: 'openai-realtime-asr',
    title: 'OpenAI Realtime ASR',
    summary: 'Use for OpenAI-compatible realtime speech recognition over WebSocket.',
    scenario: 'realtime_asr',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
    backend_kind: AI_BACKEND_FAMILIES.RT_ASR_OPENAI_WS,
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'structured_openai_remote',
    setup_hint: 'Base URL, realtime ASR model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the OpenAI realtime ASR template with websocket defaults for low-latency speech recognition.',
    submit_label: 'Create Backend',
  },
  {
    id: 'qwen-realtime-asr',
    title: 'Qwen Realtime ASR',
    summary: 'Use for Qwen realtime speech recognition endpoints with websocket transport defaults.',
    scenario: 'realtime_asr',
    input_mode: 'guided',
    hosting: 'remote',
    provider: AI_BACKEND_PROVIDER_FAMILIES.QWEN,
    backend_kind: AI_BACKEND_FAMILIES.RT_ASR_QWEN_WS,
    guided_fields: [
      guidedField('display_name', { required: true }),
      guidedField('model', { required: true }),
      guidedField('base_url', { required: true }),
      guidedField('credential_ref'),
    ],
    placement_scope: 'all_nodes',
    strategy_id: 'top_level_remote',
    setup_hint: 'Base URL, realtime ASR model, and a credential reference',
    editor_title: 'Add Backend from Template',
    editor_description:
      'Start from the Qwen realtime ASR template with the provider defaults for websocket speech recognition.',
    submit_label: 'Create Backend',
  },
  {
    id: 'custom-backend',
    title: 'Custom Backend',
    summary:
      'Use the full editor for uncommon providers, advanced placement, labels, metadata, and transport details.',
    scenario: 'advanced',
    input_mode: 'custom',
    setup_hint: 'All backend fields, placement controls, and advanced runtime options',
    editor_title: 'Create Custom Backend',
    editor_description:
      'Open the full backend editor when the guided templates are too constrained for your provider or routing needs.',
    submit_label: 'Create Backend',
  },
]

export function listAiBackendTemplatesByScenario(
  scenario: AiBackendTemplateScenario,
): AiBackendTemplatePreset[] {
  return AI_BACKEND_TEMPLATES.filter((template) => template.scenario === scenario)
}

export function getAiBackendTemplate(
  templateId: AiBackendTemplateId,
): AiBackendTemplatePreset | undefined {
  return AI_BACKEND_TEMPLATES.find((template) => template.id === templateId)
}

export function resolveGuidedTemplatePlacementSummary(
  template: GuidedAiBackendTemplatePreset,
): string {
  return template.placement_scope === 'all_nodes' ? 'All nodes' : 'Single node'
}
