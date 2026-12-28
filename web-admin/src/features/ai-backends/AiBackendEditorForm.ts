import { modelPresetFor } from './modelPresets'
// Resolve local UI messages at invocation time, not module initialization.
// 本地界面文案在调用时解析，不在模块初始化时固化。
import { i18n } from '../../i18n'
/**
 * AI backend editor form state, defaults, and serialization helpers.
 * AI backend 编辑表单的状态、默认值与序列化辅助逻辑。
 */

import type {
  AiBackendSummary,
  AiBackendDesiredState,
  AiBackendHosting,
  WriteAiBackendInput,
} from '@/api/ai-backends'
import type { NodeSummary } from '@/api/types'
import {
  AI_BACKEND_PROVIDERS,
  AI_BACKEND_API_PROFILES,
  API_PROFILE_BASE_DEFAULTS,
  API_PROFILE_OPTIONS,
  API_PROFILE_PROVIDER_DEFAULTS,
  validateProfileCapabilities,
  LOCAL_PROVIDER_OPTIONS,
  REMOTE_PROVIDER_OPTIONS,
  type BackendProfileDefaults,
} from './backendProfiles'

export type PlacementScope = 'all_nodes' | 'single_node' | 'selected_nodes'

export type PlacementPolicyInput = {
  scope: PlacementScope
  desired_state: AiBackendDesiredState
  node_uuids: string[]
  weight_override?: number
  priority_override?: number
}

export type AiBackendEditorFormState = {
  display_name: string
  provider_name: string
  model: string
  hosting: AiBackendHosting
  api_profile: string
  credential_ref: string
  desired_state: AiBackendDesiredState
  base_url: string
  operations: string
  features: string
  transports: string
  weight: string
  priority: string
  labels: string
  metadata: string
  model_url: string
  model_path: string
  skip_download: boolean
  download_timeout_s: string
  threads: string
  ctx_size: string
  placement_scope: PlacementScope
  placement_state: AiBackendDesiredState
  placement_node_uuid: string
  placement_node_uuids: string
  placement_weight_override: string
  placement_priority_override: string
}

export const TRANSPORT_OPTIONS: string[] = ['http', 'websocket']
export const FEATURE_OPTIONS: string[] = ['stream', 'supports_tools', 'supports_json_schema']
export const OPERATION_OPTIONS: string[] = [
  'chat_completions',
  'embeddings',
  'image_generation',
  'speech_to_text',
  'text_to_speech',
]

export function providerOptionsForHosting(hosting: AiBackendHosting, currentProvider?: string) {
  const base = hosting === 'local' ? [...LOCAL_PROVIDER_OPTIONS] : [...REMOTE_PROVIDER_OPTIONS]
  const normalizedCurrent = (currentProvider || '').trim()
  if (normalizedCurrent && !base.includes(normalizedCurrent)) {
    return [normalizedCurrent, ...base]
  }
  return base
}

export function defaultProviderForHosting(hosting: AiBackendHosting): string {
  return hosting === 'local' ? AI_BACKEND_PROVIDERS.LLAMACPP : AI_BACKEND_PROVIDERS.OPENAI
}

export function apiProfileOptionsFor(hosting: AiBackendHosting, currentProfile?: string) {
  const options: string[] = [...API_PROFILE_OPTIONS[hosting]]
  const normalizedCurrent = (currentProfile || '').trim()
  if (normalizedCurrent && !options.includes(normalizedCurrent)) {
    return [normalizedCurrent, ...options]
  }
  return options
}

export function defaultApiProfileFor(hosting: AiBackendHosting, provider: string) {
  const preset = API_PROFILE_PROVIDER_DEFAULTS[hosting]?.[provider]
  // Profile priority is explicit; adding preset data must not change the default operation.
  // Profile 优先级显式定义，新增预设数据不能改变默认操作类型。
  const profiles = API_PROFILE_OPTIONS[hosting]
  return profiles.find((profile) => preset?.[profile]) || profiles[0] || ''
}

