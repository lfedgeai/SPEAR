// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/**
 * Guided backend creation dialog for common templates.
 * 常用模板的精简 backend 创建对话框。
 */

import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { toast } from 'sonner'

import type { WriteAiBackendInput } from '@/api/ai-backends'
import { listNodes } from '@/api/nodes'
import { Button } from '@spear/web-ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@spear/web-ui/input'
import { BackendModelInput } from './BackendModelInput'
import CredentialRefPicker from '@/features/credentials/CredentialRefPicker'
import type { PlacementPolicyInput } from './AiBackendEditorForm'
import {
  resolveGuidedTemplatePlacementSummary,
  type GuidedAiBackendTemplatePreset,
} from './backendTemplates'
import {
  buildGuidedTemplatePayload,
  buildGuidedTemplatePlacementPolicy,
  resolveGuidedTemplateValidationErrors,
} from './guidedTemplateStrategies'
import {
  buildInitialGuidedTemplateFormState,
  isGuidedTemplateFieldVisible,
  listGuidedTemplateFields,
  type GuidedTemplateFieldDefinition,
  type GuidedTemplateFieldKey,
  type GuidedTemplateFormState,
} from './guidedTemplateSchema'

function chunkFields(fields: GuidedTemplateFieldDefinition[], size: number): GuidedTemplateFieldDefinition[][] {
  const chunks: GuidedTemplateFieldDefinition[][] = []
  for (let index = 0; index < fields.length; index += size) {
    chunks.push(fields.slice(index, index + size))
  }
  return chunks
}

export default function TemplateBackendCreateDialog(props: {
  open: boolean
  template?: GuidedAiBackendTemplatePreset
  onOpenChange: (open: boolean) => void
  onSubmit: (input: WriteAiBackendInput, placementPolicy?: PlacementPolicyInput) => Promise<void>
}) {
  const dialogKey = `${props.open ? 'open' : 'closed'}:${props.template?.id || 'none'}`

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      {props.open && props.template ? (
        <TemplateBackendCreateDialogBody
          key={dialogKey}
          template={props.template}
          onOpenChange={props.onOpenChange}
          onSubmit={props.onSubmit}
        />
      ) : null}
    </Dialog>
  )
}

