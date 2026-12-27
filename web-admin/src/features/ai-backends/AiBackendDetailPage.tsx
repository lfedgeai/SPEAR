// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
/**
 * Unified AI backend detail page.
 * 统一 AI backend 详情页。
 */

import { Link, useParams } from 'react-router-dom'
import { useState, type ReactNode } from 'react'
import { useMutation, useQueries, useQuery, useQueryClient } from '@tanstack/react-query'
import { Copy } from 'lucide-react'
import { toast } from 'sonner'

import {
  deleteAiBackend,
  getAiBackend,
  listAiBackendNodeStatuses,
  listAiBackendPlacements,
  listAiModelViews,
  setAiBackendDesiredState,
  updateAiBackend,
  type AiModelView,
  type WriteAiBackendInput,
} from '@/api/ai-backends'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import StructuredDataPreview from '@/features/shared/StructuredDataPreview'

import {
  resolveBackendDetailSummary,
  resolveBackendProviderFields,
} from './AiBackendDetailPage.utils'
import AiBackendEditorDialog from './AiBackendEditorDialog'
import NodeStatusPanel from './NodeStatusPanel'
import PlacementPanel from './PlacementPanel'
import { getAiBackendProviderLabel } from './backendProfiles'

function StateBadge(props: { state: string }) {
  const { t: tr } = useTranslation('ai-backends')
  if (props.state === 'enabled') return <Badge variant="success">{tr('enabled')}</Badge>
  if (props.state === 'disabled') return <Badge variant="secondary">{tr('disabled')}</Badge>
  return <Badge variant="secondary">{props.state}</Badge>
}

function SummaryRow(props: { label: string; value: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 text-sm">
      <span className="text-[hsl(var(--muted-foreground))]">{props.label}</span>
      <span>{props.value}</span>
    </div>
  )
}

function RelatedModelViewsPanel(props: {
  backendId: string
  providerName: string
  model: string
  hosting: string
  views: AiModelView[]
}) {
  const { t: tr } = useTranslation('ai-backends')
  const matchedViews = props.views.filter(
    (view) =>
      view.provider_name === props.providerName &&
      view.model === props.model &&
      view.hosting === props.hosting &&
      view.backend_ids.includes(props.backendId),
  )

  return (
    <Card>
      <CardHeader>
        <CardTitle>{tr('read_model_views')}</CardTitle>
      </CardHeader>
      <CardContent>
        {matchedViews.length > 0 ? (
          <div className="space-y-3">
            {matchedViews.map((view) => (
              <div
                key={`${view.hosting}:${view.provider_name}:${view.model}`}
                className="rounded-[var(--radius)] border border-[hsl(var(--border))] p-3"
              >
                <div className="flex items-center justify-between text-sm">
                  <span className="font-medium">
                    {getAiBackendProviderLabel(view.provider_name)} / {view.model}
                  </span>
                  <span className="font-mono text-xs">{view.hosting}</span>
                </div>
                <div className="mt-2 grid grid-cols-3 gap-3 text-sm">
                  <SummaryRow label={tr('enabled_nodes')} value={view.enabled_nodes} />
                  <SummaryRow label={tr('ready_nodes')} value={view.ready_nodes} />
                  <SummaryRow label={tr('total_nodes')} value={view.total_nodes} />
                </div>
              </div>
            ))}
          </div>
        ) : (
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_related_read_model_rows_yet')} </div>
        )}
      </CardContent>
    </Card>
  )
}

