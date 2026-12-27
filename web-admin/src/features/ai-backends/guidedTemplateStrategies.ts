// Resolve local UI messages at invocation time, not module initialization.
// 本地界面文案在调用时解析，不在模块初始化时固化。
import { i18n } from '../../i18n'
/**
 * Guided-template validation and payload strategy registry.
 * Guided template 的校验、payload 与 placement 策略注册表。
 */

import type { WriteAiBackendInput } from '@/api/ai-backends'
import type { NodeSummary } from '@/api/types'

import type { PlacementPolicyInput } from './AiBackendEditorForm'
import { defaultsForProfile } from './AiBackendEditorForm'
import { AI_BACKEND_PROVIDERS, validateProfileCapabilities } from './backendProfiles'
import {
  isGuidedTemplateFieldRequired,
  isGuidedTemplateFieldVisible,
  type GuidedTemplateFieldKey,
  type GuidedTemplateFormState,
} from './guidedTemplateSchema'

import type { GuidedAiBackendTemplatePreset } from './backendTemplates'

type GuidedTemplateStrategy = {
  validate: (
    template: GuidedAiBackendTemplatePreset,
    form: GuidedTemplateFormState,
    nodes: NodeSummary[],
  ) => string[]
  buildPayload: (
    template: GuidedAiBackendTemplatePreset,
    form: GuidedTemplateFormState,
  ) => WriteAiBackendInput
  buildPlacementPolicy: (
    template: GuidedAiBackendTemplatePreset,
    form: GuidedTemplateFormState,
    nodes: NodeSummary[],
  ) => PlacementPolicyInput
}

function buildTemplateDefaults(template: GuidedAiBackendTemplatePreset) {
  const defaults = defaultsForProfile(template.hosting, template.provider_name, template.api_profile)
  return {
    operations: template.defaults_override?.operations ?? defaults.operations,
    features:
      template.defaults_override?.features ??
      (defaults.features ? [defaults.features].filter(Boolean) : []),
    transports:
      template.defaults_override?.transports ??
      (defaults.transports ? [defaults.transports].filter(Boolean) : []),
  }
}

function isValidHttpUrl(value: string): boolean {
  try {
    const url = new URL(value)
    return url.protocol === 'http:' || url.protocol === 'https:'
  } catch {
    return false
  }
}

function validateGuidedTemplateForm(
  template: GuidedAiBackendTemplatePreset,
  form: GuidedTemplateFormState,
  nodes: NodeSummary[],
): string[] {
  const errors: string[] = []
  const requireField = (fieldKey: GuidedTemplateFieldKey, message: string) => {
    if (isGuidedTemplateFieldRequired(template, fieldKey) && !form[fieldKey].trim()) {
      errors.push(message)
    }
  }

  requireField('display_name', i18n.t('ai-backends:message_display_name_is_required'))
  requireField('provider_name', i18n.t('ai-backends:message_provider_name_is_required'))
  requireField('model', i18n.t('ai-backends:message_model_is_required'))
  requireField('base_url', i18n.t('ai-backends:message_base_url_is_required'))
  requireField('node_uuid', i18n.t('ai-backends:message_target_node_is_required'))
  if (isGuidedTemplateFieldVisible(template, 'provider_name') &&
      form.provider_name.trim() &&
      !/^[a-z0-9][a-z0-9._-]*$/.test(form.provider_name.trim())) {
    errors.push(i18n.t('ai-backends:message_provider_must_be_a_lowercase_identifier'))
  }
  const defaults = buildTemplateDefaults(template)
  errors.push(...validateProfileCapabilities(template.api_profile, defaults.operations, defaults.transports))

  if (isGuidedTemplateFieldVisible(template, 'base_url') && form.base_url.trim()) {
    if (!isValidHttpUrl(form.base_url.trim())) {
      errors.push(i18n.t('ai-backends:message_base_url_must_be_a_valid_http_s_url'))
    }
  }
  if (nodes.length === 0) {
    errors.push(i18n.t('ai-backends:message_at_least_one_node_is_required_to_create_placement'))
  }
  if (isGuidedTemplateFieldVisible(template, 'model_url') && form.model_url.trim()) {
    if (!isValidHttpUrl(form.model_url.trim())) {
      errors.push(i18n.t('ai-backends:message_model_url_must_be_a_valid_http_s_url'))
    }
  }
  if (
    template.strategy_id === 'llamacpp_local' &&
    !form.model_url.trim() &&
    !form.model_path.trim()
  ) {
    errors.push(i18n.t('ai-backends:message_model_url_or_model_path_is_required_for_llama_cpp'))
  }

  return errors
}

