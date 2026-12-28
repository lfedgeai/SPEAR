// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { useTranslation } from '../../i18n'
/**
 * Editor dialog for unified AI backends.
 * 统一 AI backend 的编辑对话框。
 */

import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { toast } from 'sonner'

import type {
  AiBackendSummary,
  AiBackendDesiredState,
  AiBackendHosting,
  WriteAiBackendInput,
} from '@/api/ai-backends'
import { listNodes } from '@/api/nodes'
import { Button } from '@spear/web-ui/button'
import { Dialog, DialogContent, DialogHeader } from '@/components/ui/dialog'
import { Input } from '@spear/web-ui/input'
import { BackendModelInput } from './BackendModelInput'
import {
  apiProfileOptionsFor,
  buildPayload,
  buildPlacementPolicy,
  defaultApiProfileFor,
  defaultPlacementScopeForHosting,
  defaultProviderForHosting,
  defaultsForProfile,
  FEATURE_OPTIONS,
  formFromBackend,
  type AiBackendEditorFormState as FormState,
  OPERATION_OPTIONS,
  type PlacementPolicyInput,
  providerOptionsForHosting,
  splitCsv,
  toggleCsvValue,
  TRANSPORT_OPTIONS,
  emptyForm,
  validateForm,
} from './AiBackendEditorForm'
import type { GuidedAiBackendTemplatePreset } from './backendTemplates'
import LocalLlamaCppFields from './LocalLlamaCppFields'
import PlacementSection from './PlacementSection'
import RemoteBackendFields from './RemoteBackendFields'
import {
  defaultsSupportsTools,
  getAiBackendProviderLabel,
  getSupportsToolsDefaultHelperText,
} from './backendProfiles'

function deriveInitialFormState(props: {
  backend?: AiBackendSummary | null
  initialHosting?: AiBackendHosting
  initialTemplate?: GuidedAiBackendTemplatePreset
}): FormState {
  if (props.backend) {
    return formFromBackend(props.backend)
  }
  if (props.initialTemplate) {
    const template = props.initialTemplate
    const form = emptyForm(template.hosting)
    const defaults = defaultsForProfile(
      template.hosting,
      template.provider_name,
      template.api_profile,
    )
    return {
      ...form,
      provider_name: template.provider_name,
      api_profile: template.api_profile,
      model: defaults.model,
      base_url: defaults.base_url,
      operations: defaults.operations.join(', '),
      features: defaults.features,
      transports: defaults.transports,
      placement_scope: defaultPlacementScopeForHosting(template.hosting),
    }
  }
  return emptyForm(props.initialHosting ?? 'remote')
}

function applySingleNodePlacementDefault(
  form: FormState,
  nodes: Array<{ uuid: string }>,
  isEditing: boolean,
): FormState {
  if (isEditing) return form
  if (form.placement_scope !== 'single_node') return form
  if (form.placement_node_uuid.trim()) return form
  if (nodes.length !== 1) return form
  return { ...form, placement_node_uuid: nodes[0].uuid }
}

function resolveFieldWithKindDefaults(
  currentValue: string,
  previousDefault: string,
  nextDefault: string,
): string {
  const trimmedCurrent = currentValue.trim()
  if (!trimmedCurrent || trimmedCurrent === previousDefault.trim()) {
    return nextDefault
  }
  return currentValue
}

export default function AiBackendEditorDialog(props: {
  open: boolean
  backend?: AiBackendSummary | null
  initialHosting?: AiBackendHosting
  initialTemplate?: GuidedAiBackendTemplatePreset
  title?: string
  description?: string
  submitLabel?: string
  onOpenChange: (open: boolean) => void
  onSubmit: (input: WriteAiBackendInput, placementPolicy?: PlacementPolicyInput) => Promise<void>
}) {
  // Remount the dialog body on open/input identity changes so form state resets
  // from props without a sync effect. / 当打开状态或输入对象变化时重建对话框主体，
  // 让表单直接从 props 重新初始化，而不是依赖同步 effect。
  const dialogKey = `${props.open ? 'open' : 'closed'}:${props.backend?.backend_id || 'create'}:${props.initialHosting || 'auto'}:${props.initialTemplate?.id || 'default'}`

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      {props.open ? <AiBackendEditorDialogBody key={dialogKey} {...props} /> : null}
    </Dialog>
  )
}

