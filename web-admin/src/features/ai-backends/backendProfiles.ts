// Resolve local UI messages at invocation time, not module initialization.
// 本地界面文案在调用时解析，不在模块初始化时固化。
import { i18n } from '../../i18n'
/**
 * Protocol constraints and optional presets shared by editor flows and tests.
 * 编辑流与测试共享的协议约束与可选预设。
 */

import type { AiBackendHosting } from '@/api/ai-backends'

export const AI_BACKEND_API_PROFILES = {
  CHAT_HTTP: 'chat_http',
  RT_ASR_OPENAI_WS: 'rt_asr_openai_ws',
  RT_ASR_QWEN_WS: 'rt_asr_qwen_ws',
  ASR_OPENAI_HTTP: 'asr_openai_http',
  ASR_QWEN_HTTP: 'asr_qwen_http',
  OLLAMA_CHAT: 'ollama_chat',
  LLAMACPP: 'llamacpp',
  VLLM: 'vllm',
} as const

export const AI_BACKEND_PROVIDERS = {
  OPENAI: 'openai',
  QWEN: 'qwen',
  OLLAMA: 'ollama',
  LLAMACPP: 'llamacpp',
  VLLM: 'vllm',
} as const

export type AiBackendApiProfileId =
  (typeof AI_BACKEND_API_PROFILES)[keyof typeof AI_BACKEND_API_PROFILES]
export type AiBackendProviderNameId = string

// Profiles constrain hosting, not provider identity.
// Profile 约束 hosting，不约束厂商身份。
export const API_PROFILE_OPTIONS: Record<AiBackendHosting, AiBackendApiProfileId[]> = {
  remote: ['chat_http', 'asr_openai_http', 'asr_qwen_http', 'rt_asr_openai_ws', 'rt_asr_qwen_ws', 'ollama_chat'],
  local: ['llamacpp', 'vllm', 'ollama_chat'],
}

export type BackendProfileDefaults = {
  operations: string[]
  transports: string
  features: string
  base_url: string
  model: string
}

export const REMOTE_PROVIDER_OPTIONS: string[] = [
  AI_BACKEND_PROVIDERS.OPENAI,
  AI_BACKEND_PROVIDERS.QWEN,
  AI_BACKEND_PROVIDERS.OLLAMA,
]

export const LOCAL_PROVIDER_OPTIONS: string[] = [
  AI_BACKEND_PROVIDERS.LLAMACPP,
  AI_BACKEND_PROVIDERS.VLLM,
]

export const AI_BACKEND_PROVIDER_LABELS: Record<string, string> = {
  [AI_BACKEND_PROVIDERS.OPENAI]: 'OpenAI',
  [AI_BACKEND_PROVIDERS.QWEN]: 'Qwen',
  [AI_BACKEND_PROVIDERS.OLLAMA]: 'Ollama',
  [AI_BACKEND_PROVIDERS.LLAMACPP]: 'llama.cpp',
  [AI_BACKEND_PROVIDERS.VLLM]: 'vLLM',
}

/**
 * Renders a stable provider label for UI surfaces.
 * 为 UI 表面提供稳定的 provider 文案。
 */
export function getAiBackendProviderLabel(providerName: string): string {
  const name = providerName.trim()
  return AI_BACKEND_PROVIDER_LABELS[name] || name
}

const DEFAULT_TOOL_CALLING_CHAT_PROVIDERS: ReadonlySet<string> = new Set([
  AI_BACKEND_PROVIDERS.OPENAI,
  AI_BACKEND_PROVIDERS.QWEN,
])

/**
 * Reports whether one provider-name / api-profile combination defaults to
 * `supports_tools` for chat backends.
 * 判断某个 provider_name / api_profile 组合是否会为 chat backend 默认启用
 * `supports_tools`。
 */
export function defaultsSupportsTools(providerName: string, apiProfile: string): boolean {
  return (
    apiProfile === AI_BACKEND_API_PROFILES.CHAT_HTTP &&
    DEFAULT_TOOL_CALLING_CHAT_PROVIDERS.has(providerName.trim())
  )
}

/**
 * Explains whether the current provider preset enables `supports_tools` by
 * default for chat backends.
 * 说明当前 provider 预设是否会为 chat backend 默认启用 `supports_tools`。
 */
export function getSupportsToolsDefaultHelperText(
  providerName: string,
  apiProfile: string,
): string | null {
  if (defaultsSupportsTools(providerName, apiProfile)) {
    return i18n.t('ai-backends:format_v0_chat_presets_enable_supports_tools_by_default_turn_it_off_only_when_the_target_endpoint_does_not_implement_tool_calling', { v0: getAiBackendProviderLabel(providerName) })
  }
  return null
}

export const API_PROFILE_BASE_DEFAULTS: Record<
  AiBackendApiProfileId,
  Omit<BackendProfileDefaults, 'base_url' | 'model'>
