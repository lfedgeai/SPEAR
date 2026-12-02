/**
 * AI backend editor form state, defaults, and serialization helpers.
 * AI backend 编辑表单的状态、默认值与序列化辅助逻辑。
 */

import type {
  AiBackendSummary,
  AiBackendDesiredState,
  AiBackendHosting,
  AiBackendRemoteInput,
  WriteAiBackendInput,
} from '@/api/ai-backends'
import type { NodeSummary } from '@/api/types'
import {
  AI_BACKEND_PROVIDER_FAMILIES,
  BACKEND_FAMILY_BASE_DEFAULTS,
  BACKEND_FAMILY_OPTIONS,
  BACKEND_FAMILY_PROVIDER_DEFAULTS,
  canonicalizeProviderFamily,
  LOCAL_PROVIDER_FAMILY_OPTIONS,
  OPENAI_COMPATIBLE_REMOTE_PROVIDER_FAMILIES,
  REMOTE_PROVIDER_FAMILY_OPTIONS,
  resolveCanonicalProviderFamily,
  STRUCTURED_REMOTE_PROVIDER_FAMILIES,
  type BackendKindDefaults,
} from './backendFamilyRegistry'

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
  provider: string
  model: string
  hosting: AiBackendHosting
  backend_kind: string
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
  const base =
    hosting === 'local' ? [...LOCAL_PROVIDER_FAMILY_OPTIONS] : [...REMOTE_PROVIDER_FAMILY_OPTIONS]
  const normalizedCurrent = canonicalizeProviderFamily(currentProvider || '', hosting)
  if (normalizedCurrent && !base.includes(normalizedCurrent)) {
    return [normalizedCurrent, ...base]
  }
  return base
}

export function defaultProviderForHosting(hosting: AiBackendHosting): string {
  return hosting === 'local'
    ? AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
    : AI_BACKEND_PROVIDER_FAMILIES.OPENAI
}

export function backendKindOptionsFor(
  hosting: AiBackendHosting,
  provider: string,
  currentKind?: string,
) {
  const canonicalProvider = canonicalizeProviderFamily(provider, hosting)
  const options: string[] = [...(BACKEND_FAMILY_OPTIONS[hosting][canonicalProvider] || [])]
  const normalizedCurrent = (currentKind || '').trim()
  if (normalizedCurrent && !options.includes(normalizedCurrent)) {
    return [normalizedCurrent, ...options]
  }
  return options
}

export function defaultBackendKindFor(hosting: AiBackendHosting, provider: string) {
  return backendKindOptionsFor(hosting, provider)[0] || ''
}

