// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, i18n, locale, useTranslation } from '../../i18n'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Search, Server } from 'lucide-react'
import { useNavigate } from 'react-router-dom'

import { listNodes } from '@/api/nodes'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import { ListPagination } from '@/features/shared/ListPagination'
import { ListSummary } from '@/features/shared/ListSummary'
import { useListTotal } from '@/features/shared/useListTotal'
import { cn } from '@/lib/utils'

function formatTs(ts: number) {
  if (!ts) return '-'
  const d = new Date(ts * 1000)
  return d.toLocaleString(locale())
}

function ageSeconds(ts: number) {
  if (!ts) return null
  const now = Date.now() / 1000
  return Math.max(0, Math.floor(now - ts))
}

function StatusBadge({ status }: { status: string }) {
  useTranslation()
  const s = (status || '').toLowerCase()
  if (s === 'online' || s === 'active') return <Badge variant="success">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status || 'unknown')}</Badge>
}

export default function NodesPage() {
  const { t: tr } = useTranslation('nodes')
  const navigate = useNavigate()
  const [q, setQ] = useState('')
  const [pageSize, setPageSize] = useState(20)
  const [page, setPage] = useState(1)

  const nodesQuery = useQuery({
    queryKey: ['nodes', q, pageSize, page],
    queryFn: () =>
      listNodes({
        q,
        sort_by: 'last_heartbeat',
        order: 'desc',
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    refetchInterval: 15_000,
  })

  const rows = nodesQuery.data?.nodes || []
  const overall = useListTotal(['nodes'], async () => (await listNodes({ limit: 1 })).total_count)
  const total = nodesQuery.data?.total_count ?? 0
  const currentPage = Math.max(1, Math.min(page, Math.ceil(Math.max(total, 1) / pageSize)))
  const title = i18n.t('nodes:format_nodes_v0_v1', { v0: rows.length, v1: total })

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="text-lg font-semibold">{tr('nodes')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('registered_nodes')} </div>
        </div>
        <Button variant="secondary" onClick={() => Promise.all([nodesQuery.refetch(), overall.refetch()])}>{tr('refresh')} </Button>
      </div>
      <ListSummary total={overall.data} loading={overall.isPending} error={overall.isError}
        scope={tr('shared:summary.scopes.nodes')} />

      <Card>
        <CardHeader>
          <CardTitle>{title}</CardTitle>
        </CardHeader>
        <CardContent>
          <div className="mb-3 flex items-center gap-2">
            <div className="relative w-full max-w-md">
              <Search className="absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[hsl(var(--muted-foreground))]" />
              <Input
                value={q}
                onChange={(e) => {
                  setQ(e.target.value)
                  setPage(1)
                }}
                placeholder={tr('search_uuid_ip_name_metadata')}
                className="pl-9"
              />
            </div>
            <div className="ml-auto text-xs text-[hsl(var(--muted-foreground))]">{tr('auto_refresh_15s')} </div>
          </div>

          <div className="overflow-x-auto overflow-y-hidden rounded-[var(--radius)] border border-[hsl(var(--border))] bg-[hsl(var(--background))]">
            <div className="min-w-[880px]">
              <div className="grid grid-cols-12 border-b border-[hsl(var(--border))] bg-[hsl(var(--muted))] px-3 py-2 text-xs font-medium text-[hsl(var(--muted-foreground))]">
                <div className="col-span-4">{tr('name_uuid')}</div>
                <div className="col-span-2">{tr('status')}</div>
                <div className="col-span-3">{tr('last_heartbeat')}</div>
                <div className="col-span-3">{tr('address')}</div>
              </div>

              {rows.length === 0 ? (
                <div className="p-6 text-sm text-[hsl(var(--muted-foreground))]">
                  {nodesQuery.isLoading
                    ? tr('loading_222')
                    : nodesQuery.isError
                      ? tr('failed_to_load_nodes')
                      : tr('no_nodes')}
                </div>
              ) : (
                <div className="max-h-[560px] overflow-auto">
                  {rows.map((n) => {
                    const age = ageSeconds(n.last_heartbeat)
                    return (
                      <button
                        key={n.uuid}
                        type="button"
                        onClick={() => {
                          navigate(`/nodes/${encodeURIComponent(n.uuid)}`)
                        }}
                        className={cn(
                          'grid w-full grid-cols-12 items-center gap-2 px-3 py-2 text-left text-sm hover:bg-[hsl(var(--accent))]',
                          'border-b border-[hsl(var(--border))] last:border-b-0',
                        )}
                      >
                        <div className="col-span-4 min-w-0">
                          <div className="flex items-center gap-2">
                            <Server className="h-4 w-4 text-[hsl(var(--muted-foreground))]" />
                            <div className="truncate font-medium">{n.name || '-'}</div>
                          </div>
                          <div className="mt-1 truncate text-xs text-[hsl(var(--muted-foreground))]">
                            {n.uuid}
                          </div>
                        </div>
                        <div className="col-span-2">
                          <StatusBadge status={n.status} />
                        </div>
                        <div className="col-span-3">
                          <div className="text-sm">{formatTs(n.last_heartbeat)}</div>
                          <div className="text-xs text-[hsl(var(--muted-foreground))]">
                            {age === null ? '-' : i18n.t('nodes:format_v0_s_ago', { v0: age })}
                          </div>
                        </div>
                        <div className="col-span-3 text-sm text-[hsl(var(--muted-foreground))]">
                          {n.ip_address}:{n.port}
                        </div>
                      </button>
                    )
                  })}
                </div>
              )}
            </div>
          </div>
          <ListPagination
            page={currentPage}
            pageSize={pageSize}
            currentCount={rows.length}
            totalCount={total}
            loading={nodesQuery.isLoading}
            itemLabel="nodes"
            onPageChange={setPage}
            onPageSizeChange={(nextPageSize) => {
              setPageSize(nextPageSize)
              setPage(1)
            }}
          />
        </CardContent>
      </Card>
    </div>
  )
}
