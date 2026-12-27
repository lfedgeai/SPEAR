// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { statusLabel, locale, i18n, useTranslation } from '../../i18n'
import { Link, useParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'
import { Copy } from 'lucide-react'
import { toast } from 'sonner'

import { getNodeCredentialSync, getNodeDetail } from '@/api/nodes'
import { Badge } from '@/components/ui/badge'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import StructuredDataPreview from '@/features/shared/StructuredDataPreview'

function formatTs(ts: number) {
  if (!ts) return '-'
  const d = new Date(ts * 1000)
  return d.toLocaleString(locale())
}

function formatMs(ts?: number | null) {
  if (!ts) return '-'
  return new Date(ts).toLocaleString(locale())
}

function StatusBadge({ status }: { status: string }) {
  useTranslation()
  const s = (status || '').toLowerCase()
  if (s === 'online' || s === 'active') return <Badge variant="success">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status || 'unknown')}</Badge>
}

function CredentialSyncBadge({ status }: { status: string }) {
  useTranslation()
  const s = (status || '').toLowerCase()
  if (s === 'ready') return <Badge variant="success">{statusLabel(status)}</Badge>
  if (s === 'syncing') return <Badge variant="secondary">{statusLabel(status)}</Badge>
  return <Badge variant="destructive">{statusLabel(status || 'unknown')}</Badge>
}

function CopyButton({ value }: { value: string }) {
  const { t: tr } = useTranslation('nodes')
  return (
    <Button
      variant="secondary"
      size="sm"
      onClick={async () => {
        await navigator.clipboard.writeText(value)
        toast.success(i18n.t('nodes:message_copied'))
      }}
    >
      <Copy className="h-4 w-4" />{tr('copy')} </Button>
  )
}

export default function NodeDetailPage() {
  const { t: tr } = useTranslation('nodes')
  const { uuid } = useParams()
  const id = uuid || ''

  const q = useQuery({
    queryKey: ['node-detail', id],
    queryFn: () => getNodeDetail(id),
    enabled: !!id,
    refetchInterval: 15_000,
  })
  const credentialSyncQuery = useQuery({
    queryKey: ['node-credential-sync', id],
    queryFn: () => getNodeCredentialSync(id),
    enabled: !!id,
    refetchInterval: 15_000,
  })

  const node = q.data?.node
  const resource = q.data?.resource
  const credentialSync = credentialSyncQuery.data?.monitoring?.credential_sync

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{node?.name || tr('node')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to="/nodes" className="hover:underline">{tr('nodes')} </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{id}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => q.refetch()}>{tr('refresh')} </Button>
          {id ? <CopyButton value={id} /> : null}
        </div>
      </div>

      {q.isLoading ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
      ) : q.isError ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_node_detail')} </div>
      ) : !q.data?.found ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('not_found')}</div>
      ) : (
        <div className="space-y-4">
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            <Card>
              <CardHeader>
                <CardTitle>{tr('summary')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('status')}</span>
                  <StatusBadge status={node?.status || ''} />
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('address')}</span>
                  <span>
                    {node?.ip_address}:{node?.port}
                  </span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('registered')}</span>
                  <span>{node?.registered_at ? formatTs(node.registered_at) : '-'}</span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('last_heartbeat')}</span>
                  <span>{node?.last_heartbeat ? formatTs(node.last_heartbeat) : '-'}</span>
                </div>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>{tr('resources')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2">
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">CPU</span>
                  <span>{resource?.cpu_usage_percent ?? '-'}%</span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('memory')}</span>
                  <span>{resource?.memory_usage_percent ?? '-'}%</span>
                </div>
                <div className="flex items-center justify-between text-sm">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('disk')}</span>
                  <span>{resource?.disk_usage_percent ?? '-'}%</span>
                </div>
              </CardContent>
            </Card>
          </div>

          <Card>
            <CardHeader>
              <CardTitle>{tr('credential_sync')}</CardTitle>
            </CardHeader>
            <CardContent className="space-y-2">
              {credentialSyncQuery.isLoading ? (
                <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
              ) : credentialSyncQuery.isError ? (
                <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_credential_sync_status')} </div>
              ) : !credentialSyncQuery.data?.success ? (
                <div className="text-sm text-[hsl(var(--muted-foreground))]">
                  {credentialSyncQuery.data?.message || tr('credential_sync_status_unavailable')}
                </div>
              ) : !credentialSync ? (
                <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('credential_sync_status_unavailable')} </div>
              ) : (
                <>
                  <div className="flex items-center justify-between text-sm">
                    <span className="text-[hsl(var(--muted-foreground))]">{tr('status')}</span>
                    <CredentialSyncBadge status={credentialSync.status} />
                  </div>
                  <div className="flex items-center justify-between text-sm">
                    <span className="text-[hsl(var(--muted-foreground))]">{tr('started')}</span>
                    <span>{credentialSync.started ? tr('yes') : tr('no')}</span>
                  </div>
                  <div className="flex items-center justify-between text-sm">
                    <span className="text-[hsl(var(--muted-foreground))]">{tr('watch_connected')}</span>
                    <span>{credentialSync.watch_connected ? tr('yes') : tr('no')}</span>
                  </div>
                  <div className="flex items-center justify-between text-sm">
                    <span className="text-[hsl(var(--muted-foreground))]">{tr('applied_revision')}</span>
                    <span>{credentialSync.applied_revision}</span>
                  </div>
                  <div className="flex items-center justify-between text-sm">
                    <span className="text-[hsl(var(--muted-foreground))]">{tr('local_credentials')}</span>
                    <span>{credentialSync.credential_count}</span>
                  </div>
                  <div className="flex items-center justify-between text-sm">
                    <span className="text-[hsl(var(--muted-foreground))]">{tr('last_success')}</span>
                    <span>{formatMs(credentialSync.last_success_at_ms)}</span>
                  </div>
                  <div className="flex items-start justify-between gap-4 text-sm">
                    <span className="text-[hsl(var(--muted-foreground))]">{tr('last_error')}</span>
                    <span className="max-w-[70%] text-right">
                      {credentialSync.last_error || '-'}
                    </span>
                  </div>
                </>
              )}
            </CardContent>
          </Card>

          <div className="flex items-center justify-between">
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('raw_json')}</div>
          </div>
          <StructuredDataPreview value={q.data} />
        </div>
      )}
    </div>
  )
}