> = {
  // File transcription is HTTP, but is not a chat capability.
  // 文件转写使用 HTTP，但不属于聊天能力。
  [AI_BACKEND_API_PROFILES.ASR_OPENAI_HTTP]: {
    operations: ['speech_to_text'], transports: 'http', features: '',
  },
  [AI_BACKEND_API_PROFILES.ASR_QWEN_HTTP]: {
    operations: ['speech_to_text'], transports: 'http', features: '',
  },
  [AI_BACKEND_API_PROFILES.CHAT_HTTP]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
  [AI_BACKEND_API_PROFILES.RT_ASR_OPENAI_WS]: {
    operations: ['speech_to_text'],
    transports: 'websocket',
    features: '',
  },
  [AI_BACKEND_API_PROFILES.RT_ASR_QWEN_WS]: {
    operations: ['speech_to_text'],
    transports: 'websocket',
    features: '',
  },
  [AI_BACKEND_API_PROFILES.OLLAMA_CHAT]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
  [AI_BACKEND_API_PROFILES.LLAMACPP]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
  [AI_BACKEND_API_PROFILES.VLLM]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
}

export const API_PROFILE_PROVIDER_DEFAULTS: Record<
  AiBackendHosting,
  Record<
    string,
    Partial<
      Record<AiBackendApiProfileId, Pick<BackendProfileDefaults, 'base_url' | 'model' | 'features'>>
    >
  >
> = {
  remote: {
    [AI_BACKEND_PROVIDERS.OPENAI]: {
      [AI_BACKEND_API_PROFILES.ASR_OPENAI_HTTP]: {
        base_url: 'https://api.openai.com/v1', model: 'gpt-transcribe', features: '',
      },
      [AI_BACKEND_API_PROFILES.CHAT_HTTP]: {
        base_url: 'https://api.openai.com/v1',
        model: '',
        features: 'supports_tools',
      },
      [AI_BACKEND_API_PROFILES.RT_ASR_OPENAI_WS]: {
        base_url: 'https://api.openai.com/v1',
        model: 'gpt-4o-mini-transcribe',
        features: '',
      },
    },
    [AI_BACKEND_PROVIDERS.QWEN]: {
      [AI_BACKEND_API_PROFILES.ASR_QWEN_HTTP]: {
        base_url: 'https://cn-beijing.maas.qianwenaiapi.com/api/v1',
        model: 'qwen-audio-3.0-asr-flash-filetrans', features: '',
      },
      [AI_BACKEND_API_PROFILES.CHAT_HTTP]: {
        base_url: 'https://cn-beijing.maas.qianwenaiapi.com/compatible-mode/v1',
        model: 'qwen4-max',
        features: 'supports_tools',
      },
      [AI_BACKEND_API_PROFILES.RT_ASR_QWEN_WS]: {
        base_url: 'https://maas.qianwenaiapi.com/compatible-mode/v1',
        model: 'qwen3-asr-flash-realtime',
        features: '',
      },
    },
    [AI_BACKEND_PROVIDERS.OLLAMA]: {
      [AI_BACKEND_API_PROFILES.OLLAMA_CHAT]: {
        base_url: 'http://127.0.0.1:11434',
        model: '',
        features: '',
      },
    },
  },
  local: {
    [AI_BACKEND_PROVIDERS.LLAMACPP]: {
      [AI_BACKEND_API_PROFILES.LLAMACPP]: {
        base_url: '',
        model: '',
        features: '',
      },
    },
    [AI_BACKEND_PROVIDERS.VLLM]: {
      [AI_BACKEND_API_PROFILES.VLLM]: {
        base_url: '',
        model: '',
        features: '',
      },
    },
  },
}

/**
 * Both editors enforce implemented protocol capabilities, not vendor presets.
 * 两种编辑器都校验已实现的协议能力，不依赖厂商预设。
 */
export function validateProfileCapabilities(
  apiProfile: string,
  operations: string[],
  transports: string[],
): string[] {
  const errors: string[] = []
  const profile = API_PROFILE_BASE_DEFAULTS[apiProfile as keyof typeof API_PROFILE_BASE_DEFAULTS]
  if (operations.length === 0) errors.push(i18n.t('ai-backends:message_at_least_one_operation_is_required'))
  if (transports.length === 0) errors.push(i18n.t('ai-backends:message_at_least_one_transport_is_required'))
  if (!profile) return [...errors, i18n.t('ai-backends:format_unsupported_api_profile_v0', { v0: apiProfile })]
  if (operations.some((operation) => !profile.operations.includes(operation))) {
    errors.push(i18n.t('ai-backends:format_api_profile_v0_requires_operations_v1', { v0: apiProfile, v1: profile.operations.join(', ') }))
  }
  if (transports.some((transport) => transport !== profile.transports)) {
    errors.push(i18n.t('ai-backends:format_api_profile_v0_requires_transport_v1', { v0: apiProfile, v1: profile.transports }))
  }
  return errors
}
