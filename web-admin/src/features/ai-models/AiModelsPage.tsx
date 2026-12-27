// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, i18n, useTranslation } from '../../i18n'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Boxes, Search } from 'lucide-react'
import { useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import { listAiModelViews } from '@/api/ai-backends'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import { ListSummary } from '@/features/shared/ListSummary'
import { useListTotal } from '@/features/shared/useListTotal'

function StatusBadge({ status }: { status: 'available' | 'unavailable' }) {
  if (status === 'available') return <Badge variant="success">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status)}</Badge>
}

export default function AiModelsPage({ hosting }: { hosting: 'local' | 'remote' }) {
  const { t: tr } = useTranslation('ai-models')
  const navigate = useNavigate()
  const [q, setQ] = useState('')
  const [status, setStatus] = useState<'available' | 'unavailable' | ''>('')
  const [pageSize, setPageSize] = useState(20)
  const [page, setPage] = useState(1)

  const query = useQuery({
    queryKey: ['ai-models', hosting, q, status, pageSize, page],
    queryFn: () =>
      listAiModelViews({
        hosting,
        q: q || undefined,
        status: status || undefined,
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    refetchInterval: 15_000,
  })

  const rows = query.data?.views || []
  const overall = useListTotal(['ai-model-views', hosting], async () => {
    const result = await listAiModelViews({ hosting, limit: 1 })
    return result.success ? result.total_count : undefined
  })
  const total = query.data?.total_count || 0
  const totalPages = Math.max(1, Math.ceil(total / pageSize))
  const currentPage = Math.min(page, totalPages)
  const title = i18n.t('ai-models:format_ai_models_v0_v1', { v0: rows.length, v1: total })

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="text-lg font-semibold">{tr('ai_models')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            {hosting === 'local' ? tr('local') : tr('remote')} {tr('read_model')} </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => navigate('/ai-backends')}>
            <Boxes className="h-4 w-4" />{tr('open_ai_backends')} </Button>
          <Button
            variant="secondary"
            onClick={() => {
              Promise.all([query.refetch(), overall.refetch()])
                .then(() => toast.success(i18n.t('ai-models:message_refreshed')))
                .catch((e) => toast.error((e as Error).message))
            }}
          >{tr('refresh')} </Button>
        </div>
      </div>
      <ListSummary total={overall.data} loading={overall.isPending} error={overall.isError}
        scope={tr(hosting === 'local' ? 'shared:summary.scopes.localModels' : 'shared:summary.scopes.remoteModels')} />

      <Card>
        <CardHeader>
          <CardTitle>{title}</CardTitle>
        </CardHeader>
        <CardContent>
          <div className="mb-3 flex items-center gap-2">
            <div className="relative w-full max-w-md">
              <Search className="absolute left-2 top-2.5 h-4 w-4 text-[hsl(var(--muted-foreground))]" />
              <Input
                placeholder={tr('search_provider_model')}
                value={q}
                onChange={(e) => {
                  setQ(e.target.value)
                  setPage(1)
                }}
                className="pl-8"
              />
            </div>
            <select
              className="h-9 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={status}
              onChange={(e) => {
                setStatus(e.target.value as typeof status)
                setPage(1)
              }}
              aria-label={tr('status')}
            >
              <option value="">{tr('all')}</option>
              <option value="available">{tr('available')}</option>
              <option value="unavailable">{tr('unavailable')}</option>
            </select>
            <select
              className="h-9 rounded-[calc(var(--radius)-4px)] border border-[hsl(var(--input))] bg-[hsl(var(--background))] px-3 text-sm"
              value={String(pageSize)}
              onChange={(e) => {
                setPageSize(Number(e.target.value))
                setPage(1)
              }}
              aria-label={tr('page_size')}
            >
              <option value="10">{tr('10_page')}</option>
              <option value="20">{tr('20_page')}</option>
              <option value="50">{tr('50_page')}</option>
              <option value="100">{tr('100_page')}</option>
            </select>
          </div>

          {query.isError ? (
            <div className="text-sm text-[hsl(var(--destructive))]">
              {(query.error as Error).message}
            </div>
          ) : null}

          <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
            <table className="w-full text-sm">
              <thead className="bg-[hsl(var(--secondary))]">
                <tr className="text-left">
                  <th className="px-3 py-2">{tr('provider')}</th>
                  <th className="px-3 py-2">{tr('model')}</th>
                  <th className="px-3 py-2">{tr('ops')}</th>
                  <th className="px-3 py-2">{tr('transports')}</th>
                  <th className="px-3 py-2">{tr('available_204')}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((m) => (
                  <tr
                    key={`${m.hosting}::${m.provider_name}::${m.model}`}
                    className="cursor-pointer border-t border-[hsl(var(--border))] hover:bg-[hsl(var(--accent))]"
                    onClick={() => {
                      navigate(
                        `/ai-models/${encodeURIComponent(hosting)}/${encodeURIComponent(
                          m.provider_name,
                        )}/${encodeURIComponent(m.model)}`,
                      )
                    }}
                  >
                    <td className="px-3 py-2 font-medium">{m.provider_name}</td>
                    <td className="px-3 py-2 font-mono text-xs">{m.model}</td>
                    <td className="px-3 py-2">
                      <div className="flex flex-wrap gap-1">
                        {(m.operations || []).slice(0, 6).map((op) => (
                          <Badge key={op} variant="secondary">
                            {op}
                          </Badge>
                        ))}
                        {(m.operations || []).length > 6 ? (
                          <Badge variant="secondary">...</Badge>
                        ) : null}
                      </div>
                    </td>
                    <td className="px-3 py-2">
                      <div className="flex flex-wrap gap-1">
                        {(m.transports || []).map((t) => (
                          <Badge key={t} variant="secondary">
                            {t}
                          </Badge>
                        ))}
                      </div>
                    </td>
                    <td className="px-3 py-2">
                      <div className="flex items-center gap-2">
                        <StatusBadge
                          status={m.ready_nodes > 0 ? 'available' : 'unavailable'}
                        />
                        <span className="text-[hsl(var(--muted-foreground))]">
                          {m.ready_nodes}/{m.total_nodes}
                        </span>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {total > pageSize ? (
            <div className="mt-3 flex items-center justify-between gap-3 text-sm">
              <div className="text-[hsl(var(--muted-foreground))]">{tr('page')} {currentPage} / {totalPages} {tr('in')} {hosting} ({total} {tr('matched')} </div>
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

      <Card>
        <CardHeader>
          <CardTitle>{tr('control_plane')}</CardTitle>
        </CardHeader>
        <CardContent className="flex flex-col gap-3 md:flex-row md:items-center md:justify-between">
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('ai_models_is_now_a_read_only_aggregate_view_create_edit_place_enable_disabl')} </div>
          <div className="flex items-center gap-2">
            <Button variant="secondary" onClick={() => navigate('/ai-backends')}>{tr('open_ai_backends')} </Button>
            {hosting === 'remote' ? (
              <Button variant="secondary" onClick={() => navigate('/credentials')}>{tr('open_credentials')} </Button>
            ) : null}
          </div>
        </CardContent>
      </Card>
    </div>
  )
}