export function defaultsForProfile(
  hosting: AiBackendHosting,
  provider: string,
  apiProfile: string,
): BackendProfileDefaults {
  const providerName = provider.trim()
  const base = API_PROFILE_BASE_DEFAULTS[apiProfile as keyof typeof API_PROFILE_BASE_DEFAULTS]
  const providerDefaults =
    API_PROFILE_PROVIDER_DEFAULTS[hosting]?.[providerName]?.[
      apiProfile as keyof (typeof API_PROFILE_PROVIDER_DEFAULTS)[AiBackendHosting][string]
    ]
  if (base) {
    return {
      base_url: '',
      model: modelPresetFor(providerName, apiProfile)?.defaultModel ?? '',
      ...base,
      ...providerDefaults,
    }
  }
  return {
    operations: [],
    transports: '',
    features: '',
    base_url: '',
    model: '',
  }
}

export function splitCsv(value: string): string[] {
  return value
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean)
}

export function toggleCsvValue(csv: string, value: string, checked: boolean) {
  const current = new Set(splitCsv(csv))
  if (checked) {
    current.add(value)
  } else {
    current.delete(value)
  }
  return Array.from(current).join(', ')
}

function joinCsv(values?: string[] | null): string {
  return (values || []).join(', ')
}

function optionalString(value?: string | null): string {
  return value?.trim() || ''
}

function optionalNumberString(value?: number | null): string {
  return value === undefined || value === null ? '' : String(value)
}

export function emptyForm(hosting: AiBackendHosting = 'remote'): AiBackendEditorFormState {
  const provider = defaultProviderForHosting(hosting)
  const apiProfile = defaultApiProfileFor(hosting, provider)
  const defaults = defaultsForProfile(hosting, provider, apiProfile)
  return {
    display_name: '',
    provider_name: provider,
    model: defaults.model,
    hosting,
    api_profile: apiProfile,
    credential_ref: '',
    desired_state: 'enabled',
    base_url: defaults.base_url,
    operations: defaults.operations.join(', '),
    features: defaults.features,
    transports: defaults.transports,
    weight: '100',
    priority: '0',
    labels: '',
    metadata: '{}',
    model_url: '',
    model_path: '',
    skip_download: false,
    download_timeout_s: '',
    threads: '',
    ctx_size: '',
    placement_scope: hosting === 'local' ? 'single_node' : 'all_nodes',
    placement_state: 'enabled',
    placement_node_uuid: '',
    placement_node_uuids: '',
    placement_weight_override: '',
    placement_priority_override: '',
  }
}

export function formFromBackend(backend?: AiBackendSummary | null): AiBackendEditorFormState {
  if (!backend) return emptyForm()
  const metadata = JSON.stringify(backend.metadata || {}, null, 2)
  const resolvedHosting = backend.hosting === 'local' ? 'local' : 'remote'
  const remote = backend.remote?.config
  const local = backend.local?.runtime === 'llamacpp' ? backend.local.config : undefined
  const normalizedProvider = backend.provider_name
  const resolvedCredentialRef = optionalString(remote?.credential_ref ?? backend.credential_ref)
  const resolvedBaseUrl = optionalString(remote?.base_url ?? backend.spec?.base_url)
  const resolvedOperations = remote?.operations ?? backend.spec?.operations
  const resolvedFeatures = remote?.features ?? backend.spec?.features
  const resolvedTransports = remote?.transports ?? backend.spec?.transports
  const resolvedModelUrl = optionalString(local?.model_url)
  const resolvedModelPath = optionalString(local?.model_path)
  const resolvedSkipDownload = local?.skip_download ?? false
  const resolvedDownloadTimeout = optionalNumberString(local?.download_timeout_s)
  const resolvedThreads = optionalNumberString(local?.threads)
  const resolvedCtxSize = optionalNumberString(local?.ctx_size)
  return {
    display_name: backend.display_name || '',
    provider_name: normalizedProvider,
    model: backend.model || '',
    hosting: resolvedHosting,
    api_profile:
      backend.api_profile ||
      backend.spec?.api_profile ||
      defaultApiProfileFor(resolvedHosting, normalizedProvider),
    credential_ref: resolvedCredentialRef,
    desired_state: backend.desired_state === 'disabled' ? 'disabled' : 'enabled',
    base_url: resolvedBaseUrl,
    operations: joinCsv(resolvedOperations),
    features: joinCsv(resolvedFeatures),
    transports: joinCsv(resolvedTransports),
    weight: String(backend.spec?.weight ?? 100),
    priority: String(backend.spec?.priority ?? 0),
    labels: Object.entries(backend.labels || {})
      .map(([key, value]) => `${key}=${value}`)
      .join('\n'),
    metadata,
    model_url: resolvedModelUrl,
    model_path: resolvedModelPath,
    skip_download: resolvedSkipDownload,
    download_timeout_s: resolvedDownloadTimeout,
    threads: resolvedThreads,
    ctx_size: resolvedCtxSize,
    placement_scope: backend.hosting === 'local' ? 'single_node' : 'all_nodes',
    placement_state: 'enabled',
    placement_node_uuid: '',
    placement_node_uuids: '',
    placement_weight_override: '',
    placement_priority_override: '',
  }
}

