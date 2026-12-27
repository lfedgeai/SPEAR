// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import { useMemo, useState } from 'react'
import { Link, useParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'
import { Trash2 } from 'lucide-react'
import { toast } from 'sonner'

import { deleteMcpServer, getMcpServer, type McpServer } from '@/api/mcp'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import McpEditDialog from '@/features/mcp/McpEditDialog'
import { formatMcpTransportLabel } from '@/features/mcp/mcpTransport'
import StructuredDataPreview from '@/features/shared/StructuredDataPreview'

export default function McpServerDetailPage() {
  const { t: tr } = useTranslation('mcp')
  const { serverId } = useParams()
  const id = serverId || ''

  const [editOpen, setEditOpen] = useState(false)

  const q = useQuery({
    queryKey: ['mcp-server', id],
    queryFn: () => getMcpServer(id),
    enabled: !!id,
    refetchInterval: 15_000,
  })

  const server: McpServer | null = useMemo(() => {
    if (!q.data?.success) return null
    if (!q.data.found) return null
    return q.data.server || null
  }, [q.data])

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-lg font-semibold">{server?.display_name || tr('mcp_server')}</div>
          <div className="text-sm text-[hsl(var(--muted-foreground))]">
            <Link to="/mcp" className="hover:underline">
              MCP
            </Link>
            <span className="mx-2">/</span>
            <span className="font-mono text-xs">{id}</span>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" onClick={() => q.refetch()}>{tr('refresh')} </Button>
          {/* Builtins are configured through task selection only. / 内建能力仅通过 Task 选择配置。 */}
          {server?.kind !== 'builtin' && <><Button
            variant="secondary"
            onClick={() => setEditOpen(true)}
            disabled={!server}
          >{tr('edit')} </Button>
          <Button
            variant="destructive"
            onClick={async () => {
              try {
                const resp = await deleteMcpServer(id)
                if (!resp.success) {
                  toast.error(resp.message || i18n.t('mcp:message_delete_failed'))
                  return
                }
                toast.success(i18n.t('mcp:message_deleted'))
                window.location.hash = '#/mcp'
              } catch (e: unknown) {
                toast.error((e as Error).message || i18n.t('mcp:message_delete_failed'))
              }
            }}
          >
            <Trash2 className="h-4 w-4" />{tr('delete')} </Button></>}
        </div>
      </div>

      {q.isLoading ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('loading')}</div>
      ) : q.isError ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('failed_to_load_mcp_server')} </div>
      ) : !q.data?.success ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">
          {q.data?.message || tr('failed_to_load_mcp_server')}
        </div>
      ) : !server ? (
        <div className="text-sm text-[hsl(var(--muted-foreground))]">{tr('not_found')}</div>
      ) : (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-3">
            <Card>
              <CardHeader>
                <CardTitle>{tr('summary')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2 text-sm">
                <div className="flex items-center justify-between">
                  <span className="text-[hsl(var(--muted-foreground))]">server_id</span>
                  <span className="font-mono text-xs">{server.server_id}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-[hsl(var(--muted-foreground))]">{tr('transport_372')}</span>
                  <span>{formatMcpTransportLabel(server.transport)}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-[hsl(var(--muted-foreground))]">updated_at_ms</span>
                  <span className="font-mono text-xs">{server.updated_at_ms || '-'}</span>
                </div>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>{server.kind === 'builtin' ? tr('built_in') : server.transport === 'streamable_http' ? 'HTTP' : i18n.t('mcp:message_stdio')}</CardTitle>
              </CardHeader>
              <CardContent className="space-y-2 text-sm">
                {server.kind === 'builtin' ? <p>{tr('provided_by_spearlet_enable_or_disable_this_capability_in_task_mcp_settings')}</p> : server.transport === 'streamable_http' ? (
                  <>
                    <div className="flex items-center justify-between">
                      <span className="text-[hsl(var(--muted-foreground))]">url</span>
                      <span className="font-mono text-xs">{server.http?.url || '-'}</span>
                    </div>
                    <div className="flex items-center justify-between">
                      <span className="text-[hsl(var(--muted-foreground))]">credential_ref</span>
                      <span className="font-mono text-xs">{server.http?.auth_ref || '-'}</span>
                    </div>
                    <div className="flex items-center justify-between">
                      <span className="text-[hsl(var(--muted-foreground))]">headers</span>
                      <span className="font-mono text-xs">
                        {Object.keys(server.http?.headers ?? {}).length || '-'}
                      </span>
                    </div>
                  </>
                ) : (
                  <>
                    <div className="flex items-center justify-between">
                      <span className="text-[hsl(var(--muted-foreground))]">command</span>
                      <span className="font-mono text-xs">{server.stdio?.command || '-'}</span>
                    </div>
                    <div className="flex items-center justify-between">
                      <span className="text-[hsl(var(--muted-foreground))]">cwd</span>
                      <span className="font-mono text-xs">{server.stdio?.cwd || '-'}</span>
                    </div>
                    <div className="flex items-center justify-between">
                      <span className="text-[hsl(var(--muted-foreground))]">args</span>
                      <span className="font-mono text-xs">
                        {(server.stdio?.args || []).join(',') || '-'}
                      </span>
                    </div>
                  </>
                )}
              </CardContent>
            </Card>
          </div>

          <Card>
            <CardHeader>
              <CardTitle>{tr('raw_json')}</CardTitle>
            </CardHeader>
            <CardContent>
              <StructuredDataPreview className="max-h-[620px]" value={server} />
            </CardContent>
          </Card>
        </div>
      )}

      <McpEditDialog
        open={editOpen}
        onOpenChange={setEditOpen}
        initial={server}
        onSaved={() => {
          q.refetch()
        }}
      />
    </div>
  )
}