function buildGuidedTemplateBasePayload(
  template: GuidedAiBackendTemplatePreset,
  form: GuidedTemplateFormState,
): WriteAiBackendInput {
  const defaults = buildTemplateDefaults(template)
  return {
    display_name: form.display_name.trim(),
    provider_name: (form.provider_name || template.provider_name).trim(),
    model: form.model.trim(),
    hosting: template.hosting,
    api_profile: template.api_profile,
    desired_state: 'enabled',
    spec: {
      base_url: form.base_url.trim() || undefined,
      operations: defaults.operations,
      features: defaults.features,
      transports: defaults.transports,
      weight: 100,
      priority: 0,
    },
    labels: {},
    metadata: {},
  }
}

function buildAllNodesPlacementPolicy(nodes: NodeSummary[]): PlacementPolicyInput {
  return {
    scope: 'all_nodes',
    desired_state: 'enabled',
    node_uuids: nodes.map((node) => node.uuid),
  }
}

function buildSingleNodePlacementPolicy(form: GuidedTemplateFormState): PlacementPolicyInput {
  return {
    scope: 'single_node',
    desired_state: 'enabled',
    node_uuids: [form.node_uuid.trim()],
  }
}

const GUIDED_TEMPLATE_STRATEGIES: Record<
  GuidedAiBackendTemplatePreset['strategy_id'],
  GuidedTemplateStrategy
> = {
  structured_remote: {
    validate: validateGuidedTemplateForm,
    buildPayload: (template, form) => {
      const defaults = buildTemplateDefaults(template)
      const basePayload = buildGuidedTemplateBasePayload(template, form)
      return {
        ...basePayload,
        remote: {
          config: {
            base_url: form.base_url.trim() || undefined,
            credential_ref: form.credential_ref.trim() || undefined,
            operations: defaults.operations,
            features: defaults.features,
            transports: defaults.transports,
          },
        },
        spec: {
          ...basePayload.spec,
          base_url: undefined,
          operations: [],
          features: [],
          transports: [],
        },
      }
    },
    buildPlacementPolicy: (_template, _form, nodes) => buildAllNodesPlacementPolicy(nodes),
  },
  llamacpp_local: {
    validate: validateGuidedTemplateForm,
    buildPayload: (template, form) => {
      const basePayload = buildGuidedTemplateBasePayload(template, form)
      return {
        ...basePayload,
        local: {
          runtime: AI_BACKEND_PROVIDERS.LLAMACPP,
          config: {
            model_url: form.model_url.trim() || undefined,
            model_path: form.model_path.trim() || undefined,
          },
        },
      }
    },
    buildPlacementPolicy: (_template, form) => buildSingleNodePlacementPolicy(form),
  },
  vllm_local: {
    validate: validateGuidedTemplateForm,
    buildPayload: (template, form) => {
      const basePayload = buildGuidedTemplateBasePayload(template, form)
      return {
        ...basePayload,
        local: {
          runtime: AI_BACKEND_PROVIDERS.VLLM,
          config: { mode: 'external_endpoint' },
        },
      }
    },
    buildPlacementPolicy: (_template, form) => buildSingleNodePlacementPolicy(form),
  },
}

export function buildGuidedTemplatePayload(
  template: GuidedAiBackendTemplatePreset,
  form: GuidedTemplateFormState,
): WriteAiBackendInput {
  return GUIDED_TEMPLATE_STRATEGIES[template.strategy_id].buildPayload(template, form)
}

export function buildGuidedTemplatePlacementPolicy(
  template: GuidedAiBackendTemplatePreset,
  form: GuidedTemplateFormState,
  nodes: NodeSummary[],
): PlacementPolicyInput {
  return GUIDED_TEMPLATE_STRATEGIES[template.strategy_id].buildPlacementPolicy(
    template,
    form,
    nodes,
  )
}

export function resolveGuidedTemplateValidationErrors(
  template: GuidedAiBackendTemplatePreset,
  form: GuidedTemplateFormState,
  nodes: NodeSummary[],
): string[] {
  return GUIDED_TEMPLATE_STRATEGIES[template.strategy_id].validate(template, form, nodes)
}