function AiBackendEditorDialogBody(props: {
  open: boolean
  backend?: AiBackendSummary | null
  initialHosting?: AiBackendHosting
  initialTemplate?: GuidedAiBackendTemplatePreset
  title?: string
  description?: string
  submitLabel?: string
  onOpenChange: (open: boolean) => void
  onSubmit: (input: WriteAiBackendInput, placementPolicy?: PlacementPolicyInput) => Promise<void>
}) {
  const { t: tr } = useTranslation('ai-backends')
  const [form, setForm] = useState<FormState>(() => deriveInitialFormState(props))
  const isEditing = !!props.backend?.backend_id
  const forcedHosting = !isEditing ? props.initialHosting : undefined
  const nodesQuery = useQuery({
    queryKey: ['nodes-for-placement'],
    queryFn: () => listNodes({ sort_by: 'last_heartbeat', order: 'desc', limit: 200 }),
    enabled: !isEditing,
    staleTime: 15_000,
  })
  const nodes = useMemo(() => nodesQuery.data?.nodes ?? [], [nodesQuery.data?.nodes])
  const effectiveForm = useMemo(
    () => applySingleNodePlacementDefault(form, nodes, isEditing),
    [form, isEditing, nodes],
  )

  const validationErrors = validateForm(effectiveForm, { isEditing, nodes })
  const canSubmit = validationErrors.length === 0
  const disableReason = validationErrors[0] || ''
  const selectedOperations = useMemo(
    () => splitCsv(effectiveForm.operations),
    [effectiveForm.operations],
  )
  const selectedFeatures = useMemo(() => splitCsv(effectiveForm.features), [effectiveForm.features])
  const selectedPlacementNodes = useMemo(
    () => splitCsv(effectiveForm.placement_node_uuids),
    [effectiveForm.placement_node_uuids],
  )
  const supportsToolsHelperText = getSupportsToolsDefaultHelperText(effectiveForm.provider_name, effectiveForm.api_profile)
  const missingRecommendedSupportsTools = useMemo(
    () =>
      isEditing &&
      defaultsSupportsTools(effectiveForm.provider_name, effectiveForm.api_profile) &&
      !selectedFeatures.includes('supports_tools'),
    [effectiveForm.api_profile, effectiveForm.provider_name, isEditing, selectedFeatures],
  )
  const providerOptions = useMemo(
    () => providerOptionsForHosting(effectiveForm.hosting, effectiveForm.provider_name),
    [effectiveForm.hosting, effectiveForm.provider_name],
  )
  const apiProfileOptions = useMemo(
    () => apiProfileOptionsFor(effectiveForm.hosting, effectiveForm.api_profile),
    [effectiveForm.api_profile, effectiveForm.hosting],
  )

  return (
    <DialogContent>
      <DialogHeader
        title={props.title ?? (isEditing ? tr('edit_ai_backend') : tr('create_ai_backend'))}
        description={
          props.description ?? tr('one_row_maps_to_one_canonical_backend_id_in_the_new_control_plane')
        }
      />

      <div className="min-h-0 flex-1 overflow-y-auto pr-1">
        <div className="space-y-3">
          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('display_name')}</div>
              <Input
                value={effectiveForm.display_name}
                onChange={(event) =>
                  setForm((current) => ({ ...current, display_name: event.target.value }))
                }
                placeholder={tr('e_g_openai_production')}
              />
            </div>
            {forcedHosting ? (
              <div className="space-y-1">
                <div className="text-sm font-medium">{tr('hosting')}</div>
                <div className="flex h-9 items-center rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--muted))] px-3 text-sm">
                  {forcedHosting}
                </div>
              </div>
            ) : (
              <div className="space-y-1">
                <div className="text-sm font-medium">{tr('hosting')}</div>
                <select
                  className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                  value={effectiveForm.hosting}
                  onChange={(event) =>
                    setForm((current) => {
                      const hosting = event.target.value as AiBackendHosting
                      // Hosting changes the protocol choices, not the configured identity.
                      // Hosting 只改变协议选项，不改写已配置的身份。
                      const nextProvider =
                        current.provider_name || defaultProviderForHosting(hosting)
                      const nextProfileOptions = apiProfileOptionsFor(hosting)
                      const nextProfile = nextProfileOptions.includes(current.api_profile)
                        ? current.api_profile
                        : defaultApiProfileFor(hosting, nextProvider)
                      const currentDefaults = defaultsForProfile(
                        current.hosting,
                        current.provider_name,
                        current.api_profile,
                      )
                      const nextDefaults = defaultsForProfile(hosting, nextProvider, nextProfile)
                      return {
                        ...current,
                        hosting,
                        provider_name: nextProvider,
                        model: resolveFieldWithKindDefaults(
                          current.model,
                          currentDefaults.model,
                          nextDefaults.model,
                        ),
                        api_profile: nextProfile,
                        operations: nextDefaults.operations.join(', '),
                        transports: nextDefaults.transports,
                        features: nextDefaults.features,
                        base_url: resolveFieldWithKindDefaults(
                          current.base_url,
                          currentDefaults.base_url,
                          nextDefaults.base_url,
                        ),
                        placement_scope: defaultPlacementScopeForHosting(hosting),
                        placement_node_uuid:
                          hosting === 'local' && nodes.length === 1 ? nodes[0].uuid : '',
                        placement_node_uuids: '',
                        model_url: '',
                      }
                    })
                  }
                >
                  <option value="remote">{tr('remote')}</option>
                  <option value="local">{tr('local')}</option>
                </select>
              </div>
            )}
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('provider')}</div>
              <input
                aria-label={tr('provider')}
                list="ai-backend-provider-presets"
                className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                value={effectiveForm.provider_name}
                onChange={(event) =>
                  setForm((current) => {
                    const providerName = event.target.value
                    const apiProfile = current.api_profile
                    const currentDefaults = defaultsForProfile(
                      current.hosting,
                      current.provider_name,
                      current.api_profile,
                    )
                    const nextDefaults = defaultsForProfile(
                      current.hosting,
                      providerName,
                      apiProfile,
                    )
                    return {
                      ...current,
                      provider_name: providerName,
                      model: resolveFieldWithKindDefaults(
                        current.model,
                        currentDefaults.model,
                        nextDefaults.model,
                      ),
                      api_profile: apiProfile,
                      operations: nextDefaults.operations.join(', '),
                      transports: nextDefaults.transports,
                      features: nextDefaults.features,
                      base_url: resolveFieldWithKindDefaults(
                        current.base_url,
                        currentDefaults.base_url,
                        nextDefaults.base_url,
                      ),
                    }
                  })
                }
              />
              <datalist id="ai-backend-provider-presets">
                {providerOptions.map((providerName) => (
                  <option key={providerName} value={providerName}>
                    {getAiBackendProviderLabel(providerName)}
                  </option>
                ))}
              </datalist>
            </div>
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('model')}</div>
              <BackendModelInput
                provider={effectiveForm.provider_name}
                profile={effectiveForm.api_profile}
                value={effectiveForm.model}
                onChange={(model) => setForm((current) => ({ ...current, model }))}
              />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('api_profile')}</div>
              <select
                className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                value={effectiveForm.api_profile}
                onChange={(event) =>
                  setForm((current) => {
                    const apiProfile = event.target.value
                    const currentDefaults = defaultsForProfile(
                      current.hosting,
                      current.provider_name,
                      current.api_profile,
                    )
                    const nextDefaults = defaultsForProfile(
                      current.hosting,
                      current.provider_name,
                      apiProfile,
                    )
                    return {
                      ...current,
                      model: resolveFieldWithKindDefaults(
                        current.model,
                        currentDefaults.model,
                        nextDefaults.model,
                      ),
                      api_profile: apiProfile,
                      operations: nextDefaults.operations.join(', '),
                      transports: nextDefaults.transports,
                      features: nextDefaults.features,
                      base_url: resolveFieldWithKindDefaults(
                        current.base_url,
                        currentDefaults.base_url,
                        nextDefaults.base_url,
                      ),
                    }
                  })
                }
              >
                {apiProfileOptions.map((apiProfile) => (
                  <option key={apiProfile} value={apiProfile}>
                    {apiProfile}
                  </option>
                ))}
              </select>
            </div>
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('desired_state')}</div>
              <select
                className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                value={effectiveForm.desired_state}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    desired_state: event.target.value as AiBackendDesiredState,
                  }))
                }
              >
                <option value="enabled">{tr('enabled')}</option>
                <option value="disabled">{tr('disabled')}</option>
              </select>
            </div>
          </div>

          {effectiveForm.hosting === 'remote' ? (
            <RemoteBackendFields form={effectiveForm} setForm={setForm} />
          ) : null}

          {effectiveForm.hosting === 'local' && effectiveForm.api_profile === 'llamacpp' ? (
            <LocalLlamaCppFields form={effectiveForm} setForm={setForm} />
          ) : null}

          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('operations')}</div>
            <div className="grid grid-cols-1 gap-2 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] px-3 py-2 md:grid-cols-2">
              {OPERATION_OPTIONS.map((operation) => (
                <label key={operation} className="flex items-center gap-2 text-sm">
                  <input
                    type="checkbox"
                    checked={selectedOperations.includes(operation)}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        operations: toggleCsvValue(
                          current.operations,
                          operation,
                          event.target.checked,
                        ),
                      }))
                    }
                  />
                  <span>{operation}</span>
                </label>
              ))}
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('features')}</div>
              <div className="grid grid-cols-1 gap-2 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] px-3 py-2">
                {FEATURE_OPTIONS.map((feature) => (
                  <label key={feature} className="flex items-center gap-2 text-sm">
                    <input
                      type="checkbox"
                      checked={selectedFeatures.includes(feature)}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          features: toggleCsvValue(current.features, feature, event.target.checked),
                        }))
                      }
                    />
                    <span>{feature}</span>
                  </label>
                ))}
              </div>
              {supportsToolsHelperText ? (
                <div className="text-xs text-[hsl(var(--muted-foreground))]">
                  {supportsToolsHelperText}
                </div>
              ) : null}
              {missingRecommendedSupportsTools ? (
                <div className="rounded-[var(--radius)] border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-900 dark:text-amber-200">
                  <div>{tr('this_existing_chat_backend_is_missing_supports_tools_so_cchat_sessions_with')} </div>
                  <div className="mt-2">
                    <Button
                      type="button"
                      size="sm"
                      variant="secondary"
                      onClick={() =>
                        setForm((current) => ({
                          ...current,
                          features: toggleCsvValue(current.features, 'supports_tools', true),
                        }))
                      }
                    >{tr('add_recommended_feature')} </Button>
                  </div>
                </div>
              ) : null}
            </div>
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('transports')}</div>
              <select
                className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
                value={effectiveForm.transports}
                onChange={(event) =>
                  setForm((current) => ({ ...current, transports: event.target.value }))
                }
              >
                {TRANSPORT_OPTIONS.map((transport) => (
                  <option key={transport} value={transport}>
                    {transport}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('weight')}</div>
              <Input
                value={effectiveForm.weight}
                onChange={(event) =>
                  setForm((current) => ({ ...current, weight: event.target.value }))
                }
                placeholder="100"
              />
            </div>
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('priority')}</div>
              <Input
                value={effectiveForm.priority}
                onChange={(event) =>
                  setForm((current) => ({ ...current, priority: event.target.value }))
                }
                placeholder="0"
              />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('labels')}</div>
              <textarea
                className="min-h-[88px] w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 py-2 text-sm"
                value={effectiveForm.labels}
                onChange={(event) =>
                  setForm((current) => ({ ...current, labels: event.target.value }))
                }
                placeholder={'env=prod\nteam=ml-platform'}
              />
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('one_key_value_pair_per_line')} </div>
            </div>
            <div className="space-y-1">
              <div className="text-sm font-medium">{tr('metadata')}</div>
              <textarea
                className="min-h-[88px] w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 py-2 font-mono text-xs"
                value={effectiveForm.metadata}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    metadata: event.target.value,
                  }))
                }
                placeholder={'{\n  "region": "us-east-1"\n}'}
              />
              <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('json_object_stored_on_the_backend_record')} </div>
            </div>
          </div>

          {effectiveForm.hosting === 'local' &&
          effectiveForm.api_profile.toLowerCase().includes('vllm') ? (
            <div className="rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">{tr('vllm_requires_an_existing_http_endpoint_reachable_from_the_target_node_spea')} </div>
          ) : null}

          {!isEditing ? (
            <PlacementSection
              form={effectiveForm}
              setForm={setForm}
              nodes={nodes}
              selectedPlacementNodes={selectedPlacementNodes}
              isLoadingNodes={nodesQuery.isLoading}
            />
          ) : null}

          {validationErrors.length > 0 ? (
            <div className="rounded-[var(--radius)] border border-[hsl(var(--destructive))] bg-[hsl(var(--destructive))/0.08] px-3 py-2 text-xs text-[hsl(var(--destructive))]">
              {validationErrors.join(' ')}
            </div>
          ) : null}
        </div>
      </div>
      <div className="mt-4 flex shrink-0 items-center justify-end gap-2 border-t border-[hsl(var(--border))] pt-3">
        <Button variant="secondary" onClick={() => props.onOpenChange(false)}>{tr('cancel')} </Button>
        <Button
          disabled={!canSubmit}
          title={canSubmit ? '' : disableReason}
          onClick={async () => {
            try {
              await props.onSubmit(
                buildPayload(effectiveForm),
                !isEditing ? buildPlacementPolicy(effectiveForm, nodes) : undefined,
              )
              props.onOpenChange(false)
            } catch (error) {
              toast.error((error as Error).message)
            }
          }}
        >
          {props.submitLabel ?? tr('save')}
        </Button>
      </div>
    </DialogContent>
  )
}