export function defaultPlacementScopeForHosting(hosting: AiBackendHosting): PlacementScope {
  return hosting === 'local' ? 'single_node' : 'all_nodes'
}

export function toggleNodeValue(csv: string, nodeUuid: string, checked: boolean) {
  return toggleCsvValue(csv, nodeUuid, checked)
}

export function formatNodeLabel(node: NodeSummary) {
  if (node.name?.trim()) {
    return `${node.name.trim()} (${node.uuid})`
  }
  return node.uuid
}

export function parseLabels(value: string): Record<string, string> {
  const labels: Record<string, string> = {}
  for (const line of value.split('\n')) {
    const trimmed = line.trim()
    if (!trimmed) continue
    const sep = trimmed.indexOf('=')
    if (sep <= 0) {
      throw new Error(i18n.t('ai-backends:format_invalid_label_line_v0', { v0: trimmed }))
    }
    const key = trimmed.slice(0, sep).trim()
    const labelValue = trimmed.slice(sep + 1).trim()
    if (!key) {
      throw new Error(i18n.t('ai-backends:format_invalid_label_line_v0', { v0: trimmed }))
    }
    labels[key] = labelValue
  }
  return labels
}

export function parseMetadata(value: string): Record<string, unknown> {
  const trimmed = value.trim()
  if (!trimmed) return {}
  const parsed = JSON.parse(trimmed) as unknown
  if (!parsed || Array.isArray(parsed) || typeof parsed !== 'object') {
    throw new Error(i18n.t('ai-backends:message_metadata_must_be_a_json_object'))
  }
  return parsed as Record<string, unknown>
}

export function buildPayload(form: AiBackendEditorFormState): WriteAiBackendInput {
  if (!isValidProviderName(form.provider_name)) {
    throw new Error(i18n.t('ai-backends:message_provider_must_be_a_lowercase_identifier'))
  }
  const metadata = parseMetadata(form.metadata)
  const deleteMetadataKeys = (keys: string[]) => {
    for (const key of keys) {
      delete metadata[key]
    }
  }
  const basePayload: WriteAiBackendInput = {
    display_name: form.display_name.trim(),
    provider_name: form.provider_name.trim(),
    model: form.model.trim(),
    hosting: form.hosting,
    api_profile: form.api_profile.trim(),
    credential_ref: form.credential_ref.trim() || undefined,
    desired_state: form.desired_state,
    spec: {
      base_url: form.base_url.trim() || undefined,
      operations: splitCsv(form.operations),
      features: splitCsv(form.features),
      transports: splitCsv(form.transports),
      weight: Number(form.weight || '100'),
      priority: Number(form.priority || '0'),
    },
    labels: parseLabels(form.labels),
    metadata,
  }

  if (form.hosting === 'local' && form.api_profile === AI_BACKEND_API_PROFILES.LLAMACPP) {
    deleteMetadataKeys([
      'model_url',
      'model_path',
      'skip_download',
      'download_timeout_s',
      'server_mode',
      'server_cmd',
      'server_cmd_args',
      'threads',
      'ctx_size',
      'ready_probe',
      'start_timeout_s',
    ])
    return {
      ...basePayload,
      local: {
        runtime: 'llamacpp',
        config: {
          model_url: form.model_url.trim() || undefined,
          model_path: form.model_path.trim() || undefined,
          skip_download: form.skip_download || undefined,
          download_timeout_s: form.download_timeout_s.trim()
            ? Number(form.download_timeout_s)
            : undefined,
          threads: form.threads.trim() ? Number(form.threads) : undefined,
          ctx_size: form.ctx_size.trim() ? Number(form.ctx_size) : undefined,
        },
      },
    }
  }

  if (form.hosting === 'local' && form.api_profile === AI_BACKEND_API_PROFILES.VLLM) {
    deleteMetadataKeys(['mode', 'managed_externally'])
    return {
      ...basePayload,
      local: {
        runtime: 'vllm',
        config: { mode: 'external_endpoint' },
      },
    }
  }

  if (form.hosting === 'remote') {
    return {
      ...basePayload,
      credential_ref: undefined,
      spec: {
        ...basePayload.spec,
        base_url: undefined,
        operations: [],
        features: [],
        transports: [],
      },
      remote: {
        config: {
          base_url: form.base_url.trim() || undefined,
          credential_ref: form.credential_ref.trim() || undefined,
          operations: splitCsv(form.operations),
          features: splitCsv(form.features),
          transports: splitCsv(form.transports),
        },
      },
    }
  }

  return basePayload
}

