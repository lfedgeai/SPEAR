// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, i18n, useTranslation } from '../../i18n'
import { Link, useParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'
import { Copy } from 'lucide-react'
import { toast } from 'sonner'

import {
  listAiBackendPlacements,
  listAiBackends,
  listAiModelViews,
} from '@/api/ai-backends'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { getAiBackendProviderLabel } from '@/features/ai-backends/backendProfiles'
import StructuredDataPreview from '@/features/shared/StructuredDataPreview'

function StatusBadge({ status }: { status: 'available' | 'unavailable' }) {
  if (status === 'available') return <Badge variant="success">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status)}</Badge>
}

function CopyButton({ value }: { value: string }) {
  const { t: tr } = useTranslation('ai-models')
  return (
    <Button
      variant="secondary"
      size="sm"
      onClick={async () => {
        await navigator.clipboard.writeText(value)
        toast.success(i18n.t('ai-models:message_copied'))
      }}
    >
      <Copy className="h-4 w-4" />{tr('copy')} </Button>
  )
}

export default function AiModelDetailPage() {
  const { t: tr } = useTranslation('ai-models')
  const { hosting, provider, model } = useParams()
  const h = (hosting || '') as 'local' | 'remote' | ''
  const p = provider || ''
  const m = model || ''

  const viewsQuery = useQuery({
    queryKey: ['ai-model-detail', h, p, m],
    queryFn: async () => {
      const [viewsResp, backendsResp, placementsResp] = await Promise.all([
        listAiModelViews(),
        listAiBackends(),
        listAiBackendPlacements(),
      ])

      if (!viewsResp.success) {
        throw new Error(viewsResp.message || i18n.t('ai-models:message_failed_to_load_ai_model_views'))
      }
      if (!backendsResp.success) {
        throw new Error(backendsResp.message || i18n.t('ai-models:message_failed_to_load_ai_backends'))
      }
      if (!placementsResp.success) {
        throw new Error(placementsResp.message || i18n.t('ai-models:message_failed_to_load_ai_backend_placements'))
      }

      const view = (viewsResp.views || []).find(
        (item) =>
          item.provider_name === p &&
          item.model === m &&
          (!h || item.hosting === h),
      )

      return {
        view: view || null,
        backends: backendsResp.backends || [],
        placements: placementsResp.placements || [],
      }
    },
    enabled: !!p && !!m,
    refetchInterval: 15_000,
  })

  const view = viewsQuery.data?.view || null
  const backendsById = new Map((viewsQuery.data?.backends || []).map((backend) => [backend.backend_id, backend]))
  const placements = viewsQuery.data?.placements || []
  const title = view ? `${getAiBackendProviderLabel(view.provider_name)} / ${view.model}` : 'AI Model'

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{title}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to={`/ai-models/${encodeURIComponent(h || 'remote')}`} className="hover:underline">{tr('ai_models')} </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{h || '-'}</span>
            <span className="mx-2">/</span>
            <span className="text-xs">{getAiBackendProviderLabel(p)}</span>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{m}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => viewsQuery.refetch()}>{tr('refresh')} </Button>
          {view ? <CopyButton value={`${view.provider_name}:${view.model}`} /> : null}
        </div>
      </div>

      {viewsQuery.isLoading ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
      ) : viewsQuery.isError ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">
          {(viewsQuery.error as Error).message || tr('failed_to_load')}
        </div>
      ) : !view ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('not_found')}</div>
      ) : (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-3">
            <Card>
              <CardHeader>
                <CardTitle>{tr('summary')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('status')}</span>
                  <StatusBadge status={view.ready_nodes > 0 ? 'available' : 'unavailable'} />
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('ready')}</span>
                  <span>
                    {view.ready_nodes}/{view.total_nodes}
                  </span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('enabled')}</span>
                  <span>
                    {view.enabled_nodes}/{view.total_nodes}
                  </span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('hosting')}</span>
                  <span className="font-mono text-xs">{view.hosting}</span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('provider')}</span>
                  <span className="text-xs">{getAiBackendProviderLabel(view.provider_name)}</span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('model')}</span>
                  <span className="font-mono text-xs">{view.model}</span>
                </div>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>{tr('capabilities')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-3">
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('ops')}</div>
                  <div className="mt-1 flex flex-wrap gap-1">
                    {(view.operations || []).map((op) => (
                      <Badge key={op} variant="secondary">
                        {op}
                      </Badge>
                    ))}
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('transports')}</div>
                  <div className="mt-1 flex flex-wrap gap-1">
                    {(view.transports || []).map((t) => (
                      <Badge key={t} variant="secondary">
                        {t}
                      </Badge>
                    ))}
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('features')}</div>
                  <div className="mt-1 flex flex-wrap gap-1">
                    {(view.features || []).map((feature) => (
                      <Badge key={feature} variant="secondary">
                        {feature}
                      </Badge>
                    ))}
                  </div>
                </div>
                <div>
                  <div className="text-xs text-[hsl(var(--muted-foreground))]">{tr('backend_ids')}</div>
                  <div className="mt-1 flex flex-wrap gap-1">
                    {view.backend_ids.map((backendId) => (
                      <Badge key={backendId} variant="secondary">
                        {backendId}
                      </Badge>
                    ))}
                  </div>
                </div>
              </CardContent>
            </Card>
          </div>

          <Card>
            <CardHeader>
              <CardTitle>{tr('instances')}</CardTitle>
            </CardHeader>
            <CardContent>
              {view.instances && view.instances.length > 0 ? (
                <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
                  <table className="w-full text-sm">
                    <thead className="bg-[hsl(var(--muted))] text-left text-xs text-[hsl(var(--muted-foreground))]">
                      <tr>
                        <th className="px-3 py-2">{tr('node')}</th>
                        <th className="px-3 py-2">{tr('runtime')}</th>
                        <th className="px-3 py-2">{tr('backend_id')}</th>
                        <th className="px-3 py-2">{tr('kind')}</th>
                        <th className="px-3 py-2">{tr('placement')}</th>
                        <th className="px-3 py-2">{tr('backend_state')}</th>
                        <th className="px-3 py-2">{tr('weight')}</th>
                        <th className="px-3 py-2">{tr('priority')}</th>
                        <th className="px-3 py-2">{tr('endpoint')}</th>
                        <th className="px-3 py-2">{tr('runtime_backend')}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {view.instances.map((row, idx) => {
                        const backend = backendsById.get(row.backend_id)
                        const placement = placements.find(
                          (item) => item.backend_id === row.backend_id && item.node_uuid === row.node_uuid,
                        )
                        return (
                          <tr key={`${row.node_uuid}-${idx}`} className="border-t border-[hsl(var(--border))]">
                            <td className="px-3 py-2 font-mono text-xs">
                              <Link to={`/nodes/${encodeURIComponent(row.node_uuid)}`} className="hover:underline">
                                {row.node_uuid}
                              </Link>
                            </td>
                            <td className="px-3 py-2">
                              <Badge variant={row.available ? 'success' : 'secondary'}>
                                {row.runtime_status || tr('unspecified')}
                              </Badge>
                            </td>
                            <td className="px-3 py-2 font-mono text-xs">{row.backend_id}</td>
                            <td className="px-3 py-2 font-mono text-xs">{backend?.api_profile || '-'}</td>
                            <td className="px-3 py-2 font-mono text-xs">{row.placement_state}</td>
                            <td className="px-3 py-2 font-mono text-xs">{row.backend_state}</td>
                            <td className="px-3 py-2 font-mono text-xs">
                              {placement?.weight_override ?? backend?.spec?.weight ?? '-'}
                            </td>
                            <td className="px-3 py-2 font-mono text-xs">
                              {placement?.priority_override ?? backend?.spec?.priority ?? '-'}
                            </td>
                            <td className="px-3 py-2 font-mono text-xs">{row.endpoint || '-'}</td>
                            <td className="px-3 py-2 text-xs text-[hsl(var(--muted-foreground))]">
                              {row.runtime_backend_name || '-'}
                            </td>
                          </tr>
                        )
                      })}
                    </tbody>
                  </table>
                </div>
              ) : (
                <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('no_instances')}</div>
              )}
            </CardContent>
          </Card>

          <div className="flex items-center justify-between">
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('raw_json')}</div>
          </div>
          <StructuredDataPreview value={view} />
        </div>
      )}
    </div>
  )
}
