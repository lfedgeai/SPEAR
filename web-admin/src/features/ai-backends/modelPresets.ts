import type { AiBackendApiProfileId } from './backendProfiles'

// Suggestions describe a provider's API, not what an account can access.
// 推荐项描述厂商接口，不代表当前账号有权使用这些模型。
function preset(defaultModel: string, ...alternatives: string[]) {
  return { defaultModel, candidates: [...new Set([defaultModel, ...alternatives])] }
}

type ProviderPresets = Partial<Record<AiBackendApiProfileId, ReturnType<typeof preset>>>

const presets = new Map<string, ProviderPresets>([
  ['openai', {
    // Active general-purpose text models supporting /v1/chat/completions.
    // 仅推荐支持 /v1/chat/completions 且未弃用的通用文本模型。
    chat_http: preset(
      'gpt-6.2-sol', 'gpt-6.3-astra', 'gpt-6.1-terra', 'gpt-6-luna',
      'gpt-6.2-astra', 'gpt-6-astra', 'gpt-6.1-sol', 'gpt-6-sol',
      'gpt-5.6-sol', 'gpt-5.6-terra', 'gpt-5.6-luna', 'gpt-5.5',
      'gpt-5.4', 'gpt-5.4-mini', 'gpt-5.2',
    ),
    asr_openai_http: preset('gpt-transcribe'),
    rt_asr_openai_ws: preset('gpt-transcribe', 'gpt-live-transcribe', 'gpt-realtime-whisper'),
  }],
  ['deepseek', { chat_http: preset('deepseek-flash', 'deepseek-v4-pro') }],
  // tokenrhythm.studio/models: text cards with OpenAI chat support (not decision models).
  // 取官网文本分类中支持 OpenAI 聊天协议的模型，不含专用决策模型。
  ['tokenrhythm', {
    chat_http: preset(
      'neohorse-1.6-flash',
      'deepseek-flash', 'deepseek-v4-flash-0731', 'deepseek-v4-pro-0813',
      'deepseek-v4.1-flash-1017', 'deepseek-v4.1-flash-1214',
      'glm-5.1', 'glm-5.2', 'glm-5.3', 'glm-5.3-flash', 'glm-5.3-flashx', 'glm-5.4',
      'hy4', 'kimi-k2.6', 'kimi-k2.7-code', 'kimi-k3', 'kimi-k3.1-pro',
      'ling-3.1-flash', 'longcat-2.0', 'mimo-v2.6-flash', 'mimo-v2.6-pro',
      'minimax-m2.7', 'minimax-m3.1-flash', 'qwen3.7-flash', 'qwen3.7-max',
      'qwen3.8-27b', 'qwen3.8-flash', 'qwen3.8-max', 'qwen4-max',
      'seed-2.1-pro', 'seed-2.1-turbo', 'step-5', 'xing4.1-preview',
    ),
  }],
  ['qwen', {
    // Beijing catalog: general-purpose Qwen text/code models, excluding retiring entries.
    // 北京地域目录：推荐通用 Qwen 文本与代码模型，不含即将下线的条目。
    chat_http: preset(
      'qwen4-max', 'qwen4-35b-a3b',
      'qwen3.8-max', 'qwen3.8-flash', 'qwen3.8-2.4t-a95b',
      'qwen3.7-max', 'qwen3.7-plus', 'qwen3.7-flash',
      'qwen3.6-plus', 'qwen3.6-flash', 'qwen3.6-27b',
    ),
    asr_qwen_http: preset('qwen-audio-3.0-asr-flash-filetrans'),
    rt_asr_qwen_ws: preset('qwen3-asr-flash-realtime'),
  }],
])

export function modelPresetFor(provider: string, profile: string) {
  const profiles = presets.get(provider.trim())
  return profiles && Object.hasOwn(profiles, profile)
    ? profiles[profile as AiBackendApiProfileId]
    : undefined
}