function isValidHttpUrl(value: string): boolean {
  try {
    const url = new URL(value)
    return url.protocol === 'http:' || url.protocol === 'https:'
  } catch {
    return false
  }
}

// Match the backend identity grammar without maintaining a vendor whitelist.
// 与后端身份格式保持一致，不维护厂商白名单。
function isValidProviderName(value: string): boolean {
  return /^[a-z0-9][a-z0-9._-]*$/.test(value.trim())
}

export function validateForm(
  form: AiBackendEditorFormState,
  options?: { isEditing?: boolean; nodes?: NodeSummary[] },
): string[] {
  const errors: string[] = []
  const isEditing = !!options?.isEditing
  const nodes = options?.nodes || []
  if (!form.display_name.trim()) errors.push(i18n.t('ai-backends:message_display_name_is_required'))
  if (!form.provider_name.trim()) errors.push(i18n.t('ai-backends:message_provider_is_required'))
  if (form.provider_name.trim() && !isValidProviderName(form.provider_name)) {
    errors.push(i18n.t('ai-backends:message_provider_must_be_a_lowercase_identifier'))
  }
  if (!form.model.trim()) errors.push(i18n.t('ai-backends:message_model_is_required'))
  if (!form.api_profile.trim()) errors.push(i18n.t('ai-backends:message_api_profile_is_required'))
  if (
    form.api_profile.trim() &&
    !API_PROFILE_OPTIONS[form.hosting].some((profile) => profile === form.api_profile)
  ) {
    errors.push(
      i18n.t('ai-backends:format_api_profile_v0_is_not_supported_for_v1_hosting', { v0: form.api_profile.trim(), v1: form.hosting }),
    )
  }
  if (
    form.hosting === 'local' &&
    form.api_profile === AI_BACKEND_API_PROFILES.LLAMACPP &&
    !form.model_url.trim() &&
    !form.model_path.trim()
  ) {
    errors.push(i18n.t('ai-backends:message_model_url_or_model_path_is_required_for_local_llamacpp_backends'))
  }
  errors.push(...validateProfileCapabilities(
    form.api_profile, splitCsv(form.operations), splitCsv(form.transports),
  ))

  const baseUrl = form.base_url.trim()
  if (form.hosting === 'remote' && !baseUrl) {
    errors.push(i18n.t('ai-backends:message_base_url_is_required_for_remote_backends'))
  } else if (form.api_profile === AI_BACKEND_API_PROFILES.VLLM && !baseUrl) {
    errors.push(i18n.t('ai-backends:message_existing_endpoint_is_required_for_vllm_managed_process_launch_is_not_supported'))
  } else if (baseUrl && !isValidHttpUrl(baseUrl)) {
    errors.push(i18n.t('ai-backends:message_base_url_must_be_a_valid_http_s_url'))
  }
  if (form.model_url.trim() && !isValidHttpUrl(form.model_url.trim())) {
    errors.push(i18n.t('ai-backends:message_model_url_must_be_a_valid_http_s_url'))
  }
  const integerFields: Array<{
    label: string
    value: string
    nonNegative?: boolean
    positive?: boolean
  }> = [
    { label: i18n.t('ai-backends:message_download_timeout'), value: form.download_timeout_s, positive: true },
    { label: i18n.t('ai-backends:message_threads'), value: form.threads, positive: true },
    { label: i18n.t('ai-backends:message_context_size'), value: form.ctx_size, positive: true },
  ]
  for (const field of integerFields) {
    const trimmed = field.value.trim()
    if (!trimmed) continue
    const parsed = Number(trimmed)
    if (!Number.isFinite(parsed) || !Number.isInteger(parsed)) {
      errors.push(i18n.t('ai-backends:format_v0_must_be_an_integer', { v0: field.label }))
      continue
    }
    if (field.positive && parsed <= 0) {
      errors.push(i18n.t('ai-backends:format_v0_must_be_greater_than_0', { v0: field.label }))
    }
  }

  const weight = Number(form.weight)
  if (!Number.isFinite(weight) || !Number.isInteger(weight) || weight < 0) {
    errors.push(i18n.t('ai-backends:message_weight_must_be_a_non_negative_integer'))
  }

  const priority = Number(form.priority)
  if (!Number.isFinite(priority) || !Number.isInteger(priority)) {
    errors.push(i18n.t('ai-backends:message_priority_must_be_an_integer'))
  }

  try {
    parseLabels(form.labels)
  } catch (error) {
    errors.push((error as Error).message)
  }

  try {
    parseMetadata(form.metadata)
  } catch (error) {
    errors.push((error as Error).message)
  }

  if (!isEditing) {
    if (nodes.length === 0) {
      errors.push(i18n.t('ai-backends:message_at_least_one_node_is_required_to_create_placement'))
    } else if (form.placement_scope === 'single_node' && !form.placement_node_uuid.trim()) {
      errors.push(i18n.t('ai-backends:message_single_node_placement_requires_a_selected_node'))
    } else if (
      form.placement_scope === 'selected_nodes' &&
      splitCsv(form.placement_node_uuids).length === 0
    ) {
      errors.push(i18n.t('ai-backends:message_selected_nodes_placement_requires_at_least_one_node'))
    }

    const placementWeight = form.placement_weight_override.trim()
    if (placementWeight) {
      const weightOverride = Number(placementWeight)
      if (
        !Number.isFinite(weightOverride) ||
        !Number.isInteger(weightOverride) ||
        weightOverride < 0
      ) {
        errors.push(i18n.t('ai-backends:message_placement_weight_override_must_be_a_non_negative_integer'))
      }
    }

    const placementPriority = form.placement_priority_override.trim()
    if (placementPriority) {
      const priorityOverride = Number(placementPriority)
      if (!Number.isFinite(priorityOverride) || !Number.isInteger(priorityOverride)) {
        errors.push(i18n.t('ai-backends:message_placement_priority_override_must_be_an_integer'))
      }
    }
  }

  return errors
}

export function buildPlacementPolicy(
  form: AiBackendEditorFormState,
  nodes: NodeSummary[],
): PlacementPolicyInput {
  const nodeUuids =
    form.placement_scope === 'all_nodes'
      ? nodes.map((node) => node.uuid)
      : form.placement_scope === 'single_node'
        ? [form.placement_node_uuid.trim()].filter(Boolean)
        : splitCsv(form.placement_node_uuids)

  const placement: PlacementPolicyInput = {
    scope: form.placement_scope,
    desired_state: form.placement_state,
    node_uuids: nodeUuids,
  }
  if (form.placement_weight_override.trim()) {
    placement.weight_override = Number(form.placement_weight_override)
  }
  if (form.placement_priority_override.trim()) {
    placement.priority_override = Number(form.placement_priority_override)
  }
  return placement
}