export default function AiBackendDetailPage() {
  const { t: tr } = useTranslation('ai-backends')
  const { backendId = '' } = useParams()
  const [dialogOpen, setDialogOpen] = useState(false)
  const queryClient = useQueryClient()

  const detailQuery = useQuery({
    queryKey: ['ai-backend', backendId],
    queryFn: () => getAiBackend(backendId),
    enabled: !!backendId,
    refetchInterval: 15_000,
  })

  const [placementsQuery, statusesQuery, modelViewsQuery] = useQueries({
    queries: [
      {
        queryKey: ['ai-backend-placements', backendId],
        queryFn: () => listAiBackendPlacements({ backend_id: backendId }),
        enabled: !!backendId,
        refetchInterval: 15_000,
      },
      {
        queryKey: ['ai-backend-statuses', backendId],
        queryFn: () => listAiBackendNodeStatuses(backendId),
        enabled: !!backendId,
        refetchInterval: 15_000,
      },
      {
        queryKey: ['ai-model-views'],
        queryFn: () => listAiModelViews(),
        enabled: !!backendId,
        refetchInterval: 15_000,
      },
    ],
  })

  const backend = detailQuery.data?.backend || null
  const detailSummary = backend ? resolveBackendDetailSummary(backend) : null
  const providerFields = backend ? resolveBackendProviderFields(backend) : []

  const updateMutation = useMutation({
    mutationFn: async (input: WriteAiBackendInput) => {
      const response = await updateAiBackend(backendId, input)
      if (!response.success) throw new Error(response.message || i18n.t('ai-backends:message_failed_to_update_ai_backend'))
      return response
    },
    onSuccess: async () => {
      toast.success(i18n.t('ai-backends:message_ai_backend_updated'))
      await Promise.all([
        detailQuery.refetch(),
        placementsQuery.refetch(),
        statusesQuery.refetch(),
        modelViewsQuery.refetch(),
      ])
      await queryClient.invalidateQueries({ queryKey: ['ai-backends'] })
    },
  })

  const stateMutation = useMutation({
    mutationFn: async (desiredState: 'enabled' | 'disabled') => {
      const response = await setAiBackendDesiredState(backendId, desiredState)
      if (!response.success) throw new Error(response.message || i18n.t('ai-backends:message_failed_to_change_desired_state'))
      return response
    },
    onSuccess: async () => {
      toast.success(i18n.t('ai-backends:message_desired_state_updated'))
      await Promise.all([
        detailQuery.refetch(),
        placementsQuery.refetch(),
        statusesQuery.refetch(),
        modelViewsQuery.refetch(),
      ])
      await queryClient.invalidateQueries({ queryKey: ['ai-backends'] })
    },
  })

  const deleteMutation = useMutation({
    mutationFn: async () => {
      const response = await deleteAiBackend(backendId)
      if (!response.success) throw new Error(response.message || i18n.t('ai-backends:message_failed_to_delete_ai_backend'))
      return response
    },
    onSuccess: async () => {
      toast.success(i18n.t('ai-backends:message_ai_backend_deleted'))
      window.location.hash = '#/ai-backends'
    },
  })

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">
            {backend?.display_name || tr('ai_backend')}
          </div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to="/ai-backends" className="hover:underline">{tr('ai_backends')} </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{backendId}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => detailQuery.refetch()}>{tr('refresh')} </Button>
          {backend ? (
            <Button
              variant="secondary"
              onClick={async () => {
                await navigator.clipboard.writeText(backend.backend_id)
                toast.success(i18n.t('ai-backends:message_copied'))
              }}
            >
              <Copy className="h-4 w-4" />{tr('copy_id')} </Button>
          ) : null}
          {backend ? (
            <Button variant="secondary" onClick={() => setDialogOpen(true)}>{tr('edit')} </Button>
          ) : null}
          {backend ? (
            <Button
              variant="secondary"
              onClick={async () => {
                await stateMutation.mutateAsync(
                  backend.desired_state === 'enabled' ? 'disabled' : 'enabled',
                )
              }}
            >
              {backend.desired_state === 'enabled' ? tr('disable') : tr('enable')}
            </Button>
          ) : null}
          {backend ? (
            <Button
              variant="destructive"
              onClick={async () => {
                if (!window.confirm(i18n.t('ai-backends:format_delete_backend_v0', { v0: backend.display_name }))) return
                await deleteMutation.mutateAsync()
              }}
            >{tr('delete')} </Button>
          ) : null}
        </div>
      </div>

      {detailQuery.isLoading ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
      ) : detailQuery.isError ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load')}</div>
      ) : !detailQuery.data?.success ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">
          {detailQuery.data?.message || tr('failed_to_load')}
        </div>
      ) : !detailQuery.data.found || !backend ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('not_found')}</div>
      ) : (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-3">
            <Card>
              <CardHeader>
                <CardTitle>{tr('summary')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                <SummaryRow label={tr('backend_id')} value={<span className="font-mono text-xs">{backend.backend_id}</span>} />
                <SummaryRow label={tr('display_name')} value={backend.display_name} />
                <SummaryRow label={tr('desired_state')} value={<StateBadge state={backend.desired_state} />} />
                <SummaryRow label={tr('hosting')} value={<span className="font-mono text-xs">{backend.hosting}</span>} />
                <SummaryRow
                  label={tr('provider')}
                  value={<span className="text-xs">{getAiBackendProviderLabel(backend.provider_name)}</span>}
                />
                <SummaryRow label={tr('model')} value={<span className="font-mono text-xs">{backend.model}</span>} />
                <SummaryRow label={tr('api_profile')} value={<span className="font-mono text-xs">{backend.api_profile}</span>} />
                <SummaryRow label={tr('generation')} value={backend.generation} />
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>{tr('spec')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                <SummaryRow
                  label={tr('operations')}
                  value={<span className="font-mono text-xs">{detailSummary?.operations.join(', ') || '-'}</span>}
                />
                <SummaryRow
                  label={tr('features')}
                  value={<span className="font-mono text-xs">{detailSummary?.features.join(', ') || '-'}</span>}
                />
                <SummaryRow
                  label={tr('transports')}
                  value={<span className="font-mono text-xs">{detailSummary?.transports.join(', ') || '-'}</span>}
                />
                <SummaryRow
                  label={tr('base_url')}
                  value={<span className="font-mono text-xs">{detailSummary?.baseUrl || '-'}</span>}
                />
                <SummaryRow
                  label={tr('credential_ref')}
                  value={<span className="font-mono text-xs">{detailSummary?.credentialRef || '-'}</span>}
                />
                <SummaryRow label={tr('weight')} value={backend.spec?.weight ?? '-'} />
                <SummaryRow label={tr('priority')} value={backend.spec?.priority ?? '-'} />
              </CardContent>
            </Card>
          </div>

          {providerFields.length > 0 ? (
            <Card>
              <CardHeader>
                <CardTitle>{tr('provider_details')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                {providerFields.map((field) => (
                  <SummaryRow
                    key={field.label}
                    label={field.label}
                    value={<span className="font-mono text-xs">{field.value || '-'}</span>}
                  />
                ))}
              </CardContent>
            </Card>
          ) : null}

          <PlacementPanel
            backendId={backend.backend_id}
            placements={placementsQuery.data?.placements || []}
            onRefetch={async () => {
              await Promise.all([
                placementsQuery.refetch(),
                statusesQuery.refetch(),
                modelViewsQuery.refetch(),
                detailQuery.refetch(),
              ])
            }}
          />

          <NodeStatusPanel statuses={statusesQuery.data?.statuses || []} />

          <RelatedModelViewsPanel
            backendId={backend.backend_id}
            providerName={backend.provider_name}
            model={backend.model}
            hosting={backend.hosting}
            views={modelViewsQuery.data?.views || []}
          />

          <Card>
            <CardHeader>
              <CardTitle>{tr('raw_json')}</CardTitle>
            </CardHeader>
            <CardContent>
              <StructuredDataPreview value={backend} />
            </CardContent>
          </Card>
        </div>
      )}

      <AiBackendEditorDialog
        open={dialogOpen}
        backend={backend}
        onOpenChange={setDialogOpen}
        onSubmit={async (input) => {
          await updateMutation.mutateAsync(input)
        }}
      />
    </div>
  )
}
