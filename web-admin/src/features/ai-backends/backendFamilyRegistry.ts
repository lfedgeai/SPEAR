/**
 * Canonical backend family registry shared by web-admin editor flows and tests.
 * web-admin 编辑流与测试共享的规范 backend family 注册表。
 */

import type { AiBackendHosting } from '@/api/ai-backends'

export const AI_BACKEND_FAMILIES = {
  CHAT_HTTP: 'chat_http',
  RT_ASR_OPENAI_WS: 'rt_asr_openai_ws',
  RT_ASR_QWEN_WS: 'rt_asr_qwen_ws',
  OLLAMA_CHAT: 'ollama_chat',
  LLAMACPP: 'llamacpp',
  VLLM: 'vllm',
} as const

export const AI_BACKEND_PROVIDER_FAMILIES = {
  OPENAI: 'openai',
  QWEN: 'qwen',
  OLLAMA: 'ollama',
  LLAMACPP: 'llamacpp',
  VLLM: 'vllm',
} as const

export const OPENAI_COMPATIBLE_PROVIDER_ALIASES = {
  DEEPSEEK: 'deepseek',
  OTHER_OPENAI_COMPATIBLE: 'other_openai_compatible',
} as const

export type AiBackendFamilyId =
  (typeof AI_BACKEND_FAMILIES)[keyof typeof AI_BACKEND_FAMILIES]
export type AiBackendProviderFamilyId =
  (typeof AI_BACKEND_PROVIDER_FAMILIES)[keyof typeof AI_BACKEND_PROVIDER_FAMILIES]

export type BackendKindDefaults = {
  operations: string[]
  transports: string
  features: string
  base_url: string
  model: string
}

const OPENAI_COMPATIBLE_PROVIDER_ALIAS_VALUES: ReadonlySet<string> = new Set([
  OPENAI_COMPATIBLE_PROVIDER_ALIASES.DEEPSEEK,
  OPENAI_COMPATIBLE_PROVIDER_ALIASES.OTHER_OPENAI_COMPATIBLE,
])

export const REMOTE_PROVIDER_FAMILY_OPTIONS: string[] = [
  AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
  AI_BACKEND_PROVIDER_FAMILIES.QWEN,
  AI_BACKEND_PROVIDER_FAMILIES.OLLAMA,
]

export const LOCAL_PROVIDER_FAMILY_OPTIONS: string[] = [
  AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
  AI_BACKEND_PROVIDER_FAMILIES.VLLM,
]

// Keep the structured-provider boundary in one place so form serialization and
// tests do not drift apart. / 将 structured-provider 边界集中到一个位置，
// 避免表单序列化与测试各自漂移。
export const STRUCTURED_REMOTE_PROVIDER_FAMILIES: ReadonlySet<string> = new Set([
  AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
  AI_BACKEND_PROVIDER_FAMILIES.OLLAMA,
])

export const OPENAI_COMPATIBLE_REMOTE_PROVIDER_FAMILIES: ReadonlySet<string> = new Set([
  AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
])

export const AI_BACKEND_PROVIDER_FAMILY_LABELS: Record<string, string> = {
  [AI_BACKEND_PROVIDER_FAMILIES.OPENAI]: 'OpenAI',
  [AI_BACKEND_PROVIDER_FAMILIES.QWEN]: 'Qwen',
  [AI_BACKEND_PROVIDER_FAMILIES.OLLAMA]: 'Ollama',
  [AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP]: 'llama.cpp',
  [AI_BACKEND_PROVIDER_FAMILIES.VLLM]: 'vLLM',
}

/**
 * Collapse UI aliases into one canonical provider-family key.
 * 将 UI 兼容别名收敛为单一的 canonical provider-family key。
 */
export function canonicalizeProviderFamily(value: string, hosting: AiBackendHosting): string {
  const normalized = value.trim().toLowerCase()
  if (hosting === 'remote' && OPENAI_COMPATIBLE_PROVIDER_ALIAS_VALUES.has(normalized)) {
    return AI_BACKEND_PROVIDER_FAMILIES.OPENAI
  }
  return normalized
}

/**
 * Resolve one backend record or form state to the canonical provider family
 * consumed by editor logic.
 * 将 backend 记录或表单状态解析为编辑器逻辑使用的 canonical provider family。
 */
export function resolveCanonicalProviderFamily(input: {
  hosting: AiBackendHosting
  provider?: string | null
  remote_provider_family?: string | null
  local_provider_family?: string | null
}): string {
  const hosting = input.hosting
  if (hosting === 'remote' && input.remote_provider_family?.trim()) {
    return canonicalizeProviderFamily(input.remote_provider_family, hosting)
  }
  if (hosting === 'local' && input.local_provider_family?.trim()) {
    return canonicalizeProviderFamily(input.local_provider_family, hosting)
  }
  return canonicalizeProviderFamily(input.provider || '', hosting)
}

/**
 * Renders a stable provider-family label for UI surfaces.
 * 为 UI 表面提供稳定的 provider-family 文案。
 */
export function getAiBackendProviderLabel(providerFamily: string): string {
  const canonical = canonicalizeProviderFamily(providerFamily, 'remote')
  return AI_BACKEND_PROVIDER_FAMILY_LABELS[canonical] || canonical
}

