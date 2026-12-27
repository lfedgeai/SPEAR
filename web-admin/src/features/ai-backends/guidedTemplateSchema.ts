/**
 * Shared guided-template field schema helpers.
 * Guided template 共享字段 schema 与辅助函数。
 */

import { defaultsForProfile } from './AiBackendEditorForm'

import type { GuidedAiBackendTemplatePreset } from './backendTemplates'

export type GuidedTemplateFieldKey =
  | 'display_name'
  | 'provider_name'
  | 'model'
  | 'base_url'
  | 'credential_ref'
  | 'node_uuid'
  | 'model_url'
  | 'model_path'

export type GuidedTemplateFormState = Record<GuidedTemplateFieldKey, string>

export type GuidedTemplateFieldInputType = 'text' | 'credential_ref' | 'node_select'

export type GuidedTemplateFieldVisibility = 'always' | 'remote_only' | 'single_node_only'

export type GuidedTemplateDefaultValueKind =
  'empty' | 'backend_model_default' | 'backend_base_url_default'

export type GuidedTemplateFieldDefinition = {
  key: GuidedTemplateFieldKey
  input_type: GuidedTemplateFieldInputType
  label: string
  placeholder?: string
  description?: string
  default_value_kind: GuidedTemplateDefaultValueKind
  visible_when: GuidedTemplateFieldVisibility
  required?: boolean
}

export type GuidedTemplateFieldConfig = {
  key: GuidedTemplateFieldKey
  required?: boolean
  placeholder?: string
  description?: string
  visible_when?: GuidedTemplateFieldVisibility
}

const GUIDED_FIELD_DEFINITIONS: Record<GuidedTemplateFieldKey, GuidedTemplateFieldDefinition> = {
  // Generic gateways require their own identity instead of inheriting OpenAI's.
  // 通用网关必须填写自身身份，不继承 OpenAI 身份。
  provider_name: {
    key: 'provider_name',
    input_type: 'text',
    label: 'Provider name',
    placeholder: 'e.g. my-company-gateway',
    default_value_kind: 'empty',
    visible_when: 'always',
  },
  display_name: {
    key: 'display_name',
    input_type: 'text',
    label: 'Display name',
    placeholder: 'e.g. OpenAI Production',
    default_value_kind: 'empty',
    visible_when: 'always',
  },
  model: {
    key: 'model',
    input_type: 'text',
    label: 'Model',
    placeholder: 'e.g. gpt-4.1',
    default_value_kind: 'backend_model_default',
    visible_when: 'always',
  },
  base_url: {
    key: 'base_url',
    input_type: 'text',
    label: 'Base URL',
    placeholder: 'e.g. https://api.openai.com/v1',
    default_value_kind: 'backend_base_url_default',
    visible_when: 'remote_only',
  },
  credential_ref: {
    key: 'credential_ref',
    input_type: 'credential_ref',
    label: 'Credential ref',
    description: 'Use a shared secret reference instead of storing plaintext keys in the backend.',
    default_value_kind: 'empty',
    visible_when: 'remote_only',
  },
  node_uuid: {
    key: 'node_uuid',
    input_type: 'node_select',
    label: 'Target node',
    description: 'Guided local templates keep placement simple and target one node at a time.',
    default_value_kind: 'empty',
    visible_when: 'single_node_only',
  },
  model_url: {
    key: 'model_url',
    input_type: 'text',
    label: 'Model URL',
    placeholder: 'e.g. https://host/path/model.gguf',
    default_value_kind: 'empty',
    visible_when: 'single_node_only',
  },
  model_path: {
    key: 'model_path',
    input_type: 'text',
    label: 'Model Path',
    placeholder: 'e.g. /models/llama3/model.gguf',
    default_value_kind: 'empty',
    visible_when: 'single_node_only',
  },
}

const EMPTY_GUIDED_FORM_STATE: GuidedTemplateFormState = {
  display_name: '',
  provider_name: '',
  model: '',
  base_url: '',
  credential_ref: '',
  node_uuid: '',
  model_url: '',
  model_path: '',
}

export function guidedField(
  key: GuidedTemplateFieldKey,
  overrides?: Omit<GuidedTemplateFieldConfig, 'key'>,
): GuidedTemplateFieldConfig {
  return {
    key,
    required: overrides?.required,
    placeholder: overrides?.placeholder,
    description: overrides?.description,
    visible_when: overrides?.visible_when,
  }
}

function resolveFieldVisibility(
  template: GuidedAiBackendTemplatePreset,
  field: GuidedTemplateFieldConfig,
): boolean {
  const visibility = field.visible_when ?? GUIDED_FIELD_DEFINITIONS[field.key].visible_when
  if (visibility === 'always') return true
  if (visibility === 'remote_only') return template.hosting === 'remote'
  if (visibility === 'single_node_only') return template.placement_scope === 'single_node'
  return true
}

function resolveFieldDefaultValue(
  template: GuidedAiBackendTemplatePreset,
  fieldKey: GuidedTemplateFieldKey,
): string {
  const defaults = defaultsForProfile(template.hosting, template.provider_name, template.api_profile)
  const definition = GUIDED_FIELD_DEFINITIONS[fieldKey]
  switch (definition.default_value_kind) {
    case 'backend_model_default':
      return template.defaults_override?.model ?? defaults.model
    case 'backend_base_url_default':
      return template.defaults_override?.base_url ?? defaults.base_url
    case 'empty':
      return ''
  }
}

export function listGuidedTemplateFields(
  template: GuidedAiBackendTemplatePreset,
): GuidedTemplateFieldDefinition[] {
  return template.guided_fields
    .filter((field) => resolveFieldVisibility(template, field))
    .map((field) => ({
      ...GUIDED_FIELD_DEFINITIONS[field.key],
      placeholder: field.placeholder ?? GUIDED_FIELD_DEFINITIONS[field.key].placeholder,
      description: field.description ?? GUIDED_FIELD_DEFINITIONS[field.key].description,
      visible_when: field.visible_when ?? GUIDED_FIELD_DEFINITIONS[field.key].visible_when,
      required: field.required,
    }))
}

export function buildInitialGuidedTemplateFormState(
  template: GuidedAiBackendTemplatePreset,
): GuidedTemplateFormState {
  const form = { ...EMPTY_GUIDED_FORM_STATE }
  for (const field of listGuidedTemplateFields(template)) {
    form[field.key] = resolveFieldDefaultValue(template, field.key)
  }
  return form
}

export function isGuidedTemplateFieldVisible(
  template: GuidedAiBackendTemplatePreset,
  fieldKey: GuidedTemplateFieldKey,
): boolean {
  return listGuidedTemplateFields(template).some((field) => field.key === fieldKey)
}

export function isGuidedTemplateFieldRequired(
  template: GuidedAiBackendTemplatePreset,
  fieldKey: GuidedTemplateFieldKey,
): boolean {
  return listGuidedTemplateFields(template).some(
    (field) => field.key === fieldKey && field.required === true,
  )
}