export function defaultsForKind(
  hosting: AiBackendHosting,
  provider: string,
  kind: string,
): BackendKindDefaults {
  const canonicalProvider = canonicalizeProviderFamily(provider, hosting)
  const base = BACKEND_FAMILY_BASE_DEFAULTS[kind as keyof typeof BACKEND_FAMILY_BASE_DEFAULTS]
  const providerDefaults =
    BACKEND_FAMILY_PROVIDER_DEFAULTS[hosting]?.[canonicalProvider]?.[
      kind as keyof (typeof BACKEND_FAMILY_PROVIDER_DEFAULTS)[AiBackendHosting][string]
    ]
  if (base && providerDefaults) {
    return {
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

function isOpenAiRemoteInput(
  value?: AiBackendRemoteInput,
): value is Extract<
  AiBackendRemoteInput,
  { provider_family: typeof AI_BACKEND_PROVIDER_FAMILIES.OPENAI }
> {
  return value?.provider_family === AI_BACKEND_PROVIDER_FAMILIES.OPENAI
}

function isOllamaRemoteInput(
  value?: AiBackendRemoteInput,
): value is Extract<
  AiBackendRemoteInput,
  { provider_family: typeof AI_BACKEND_PROVIDER_FAMILIES.OLLAMA }
> {
  return value?.provider_family === AI_BACKEND_PROVIDER_FAMILIES.OLLAMA
}

function usesStructuredRemoteProviderInput(provider: string): boolean {
  return STRUCTURED_REMOTE_PROVIDER_FAMILIES.has(canonicalizeProviderFamily(provider, 'remote'))
}

function usesOpenAiCompatibleRemoteProviderInput(provider: string): boolean {
  return OPENAI_COMPATIBLE_REMOTE_PROVIDER_FAMILIES.has(
    canonicalizeProviderFamily(provider, 'remote'),
  )
}

function isSupportedProviderForHosting(hosting: AiBackendHosting, provider: string): boolean {
  const normalizedProvider = canonicalizeProviderFamily(provider, hosting)
  const supportedProviders =
    hosting === 'local' ? LOCAL_PROVIDER_FAMILY_OPTIONS : REMOTE_PROVIDER_FAMILY_OPTIONS
  return supportedProviders.includes(normalizedProvider)
}

function isSupportedKindForProvider(
  hosting: AiBackendHosting,
  provider: string,
  backendKind: string,
): boolean {
  const normalizedProvider = canonicalizeProviderFamily(provider, hosting)
  const normalizedKind = backendKind.trim()
  return backendKindOptionsFor(hosting, normalizedProvider).includes(normalizedKind)
}

export function emptyForm(hosting: AiBackendHosting = 'remote'): AiBackendEditorFormState {
  const provider = defaultProviderForHosting(hosting)
  const backendKind = defaultBackendKindFor(hosting, provider)
  const defaults = defaultsForKind(hosting, provider, backendKind)
  return {
    display_name: '',
    provider,
    model: '',
    hosting,
    backend_kind: backendKind,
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
  const normalizedProvider = resolveCanonicalProviderFamily({
    hosting: resolvedHosting,
    provider: backend.provider,
    remote_provider_family: backend.remote?.provider_family,
    local_provider_family: backend.local?.provider_family,
  })
  const localProvider =
    backend.local && backend.local.provider_family === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
      ? backend.local
      : undefined
  const remoteOpenAi = isOpenAiRemoteInput(backend.remote) ? backend.remote : undefined
  const remoteOllama = isOllamaRemoteInput(backend.remote) ? backend.remote : undefined
  const resolvedCredentialRef = usesStructuredRemoteProviderInput(normalizedProvider)
    ? remoteOpenAi?.config.credential_ref || ''
    : backend.credential_ref || backend.spec?.credential_ref || ''
  const resolvedBaseUrl = usesStructuredRemoteProviderInput(normalizedProvider)
    ? remoteOpenAi?.config.base_url || remoteOllama?.config.base_url || ''
    : backend.spec?.base_url || ''
  const resolvedOperations = usesStructuredRemoteProviderInput(normalizedProvider)
    ? remoteOpenAi?.config.operations || remoteOllama?.config.operations
    : backend.spec?.operations
  const resolvedFeatures = usesStructuredRemoteProviderInput(normalizedProvider)
    ? remoteOpenAi?.config.features || remoteOllama?.config.features
    : backend.spec?.features
  const resolvedTransports = usesStructuredRemoteProviderInput(normalizedProvider)
    ? remoteOpenAi?.config.transports || remoteOllama?.config.transports
    : backend.spec?.transports
  const resolvedModelUrl =
    normalizedProvider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
      ? optionalString(localProvider?.config.model_url)
      : ''
  const resolvedModelPath =
    normalizedProvider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
      ? optionalString(localProvider?.config.model_path)
      : ''
  const resolvedSkipDownload =
    normalizedProvider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
      ? (localProvider?.config.skip_download ?? false)
      : false
  const resolvedDownloadTimeout =
    normalizedProvider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
      ? optionalNumberString(localProvider?.config.download_timeout_s)
      : ''
  const resolvedThreads =
    normalizedProvider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
      ? optionalNumberString(localProvider?.config.threads)
      : ''
  const resolvedCtxSize =
    normalizedProvider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP
      ? optionalNumberString(localProvider?.config.ctx_size)
      : ''
  return {
    display_name: backend.display_name || '',
    provider: normalizedProvider,
    model: backend.model || '',
    hosting: resolvedHosting,
    backend_kind:
      backend.backend_kind || backend.spec?.kind || defaultBackendKindFor(resolvedHosting, normalizedProvider),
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
      throw new Error(`Invalid label line: ${trimmed}`)
    }
    const key = trimmed.slice(0, sep).trim()
    const labelValue = trimmed.slice(sep + 1).trim()
    if (!key) {
      throw new Error(`Invalid label line: ${trimmed}`)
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
    throw new Error('Metadata must be a JSON object')
  }
  return parsed as Record<string, unknown>
}

export function buildPayload(form: AiBackendEditorFormState): WriteAiBackendInput {
  if (!isSupportedProviderForHosting(form.hosting, form.provider)) {
    throw new Error(`Unsupported provider for ${form.hosting} backends: ${form.provider.trim()}`)
  }
  const metadata = parseMetadata(form.metadata)
  const deleteMetadataKeys = (keys: string[]) => {
    for (const key of keys) {
      delete metadata[key]
    }
  }
  const basePayload: WriteAiBackendInput = {
    display_name: form.display_name.trim(),
    provider: canonicalizeProviderFamily(form.provider.trim(), form.hosting),
    model: form.model.trim(),
    hosting: form.hosting,
    backend_kind: form.backend_kind.trim(),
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

  if (form.hosting === 'local' && form.provider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP) {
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
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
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

  if (form.hosting === 'local' && form.provider === AI_BACKEND_PROVIDER_FAMILIES.VLLM) {
    deleteMetadataKeys(['mode', 'managed_externally'])
    return {
      ...basePayload,
      local: {
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.VLLM,
        config: {},
      },
    }
  }

  if (form.hosting === 'remote' && usesOpenAiCompatibleRemoteProviderInput(form.provider)) {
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
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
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

  if (form.hosting === 'remote' && form.provider === AI_BACKEND_PROVIDER_FAMILIES.OLLAMA) {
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
        provider_family: AI_BACKEND_PROVIDER_FAMILIES.OLLAMA,
        config: {
          base_url: form.base_url.trim() || undefined,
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

export function validateForm(
  form: AiBackendEditorFormState,
  options?: { isEditing?: boolean; nodes?: NodeSummary[] },
): string[] {
  const errors: string[] = []
  const isEditing = !!options?.isEditing
  const nodes = options?.nodes || []
  if (!form.display_name.trim()) errors.push('Display name is required')
  if (!form.provider.trim()) errors.push('Provider is required')
  if (form.provider.trim() && !isSupportedProviderForHosting(form.hosting, form.provider)) {
    errors.push(`Provider ${form.provider.trim()} is not supported for ${form.hosting} backends`)
  }
  if (!form.model.trim()) errors.push('Model is required')
  if (!form.backend_kind.trim()) errors.push('Backend family is required')
  if (
    form.provider.trim() &&
    form.backend_kind.trim() &&
    isSupportedProviderForHosting(form.hosting, form.provider) &&
    !isSupportedKindForProvider(form.hosting, form.provider, form.backend_kind)
  ) {
    errors.push(
      `Backend family ${form.backend_kind.trim()} is not supported for provider ${form.provider.trim()}`,
    )
  }
if (form.hosting === 'local' &&
    form.provider === AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP &&
    !form.model_url.trim() &&
    !form.model_path.trim()
  ) {
    errors.push('Model URL or Model Path is required for local llamacpp backends')
  }
  if (splitCsv(form.operations).length === 0) errors.push('At least one operation is required')
  if (splitCsv(form.transports).length === 0) errors.push('At least one transport is required')

  const baseUrl = form.base_url.trim()
  if (form.hosting === 'remote' && !baseUrl) {
    errors.push('Base URL is required for remote backends')
  } else if (baseUrl && !isValidHttpUrl(baseUrl)) {
    errors.push('Base URL must be a valid http(s) URL')
  }
  if (form.model_url.trim() && !isValidHttpUrl(form.model_url.trim())) {
    errors.push('Model URL must be a valid http(s) URL')
  }
  const integerFields: Array<{ label: string; value: string; nonNegative?: boolean; positive?: boolean }> = [
    { label: 'Download timeout', value: form.download_timeout_s, positive: true },
    { label: 'Threads', value: form.threads, positive: true },
    { label: 'Context size', value: form.ctx_size, positive: true },
  ]
  for (const field of integerFields) {
    const trimmed = field.value.trim()
    if (!trimmed) continue
    const parsed = Number(trimmed)
    if (!Number.isFinite(parsed) || !Number.isInteger(parsed)) {
      errors.push(`${field.label} must be an integer`)
      continue
    }
    if (field.positive && parsed <= 0) {
      errors.push(`${field.label} must be greater than 0`)
    }
  }

  const weight = Number(form.weight)
  if (!Number.isFinite(weight) || !Number.isInteger(weight) || weight < 0) {
    errors.push('Weight must be a non-negative integer')
  }

  const priority = Number(form.priority)
  if (!Number.isFinite(priority) || !Number.isInteger(priority)) {
    errors.push('Priority must be an integer')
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
      errors.push('At least one node is required to create placement')
    } else if (form.placement_scope === 'single_node' && !form.placement_node_uuid.trim()) {
      errors.push('Single node placement requires a selected node')
    } else if (
      form.placement_scope === 'selected_nodes' &&
      splitCsv(form.placement_node_uuids).length === 0
    ) {
      errors.push('Selected nodes placement requires at least one node')
    }

    const placementWeight = form.placement_weight_override.trim()
    if (placementWeight) {
      const weightOverride = Number(placementWeight)
      if (!Number.isFinite(weightOverride) || !Number.isInteger(weightOverride) || weightOverride < 0) {
        errors.push('Placement weight override must be a non-negative integer')
      }
    }

    const placementPriority = form.placement_priority_override.trim()
    if (placementPriority) {
      const priorityOverride = Number(placementPriority)
      if (!Number.isFinite(priorityOverride) || !Number.isInteger(priorityOverride)) {
        errors.push('Placement priority override must be an integer')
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
