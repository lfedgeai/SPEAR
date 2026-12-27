// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/**
 * Unified AI backends list page.
 * 统一 AI backend 列表页。
 */

import { Link } from 'react-router-dom'
import { useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import {
  createAiBackend,
  deleteAiBackend,
  listAiBackends,
  listAiBackendNodeStatuses,
  listAiModelViews,
  preflightAiBackend,
  setAiBackendDesiredState,
  upsertAiBackendPlacement,
  updateAiBackend,
  type AiBackendNodeStatusSnapshot,
  type AiBackendSummary,
  type WriteAiBackendInput,
} from '@/api/ai-backends'
import { listNodes } from '@/api/nodes'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import { ListSummary } from '@/features/shared/ListSummary'
import { useListTotal } from '@/features/shared/useListTotal'

import AiBackendEditorDialog from './AiBackendEditorDialog'
import BackendTemplatePickerDialog from './BackendTemplatePickerDialog'
import type { PlacementPolicyInput } from './AiBackendEditorForm'
import { getAiBackendProviderLabel } from './backendProfiles'
import { getAiBackendTemplate, type AiBackendTemplateId } from './backendTemplates'
import TemplateBackendCreateDialog from './TemplateBackendCreateDialog'

function StateBadge(props: { state: string }) {
  const { t: tr } = useTranslation('ai-backends')
  if (props.state === 'enabled') return <Badge variant="success">{tr('enabled')}</Badge>
  if (props.state === 'disabled') return <Badge variant="secondary">{tr('disabled')}</Badge>
  return <Badge variant="secondary">{props.state}</Badge>
}

function AvailabilityBadge(props: { readyNodes: number }) {
  const { t: tr } = useTranslation('ai-backends')
  if (props.readyNodes > 0) return <Badge variant="success">{tr('available')}</Badge>
  return <Badge variant="secondary">{tr('unavailable')}</Badge>
}

function summarizeBackendStatusReason(statuses: AiBackendNodeStatusSnapshot[] | undefined): string {
  if (!statuses || statuses.length === 0) {
    return i18n.t('ai-backends:message_no_node_status')
  }

  const priorityOrder: Array<AiBackendNodeStatusSnapshot['status']> = [
    'error',
    'degraded',
    'reconciling',
    'pending',
    'disabled',
    'ready',
    'unspecified',
  ]

  const sorted = [...statuses].sort(
    (left, right) => priorityOrder.indexOf(left.status) - priorityOrder.indexOf(right.status),
  )
  const primary = sorted[0]
  const normalizedReason = primary.status_reason?.trim()
  const sameReasonCount = statuses.filter((status) => {
    return (
      status.status === primary.status &&
      (status.status_reason?.trim() || '') === (normalizedReason || '')
    )
  }).length

  const label = normalizedReason || primary.status
  if (statuses.length === 1) {
    return label
  }
  if (sameReasonCount > 1) {
    return i18n.t('ai-backends:format_v0_v1_nodes', { v0: label, v1: sameReasonCount })
  }
  return `${label} (${primary.node_uuid})`
}

export default function AiBackendsPage() {
  const { t: tr } = useTranslation('ai-backends')
  const queryClient = useQueryClient()
  const [editDialogOpen, setEditDialogOpen] = useState(false)
  const [templatePickerOpen, setTemplatePickerOpen] = useState(false)
  const [selectedCreateTemplateId, setSelectedCreateTemplateId] =
    useState<AiBackendTemplateId | null>(null)
  const [editingBackend, setEditingBackend] = useState<AiBackendSummary | null>(null)
  const [viewMode, setViewMode] = useState<'backends' | 'models'>('backends')
  const [search, setSearch] = useState('')
  const [hostingFilter, setHostingFilter] = useState<'all' | 'remote' | 'local'>('all')
  const [stateFilter, setStateFilter] = useState<'all' | 'enabled' | 'disabled'>('all')
  const [availabilityFilter, setAvailabilityFilter] = useState<'all' | 'available' | 'unavailable'>(
    'all',
  )
  const [pageSize, setPageSize] = useState(20)
  const [page, setPage] = useState(1)
  const selectedCreateTemplate = selectedCreateTemplateId
    ? getAiBackendTemplate(selectedCreateTemplateId)
    : undefined
  const guidedCreateTemplate =
    selectedCreateTemplate?.input_mode === 'guided' ? selectedCreateTemplate : undefined
  const customCreateTemplate =
    selectedCreateTemplate?.input_mode === 'custom' ? selectedCreateTemplate : undefined
  const overall = useListTotal([viewMode === 'backends' ? 'ai-backends' : 'ai-model-views'], async () => {
    const result = viewMode === 'backends'
      ? await listAiBackends({ limit: 1 })
      : await listAiModelViews({ limit: 1 })
    return result.success ? result.total_count : undefined
  })

  const query = useQuery({
    queryKey: ['ai-backends', search, hostingFilter, stateFilter, pageSize, page],
    queryFn: () =>
      listAiBackends({
        q: search || undefined,
        hosting: hostingFilter === 'all' ? undefined : hostingFilter,
        desired_state: stateFilter === 'all' ? undefined : stateFilter,
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    refetchInterval: 15_000,
  })
  const modelQuery = useQuery({
    queryKey: ['ai-model-views', search, hostingFilter, availabilityFilter, pageSize, page],
    queryFn: () =>
      listAiModelViews({
        q: search || undefined,
        hosting: hostingFilter === 'all' ? undefined : hostingFilter,
        status: availabilityFilter === 'all' ? undefined : availabilityFilter,
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    refetchInterval: 15_000,
  })

  const createMutation = useMutation({
    mutationFn: async (input: {
      backend: WriteAiBackendInput
      placementPolicy?: PlacementPolicyInput
    }) => {
      const targetNodeUuids =
        input.placementPolicy?.scope === 'all_nodes'
          ? (await listNodes({ sort_by: 'last_heartbeat', order: 'desc', limit: 200 })).nodes.map(
              (node) => node.uuid,
            )
          : input.placementPolicy?.node_uuids || []

      if (input.placementPolicy && targetNodeUuids.length === 0) {
        throw new Error(i18n.t('ai-backends:message_no_nodes_available_for_placement'))
      }

      const supportsRemotePreflight = input.backend.hosting === 'remote'
      const supportsLocalPreflight =
        input.backend.hosting === 'local' && input.backend.api_profile === 'llamacpp'
      if ((supportsRemotePreflight || supportsLocalPreflight) && targetNodeUuids.length > 0) {
        const preflight = await preflightAiBackend({
          backend: input.backend,
          node_uuids: targetNodeUuids,
          verification_policy:
            targetNodeUuids.length <= 1 ? 'single_node_strict' : 'sampled_strict',
          requested_checks:
            input.backend.hosting === 'remote'
              ? input.backend.api_profile === 'ollama_chat'
                ? ['connectivity', 'model_access']
                // Filetrans probes upload authorization without a paid job.
                // Filetrans 探测上传权限，不创建付费任务。
                : input.backend.api_profile === 'asr_qwen_http'
                  ? ['connectivity', 'auth']
                : ['connectivity', 'auth', 'model_access']
              : undefined,
        })
        if (!preflight.success) {
          throw new Error(preflight.message || i18n.t('ai-backends:message_ai_backend_preflight_failed'))
        }
      }

      const response = await createAiBackend(input.backend)
      if (!response.success) throw new Error(response.message || i18n.t('ai-backends:message_failed_to_create_ai_backend'))
      const backendId = response.backend?.backend_id
      if (!backendId) throw new Error(i18n.t('ai-backends:message_backend_created_without_backend_id'))

      if (input.placementPolicy) {
        await Promise.all(
          targetNodeUuids.map(async (nodeUuid) => {
            const placementResponse = await upsertAiBackendPlacement({
              backend_id: backendId,
              node_uuid: nodeUuid,
              desired_state: input.placementPolicy?.desired_state,
              weight_override: input.placementPolicy?.weight_override,
              priority_override: input.placementPolicy?.priority_override,
            })
            if (!placementResponse.success) {
              throw new Error(
                placementResponse.message || i18n.t('ai-backends:format_failed_to_create_placement_for_v0', { v0: nodeUuid }),
              )
            }
          }),
        )
      }
      return response
    },
    onSuccess: async () => {
      toast.success(i18n.t('ai-backends:message_ai_backend_created'))
      await query.refetch()
      await overall.refetch()
      await queryClient.invalidateQueries({ queryKey: ['ai-model-views'] })
    },
  })

  const updateMutation = useMutation({
    mutationFn: async (input: { backendId: string; payload: WriteAiBackendInput }) => {
      const response = await updateAiBackend(input.backendId, input.payload)
      if (!response.success) throw new Error(response.message || i18n.t('ai-backends:message_failed_to_update_ai_backend'))
      return response
    },
    onSuccess: async () => {
      toast.success(i18n.t('ai-backends:message_ai_backend_updated'))
      await query.refetch()
      await overall.refetch()
      await queryClient.invalidateQueries({ queryKey: ['ai-model-views'] })
    },
  })

  const deleteMutation = useMutation({
    mutationFn: async (backendId: string) => {
      const response = await deleteAiBackend(backendId)
      if (!response.success) throw new Error(response.message || i18n.t('ai-backends:message_failed_to_delete_ai_backend'))
      return response
    },
    onSuccess: async () => {
      toast.success(i18n.t('ai-backends:message_ai_backend_deleted'))
      await query.refetch()
      await overall.refetch()
      await queryClient.invalidateQueries({ queryKey: ['ai-model-views'] })
    },
  })

  const stateMutation = useMutation({
    mutationFn: async (input: { backendId: string; desiredState: 'enabled' | 'disabled' }) => {
      const response = await setAiBackendDesiredState(input.backendId, input.desiredState)
      if (!response.success) {
        throw new Error(response.message || i18n.t('ai-backends:message_failed_to_change_desired_state'))
      }
      return response
    },
    onSuccess: async () => {
      toast.success(i18n.t('ai-backends:message_desired_state_updated'))
      await query.refetch()
      await overall.refetch()
      await queryClient.invalidateQueries({ queryKey: ['ai-model-views'] })
    },
  })

  const backends = query.data?.backends || []
  const modelViews = modelQuery.data?.views || []
  const statusReasonQuery = useQuery({
    queryKey: ['ai-backend-status-reasons', backends.map((backend) => backend.backend_id)],
    enabled: viewMode === 'backends' && backends.length > 0,
    refetchInterval: 15_000,
    queryFn: async () => {
      const entries = await Promise.all(
        backends.map(async (backend) => {
          const response = await listAiBackendNodeStatuses(backend.backend_id)
          return [
            backend.backend_id,
            summarizeBackendStatusReason(response.success ? response.statuses : undefined),
          ] as const
        }),
      )
      return Object.fromEntries(entries)
    },
  })
  const statusReasonByBackendId = statusReasonQuery.data || {}
  const totalCount =
    viewMode === 'backends' ? query.data?.total_count || 0 : modelQuery.data?.total_count || 0
  const totalPages = Math.max(1, Math.ceil(totalCount / pageSize))
  const currentPage = Math.min(page, totalPages)

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="text-lg font-semibold">{tr('ai_backends')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('control_plane_write_resources_with_an_embedded_aggregated_model_view')} </div>
        </div>
        <div className="flex items-center gap-2">
          <Button
            variant="secondary"
            onClick={() => Promise.all([viewMode === 'backends' ? query.refetch() : modelQuery.refetch(), overall.refetch()])}
          >{tr('refresh')} </Button>
          <Button
            onClick={() => {
              setEditingBackend(null)
              setTemplatePickerOpen(true)
            }}
          >{tr('add_backend')} </Button>
        </div>
      </div>

      <ListSummary total={overall.data} loading={overall.isPending} error={overall.isError}
        scope={tr(viewMode === 'backends' ? 'shared:summary.scopes.backends' : 'shared:summary.scopes.models')} />
      <Card>
        <CardHeader>
          <CardTitle>{tr('view')}</CardTitle>
        </CardHeader>
        <CardContent className="flex flex-wrap items-center gap-2">
          <Button
            variant={viewMode === 'backends' ? 'default' : 'secondary'}
            onClick={() => {
              setViewMode('backends')
              setPage(1)
            }}
          >{tr('backends')} </Button>
          <Button
            variant={viewMode === 'models' ? 'default' : 'secondary'}
            onClick={() => {
              setViewMode('models')
              setPage(1)
            }}
          >{tr('model_views')} </Button>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>{tr('filters')}</CardTitle>
        </CardHeader>
        <CardContent className="grid gap-3 md:grid-cols-4">
          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('search')}</div>
            <Input
              value={search}
              onChange={(event) => {
                setSearch(event.target.value)
                setPage(1)
              }}
              placeholder={tr('name_provider_model_backend_id')}
            />
          </div>
          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('hosting')}</div>
            <select
              className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={hostingFilter}
              onChange={(event) => {
                setHostingFilter(event.target.value as 'all' | 'remote' | 'local')
                setPage(1)
              }}
            >
              <option value="all">{tr('all')}</option>
              <option value="remote">{tr('remote')}</option>
              <option value="local">{tr('local')}</option>
            </select>
          </div>
          <div className="space-y-1">
            <div className="text-sm font-medium">
              {viewMode === 'backends' ? tr('desired_state') : tr('availability')}
            </div>
            <select
              className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={viewMode === 'backends' ? stateFilter : availabilityFilter}
              onChange={(event) => {
                if (viewMode === 'backends') {
                  setStateFilter(event.target.value as 'all' | 'enabled' | 'disabled')
                } else {
                  setAvailabilityFilter(event.target.value as 'all' | 'available' | 'unavailable')
                }
                setPage(1)
              }}
            >
              <option value="all">{tr('all')}</option>
              {viewMode === 'backends' ? (
                <>
                  <option value="enabled">{tr('enabled')}</option>
                  <option value="disabled">{tr('disabled')}</option>
                </>
              ) : (
                <>
                  <option value="available">{tr('available')}</option>
                  <option value="unavailable">{tr('unavailable')}</option>
                </>
              )}
            </select>
          </div>
          <div className="space-y-1">
            <div className="text-sm font-medium">{tr('page_size')}</div>
            <select
              className="h-9 w-full rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={String(pageSize)}
              onChange={(event) => {
                setPageSize(Number(event.target.value))
                setPage(1)
              }}
            >
              <option value="10">10</option>
              <option value="20">20</option>
              <option value="50">50</option>
              <option value="100">100</option>
            </select>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>
            {viewMode === 'backends'
              ? i18n.t('ai-backends:format_backends_v0_v1', { v0: backends.length, v1: totalCount })
              : i18n.t('ai-backends:format_model_views_v0_v1', { v0: modelViews.length, v1: totalCount })}
          </CardTitle>
        </CardHeader>
        <CardContent>
          {viewMode === 'backends' && query.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
          ) : viewMode === 'models' && modelQuery.isLoading ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
          ) : viewMode === 'backends' && query.isError ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load')}</div>
          ) : viewMode === 'models' && modelQuery.isError ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load')}</div>
          ) : viewMode === 'backends' && !query.data?.success ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {query.data?.message || tr('failed_to_load')}
            </div>
          ) : viewMode === 'models' && !modelQuery.data?.success ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {modelQuery.data?.message || tr('failed_to_load')}
            </div>
          ) : totalCount > 0 && viewMode === 'backends' ? (
            <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
              <table className="w-full text-sm">
                <thead className="bg-[hsl(var(--muted))] text-left text-xs text-[hsl(var(--muted-foreground))]">
                  <tr>
                    <th className="px-3 py-2">{tr('name')}</th>
                    <th className="px-3 py-2">{tr('provider_model')}</th>
                    <th className="px-3 py-2">{tr('hosting')}</th>
                    <th className="px-3 py-2">{tr('api_profile')}</th>
                    <th className="px-3 py-2">{tr('desired_state_79')}</th>
                    <th className="px-3 py-2">{tr('status_reason')}</th>
                    <th className="px-3 py-2">{tr('generation')}</th>
                    <th className="px-3 py-2">{tr('actions')}</th>
                  </tr>
                </thead>
                <tbody>
                  {backends.map((backend) => (
                    <tr key={backend.backend_id} className="border-t border-[hsl(var(--border))]">
                      <td className="px-3 py-2">
                        <div className="font-medium">
                          <Link
                            to={`/ai-backends/${encodeURIComponent(backend.backend_id)}`}
                            className="hover:underline"
                          >
                            {backend.display_name}
                          </Link>
                        </div>
                        <div className="font-mono text-xs text-[hsl(var(--muted-foreground))]">
                          {backend.backend_id}
                        </div>
                      </td>
                      <td className="px-3 py-2">
                        <div className="text-xs">
                          {getAiBackendProviderLabel(backend.provider_name)}
                        </div>
                        <div className="font-mono text-xs text-[hsl(var(--muted-foreground))]">
                          {backend.model}
                        </div>
                      </td>
                      <td className="px-3 py-2 font-mono text-xs">{backend.hosting}</td>
                      <td className="px-3 py-2 font-mono text-xs">{backend.api_profile}</td>
                      <td className="px-3 py-2">
                        <StateBadge state={backend.desired_state} />
                      </td>
                      <td className="px-3 py-2">
                        <div className="max-w-[240px] truncate text-xs text-[hsl(var(--muted-foreground))]">
                          {statusReasonQuery.isLoading
                            ? tr('loading')
                            : statusReasonByBackendId[backend.backend_id] || tr('no_node_status')}
                        </div>
                      </td>
                      <td className="px-3 py-2 text-xs">{backend.generation}</td>
                      <td className="px-3 py-2">
                        <div className="flex flex-wrap items-center gap-2">
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => {
                              setEditingBackend(backend)
                              setEditDialogOpen(true)
                            }}
                          >{tr('edit')} </Button>
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={async () => {
                              await stateMutation.mutateAsync({
                                backendId: backend.backend_id,
                                desiredState:
                                  backend.desired_state === 'enabled' ? 'disabled' : 'enabled',
                              })
                            }}
                          >
                            {backend.desired_state === 'enabled' ? tr('disable') : tr('enable')}
                          </Button>
                          <Button
                            variant="destructive"
                            size="sm"
                            onClick={async () => {
                              if (!window.confirm(i18n.t('ai-backends:format_delete_backend_v0', { v0: backend.display_name }))) return
                              await deleteMutation.mutateAsync(backend.backend_id)
                            }}
                          >{tr('delete')} </Button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : totalCount > 0 && viewMode === 'models' ? (
            <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
              <table className="w-full text-sm">
                <thead className="bg-[hsl(var(--muted))] text-left text-xs text-[hsl(var(--muted-foreground))]">
                  <tr>
                    <th className="px-3 py-2">{tr('provider_model')}</th>
                    <th className="px-3 py-2">{tr('hosting')}</th>
                    <th className="px-3 py-2">{tr('availability')}</th>
                    <th className="px-3 py-2">{tr('ready_nodes_83')}</th>
                    <th className="px-3 py-2">{tr('enabled_nodes_84')}</th>
                    <th className="px-3 py-2">{tr('backends')}</th>
                    <th className="px-3 py-2">{tr('actions')}</th>
                  </tr>
                </thead>
                <tbody>
                  {modelViews.map((view) => (
                    <tr
                      key={`${view.hosting}:${view.provider_name}:${view.model}`}
                      className="border-t border-[hsl(var(--border))]"
                    >
                      <td className="px-3 py-2">
                        <div className="font-medium">
                          {getAiBackendProviderLabel(view.provider_name)}
                        </div>
                        <div className="font-mono text-xs text-[hsl(var(--muted-foreground))]">
                          {view.model}
                        </div>
                      </td>
                      <td className="px-3 py-2 font-mono text-xs">{view.hosting}</td>
                      <td className="px-3 py-2">
                        <AvailabilityBadge readyNodes={view.ready_nodes} />
                      </td>
                      <td className="px-3 py-2 text-xs">
                        {view.ready_nodes} / {view.total_nodes}
                      </td>
                      <td className="px-3 py-2 text-xs">{view.enabled_nodes}</td>
                      <td className="px-3 py-2 text-xs">{view.backend_ids.length}</td>
                      <td className="px-3 py-2">
                        <Link
                          to={`/ai-models/${encodeURIComponent(view.hosting)}/${encodeURIComponent(view.provider_name)}/${encodeURIComponent(view.model)}`}
                          className="text-sm text-[hsl(var(--primary))] hover:underline"
                        >{tr('view_details')} </Link>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (viewMode === 'backends' && query.data?.success) ||
            (viewMode === 'models' && modelQuery.data?.success) ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">
              {viewMode === 'backends'
                ? tr('no_ai_backends_matched_the_current_filters')
                : tr('no_model_views_matched_the_current_filters')}
            </div>
          ) : null}
          {totalCount > pageSize ? (
            <div className="mt-3 flex items-center justify-between gap-3 text-sm">
              <div className="text-[hsl(var(--muted-foreground))]">{tr('page')} {currentPage} / {totalPages}
              </div>
              <div className="flex items-center gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={currentPage <= 1}
                  onClick={() => setPage((current) => Math.max(1, current - 1))}
                >{tr('previous')} </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={currentPage >= totalPages}
                  onClick={() => setPage((current) => Math.min(totalPages, current + 1))}
                >{tr('next')} </Button>
              </div>
            </div>
          ) : null}
        </CardContent>
      </Card>

      <BackendTemplatePickerDialog
        open={templatePickerOpen}
        onOpenChange={setTemplatePickerOpen}
        onSelectTemplate={(templateId) => {
          setTemplatePickerOpen(false)
          setSelectedCreateTemplateId(templateId)
        }}
      />

      <TemplateBackendCreateDialog
        open={!!guidedCreateTemplate}
        template={guidedCreateTemplate}
        onOpenChange={(open) => {
          if (!open) {
            setSelectedCreateTemplateId(null)
          }
        }}
        onSubmit={async (input, placementPolicy) => {
          await createMutation.mutateAsync({ backend: input, placementPolicy })
        }}
      />

      <AiBackendEditorDialog
        open={!!customCreateTemplate}
        title={customCreateTemplate?.editor_title}
        description={customCreateTemplate?.editor_description}
        submitLabel={customCreateTemplate?.submit_label}
        onOpenChange={(open) => {
          if (!open) {
            setSelectedCreateTemplateId(null)
          }
        }}
        onSubmit={async (input, placementPolicy) => {
          await createMutation.mutateAsync({ backend: input, placementPolicy })
        }}
      />

      <AiBackendEditorDialog
        open={editDialogOpen}
        backend={editingBackend}
        onOpenChange={setEditDialogOpen}
        onSubmit={async (input, placementPolicy) => {
          if (editingBackend?.backend_id) {
            await updateMutation.mutateAsync({
              backendId: editingBackend.backend_id,
              payload: input,
            })
            return
          }
          await createMutation.mutateAsync({ backend: input, placementPolicy })
        }}
      />
    </div>
  )
}