const DEFAULT_TOOL_CALLING_CHAT_PROVIDERS: ReadonlySet<string> = new Set([
  AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
  AI_BACKEND_PROVIDER_FAMILIES.QWEN,
])

/**
 * Reports whether one provider-family/backend-kind combination defaults to
 * `supports_tools` for chat backends.
 * 判断某个 provider-family/backend-kind 组合是否会为 chat backend 默认启用
 * `supports_tools`。
 */
export function defaultsSupportsTools(providerFamily: string, backendKind: string): boolean {
  const canonicalProviderFamily = canonicalizeProviderFamily(providerFamily, 'remote')
  return (
    backendKind === AI_BACKEND_FAMILIES.CHAT_HTTP &&
    DEFAULT_TOOL_CALLING_CHAT_PROVIDERS.has(canonicalProviderFamily)
  )
}

/**
 * Explains whether the current provider preset enables `supports_tools` by
 * default for chat backends.
 * 说明当前 provider 预设是否会为 chat backend 默认启用 `supports_tools`。
 */
export function getSupportsToolsDefaultHelperText(providerFamily: string, backendKind: string): string | null {
  const canonicalProviderFamily = canonicalizeProviderFamily(providerFamily, 'remote')
  if (defaultsSupportsTools(canonicalProviderFamily, backendKind)) {
    return `${getAiBackendProviderLabel(canonicalProviderFamily)} chat presets enable supports_tools by default. Turn it off only when the target endpoint does not implement tool calling.`
  }
  return null
}

export const BACKEND_FAMILY_OPTIONS: Record<AiBackendHosting, Record<string, AiBackendFamilyId[]>> = {
  remote: {
    [AI_BACKEND_PROVIDER_FAMILIES.OPENAI]: [
      AI_BACKEND_FAMILIES.CHAT_HTTP,
      AI_BACKEND_FAMILIES.RT_ASR_OPENAI_WS,
    ],
    [AI_BACKEND_PROVIDER_FAMILIES.QWEN]: [
      AI_BACKEND_FAMILIES.CHAT_HTTP,
      AI_BACKEND_FAMILIES.RT_ASR_QWEN_WS,
    ],
    [AI_BACKEND_PROVIDER_FAMILIES.OLLAMA]: [AI_BACKEND_FAMILIES.OLLAMA_CHAT],
  },
  local: {
    [AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP]: [AI_BACKEND_FAMILIES.LLAMACPP],
    [AI_BACKEND_PROVIDER_FAMILIES.VLLM]: [AI_BACKEND_FAMILIES.VLLM],
  },
}

export const BACKEND_FAMILY_BASE_DEFAULTS: Record<
  AiBackendFamilyId,
  Omit<BackendKindDefaults, 'base_url' | 'model'>
> = {
  [AI_BACKEND_FAMILIES.CHAT_HTTP]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
  [AI_BACKEND_FAMILIES.RT_ASR_OPENAI_WS]: {
    operations: ['speech_to_text'],
    transports: 'websocket',
    features: '',
  },
  [AI_BACKEND_FAMILIES.RT_ASR_QWEN_WS]: {
    operations: ['speech_to_text'],
    transports: 'websocket',
    features: '',
  },
  [AI_BACKEND_FAMILIES.OLLAMA_CHAT]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
  [AI_BACKEND_FAMILIES.LLAMACPP]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
  [AI_BACKEND_FAMILIES.VLLM]: {
    operations: ['chat_completions'],
    transports: 'http',
    features: '',
  },
}

export const BACKEND_FAMILY_PROVIDER_DEFAULTS: Record<
  AiBackendHosting,
  Record<string, Partial<Record<AiBackendFamilyId, Pick<BackendKindDefaults, 'base_url' | 'model' | 'features'>>>>
> = {
  remote: {
    [AI_BACKEND_PROVIDER_FAMILIES.OPENAI]: {
      [AI_BACKEND_FAMILIES.CHAT_HTTP]: {
        base_url: 'https://api.openai.com/v1',
        model: '',
        features: 'supports_tools',
      },
      [AI_BACKEND_FAMILIES.RT_ASR_OPENAI_WS]: {
        base_url: 'https://api.openai.com/v1',
        model: 'gpt-4o-mini-transcribe',
        features: '',
      },
    },
    [AI_BACKEND_PROVIDER_FAMILIES.QWEN]: {
      [AI_BACKEND_FAMILIES.CHAT_HTTP]: {
        base_url: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
        model: 'qwen3.7-plus',
        features: 'supports_tools',
      },
      [AI_BACKEND_FAMILIES.RT_ASR_QWEN_WS]: {
        base_url: 'https://maas.qianwenaiapi.com/compatible-mode/v1',
        model: 'qwen3-asr-flash-realtime',
        features: '',
      },
    },
    [AI_BACKEND_PROVIDER_FAMILIES.OLLAMA]: {
      [AI_BACKEND_FAMILIES.OLLAMA_CHAT]: {
        base_url: 'http://127.0.0.1:11434',
        model: '',
        features: '',
      },
    },
  },
  local: {
    [AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP]: {
      [AI_BACKEND_FAMILIES.LLAMACPP]: {
        base_url: '',
        model: '',
        features: '',
      },
    },
    [AI_BACKEND_PROVIDER_FAMILIES.VLLM]: {
      [AI_BACKEND_FAMILIES.VLLM]: {
        base_url: '',
        model: '',
        features: '',
      },
    },
  },
}
