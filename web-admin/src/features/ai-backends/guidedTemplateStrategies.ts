/**
 * Guided-template validation and payload strategy registry.
 * Guided template 的校验、payload 与 placement 策略注册表。
 */

import type { WriteAiBackendInput } from '@/api/ai-backends'
import type { NodeSummary } from '@/api/types'

import type { PlacementPolicyInput } from './AiBackendEditorForm'
import { defaultsForKind } from './AiBackendEditorForm'
import {
  AI_BACKEND_PROVIDER_FAMILIES,
  canonicalizeProviderFamily,
} from './backendFamilyRegistry'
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
  const defaults = defaultsForKind(template.hosting, template.provider, template.backend_kind)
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

  requireField('display_name', 'Display name is required')
  requireField('model', 'Model is required')
  requireField('base_url', 'Base URL is required')
  requireField('node_uuid', 'Target node is required')

  if (isGuidedTemplateFieldVisible(template, 'base_url') && form.base_url.trim()) {
    if (!isValidHttpUrl(form.base_url.trim())) {
      errors.push('Base URL must be a valid http(s) URL')
    }
  }
  if (nodes.length === 0) {
    errors.push('At least one node is required to create placement')
  }
  if (isGuidedTemplateFieldVisible(template, 'model_url') && form.model_url.trim()) {
    if (!isValidHttpUrl(form.model_url.trim())) {
      errors.push('Model URL must be a valid http(s) URL')
    }
  }
  if (
    template.strategy_id === 'llamacpp_local' &&
    !form.model_url.trim() &&
    !form.model_path.trim()
  ) {
    errors.push('Model URL or Model Path is required for llama.cpp')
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
    provider: canonicalizeProviderFamily(template.provider, template.hosting),
    model: form.model.trim(),
    hosting: template.hosting,
    backend_kind: template.backend_kind,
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

const GUIDED_TEMPLATE_STRATEGIES: Record<GuidedAiBackendTemplatePreset['strategy_id'], GuidedTemplateStrategy> = {
  structured_openai_remote: {
    validate: validateGuidedTemplateForm,
    buildPayload: (template, form) => {
      const defaults = buildTemplateDefaults(template)
      const basePayload = buildGuidedTemplateBasePayload(template, form)
      return {
        ...basePayload,
        remote: {
          provider_family: AI_BACKEND_PROVIDER_FAMILIES.OPENAI,
          config: {
            base_url: form.base_url.trim() || undefined,
            credential_ref: form.credential_ref.trim() || undefined,
            operations: defaults.operations,
            features: defaults.features,
            transports: defaults.transports,
          },
        },
        spec: {
          operations: [],
          features: [],
          transports: [],
        },
      }
    },
    buildPlacementPolicy: (_template, _form, nodes) => buildAllNodesPlacementPolicy(nodes),
  },
  top_level_remote: {
    validate: validateGuidedTemplateForm,
    buildPayload: (template, form) => {
      const basePayload = buildGuidedTemplateBasePayload(template, form)
      return {
        ...basePayload,
        credential_ref: form.credential_ref.trim() || undefined,
      }
    },
    buildPlacementPolicy: (_template, _form, nodes) => buildAllNodesPlacementPolicy(nodes),
  },
  structured_ollama_remote: {
    validate: validateGuidedTemplateForm,
    buildPayload: (template, form) => {
      const defaults = buildTemplateDefaults(template)
      const basePayload = buildGuidedTemplateBasePayload(template, form)
      return {
        ...basePayload,
        remote: {
          provider_family: AI_BACKEND_PROVIDER_FAMILIES.OLLAMA,
          config: {
            base_url: form.base_url.trim() || undefined,
            operations: defaults.operations,
            features: defaults.features,
            transports: defaults.transports,
          },
        },
        spec: {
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
          provider_family: AI_BACKEND_PROVIDER_FAMILIES.LLAMACPP,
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
          provider_family: AI_BACKEND_PROVIDER_FAMILIES.VLLM,
          config: {},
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
  return GUIDED_TEMPLATE_STRATEGIES[template.strategy_id].buildPlacementPolicy(template, form, nodes)
}

export function resolveGuidedTemplateValidationErrors(
  template: GuidedAiBackendTemplatePreset,
  form: GuidedTemplateFormState,
  nodes: NodeSummary[],
): string[] {
  return GUIDED_TEMPLATE_STRATEGIES[template.strategy_id].validate(template, form, nodes)
}