function TemplateBackendCreateDialogBody(props: {
  template: GuidedAiBackendTemplatePreset
  onOpenChange: (open: boolean) => void
  onSubmit: (input: WriteAiBackendInput, placementPolicy?: PlacementPolicyInput) => Promise<void>
}) {
  const { t: tr } = useTranslation('ai-backends')
  const [form, setForm] = useState<GuidedTemplateFormState>(() =>
    buildInitialGuidedTemplateFormState(props.template),
  )
  const nodesQuery = useQuery({
    queryKey: ['nodes-for-guided-template-placement'],
    queryFn: () => listNodes({ sort_by: 'last_heartbeat', order: 'desc', limit: 200 }),
    staleTime: 15_000,
  })
  const nodes = useMemo(() => nodesQuery.data?.nodes ?? [], [nodesQuery.data?.nodes])
  const effectiveNodeUuid =
    form.node_uuid.trim() ||
    (props.template.placement_scope === 'single_node' && nodes.length === 1 ? nodes[0].uuid : '')
  const effectiveForm = useMemo(
    () => ({
      ...form,
      node_uuid: effectiveNodeUuid,
    }),
    [effectiveNodeUuid, form],
  )
  const fields = useMemo(() => listGuidedTemplateFields(props.template), [props.template])
  const fieldRows = useMemo(() => chunkFields(fields, 2), [fields])
  const validationErrors = resolveGuidedTemplateValidationErrors(props.template, effectiveForm, nodes)
  const canSubmit = validationErrors.length === 0

  const renderField = (field: GuidedTemplateFieldDefinition) => {
    const handleValueChange = (fieldKey: GuidedTemplateFieldKey, value: string) => {
      setForm((current) => ({ ...current, [fieldKey]: value }))
    }

    if (field.input_type === 'credential_ref') {
      return (
        <div key={field.key} className="space-y-1">
          <div className="text-sm font-medium">
            {tr(`fields.${field.key}.label`)}
            {field.required ? ' *' : ''}
          </div>
          <CredentialRefPicker
            value={effectiveForm.credential_ref}
            onChange={(value) => handleValueChange('credential_ref', value)}
            helperText={i18n.t('ai-backends:message_credentials_are_shared_refs_and_may_be_reused_across_backend_providers')}
          />
          {field.description ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr(`fields.${field.key}.description`)}</div>
          ) : null}
        </div>
      )
    }

    if (field.input_type === 'node_select') {
      return (
        <div key={field.key} className="space-y-1">
          <div className="text-sm font-medium">
            {tr(`fields.${field.key}.label`)}
            {field.required ? ' *' : ''}
          </div>
          <select
            className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
            value={effectiveForm.node_uuid}
            onChange={(event) => handleValueChange('node_uuid', event.target.value)}
          >
            <option value="">{tr('select_a_node_148')}</option>
            {nodes.map((node) => (
              <option key={node.uuid} value={node.uuid}>
                {node.name?.trim() ? `${node.name.trim()} (${node.uuid})` : node.uuid}
              </option>
            ))}
          </select>
          {nodesQuery.isLoading ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('loading_nodes')}</div>
          ) : field.description ? (
            <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr(`fields.${field.key}.description`)}</div>
          ) : null}
        </div>
      )
    }

    return (
      <div key={field.key} className="space-y-1">
        <div className="text-sm font-medium">
          {tr(`fields.${field.key}.label`)}
          {field.required ? ' *' : ''}
        </div>
        {field.key === 'model' ? (
          <BackendModelInput
            provider={effectiveForm.provider_name || props.template.provider_name}
            profile={props.template.api_profile}
            value={effectiveForm.model}
            onChange={(value) => handleValueChange('model', value)}
          />
        ) : (
          <Input
            value={effectiveForm[field.key]}
            onChange={(event) => handleValueChange(field.key, event.target.value)}
            placeholder={tr(`fields.${field.key}.placeholder`)}
          />
        )}
        {field.description ? (
          <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr(`fields.${field.key}.description`)}</div>
        ) : null}
      </div>
    )
  }

  return (
    <DialogContent>
      <DialogHeader
        title={tr(`templates.${props.template.id}.editor_title`)}
        description={tr(`templates.${props.template.id}.editor_description`)}
      />

      <div className="space-y-4">
        <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">{tr('this_guided_flow_only_shows_the_settings_most_users_need_choose_custom_back')} </div>

        <div className="grid grid-cols-2 gap-3">
          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('template')}</div>
            <div className="flex h-9 items-center rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--muted))] px-3 text-sm">
              {tr(`templates.${props.template.id}.title`)}
            </div>
          </div>
          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('deploy_to')}</div>
            <div className="flex h-9 items-center rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--muted))] px-3 text-sm">
              {resolveGuidedTemplatePlacementSummary(props.template)}
            </div>
          </div>
        </div>

        {fieldRows.map((row, rowIndex) => (
          <div key={`${props.template.id}-row-${rowIndex}`} className="grid grid-cols-2 gap-3">
            {row.map((field) => renderField(field))}
            {row.length === 1 ? <div /> : null}
          </div>
        ))}

        {props.template.placement_scope === 'all_nodes' &&
        !isGuidedTemplateFieldVisible(props.template, 'credential_ref') ? (
          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('routing')}</div>
            <div className="rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--muted))] px-3 py-2 text-sm text-[hsl(var(--muted-foreground))]">{tr('this_template_creates_placements_on_every_registered_node_by_default')} </div>
          </div>
        ) : null}

        {validationErrors.length > 0 ? (
          <div className="rounded-[var(--radius)] border border-[hsl(var(--destructive))] bg-[hsl(var(--destructive))/0.08] px-3 py-2 text-xs text-[hsl(var(--destructive))]">
            {validationErrors.join(' ')}
          </div>
        ) : null}
      </div>

      <div className="mt-4 flex items-center justify-end gap-2 border-t border-[hsl(var(--border))] pt-3">
        <Button variant="secondary" onClick={() => props.onOpenChange(false)}>{tr('cancel')} </Button>
        <Button
          disabled={!canSubmit}
          onClick={async () => {
            try {
              await props.onSubmit(
                buildGuidedTemplatePayload(props.template, effectiveForm),
                buildGuidedTemplatePlacementPolicy(props.template, effectiveForm, nodes),
              )
              props.onOpenChange(false)
            } catch (error) {
              toast.error((error as Error).message)
            }
          }}
        >
          {tr(`templates.${props.template.id}.submit_label`)}
        </Button>
      </div>
    </DialogContent>
  )
}
