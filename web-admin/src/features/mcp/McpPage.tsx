// Localize display text only; identifiers and user content remain unchanged.
// 仅翻译展示文案，标识符与用户内容保持原样。
import { i18n, useTranslation } from '../../i18n'
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Plus, Search, Trash2 } from 'lucide-react'
import { useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import { deleteMcpServer, listMcpServers, type McpServer } from '@/api/mcp'
import { Button } from '@spear/web-ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@spear/web-ui/card'
import { Input } from '@spear/web-ui/input'
import McpEditDialog from '@/features/mcp/McpEditDialog'
import { formatMcpServerTarget, formatMcpTransportLabel } from '@/features/mcp/mcpTransport'
import { ListPagination } from '@/features/shared/ListPagination'
import { ListSummary } from '@/features/shared/ListSummary'
import { useListTotal } from '@/features/shared/useListTotal'

function errMsg(e: unknown) {
  if (e && typeof e === 'object' && 'message' in e) {
    const msg = (e as { message?: unknown }).message
    if (typeof msg === 'string' && msg) return msg
  }
  return i18n.t('mcp:message_request_failed')
}

export default function McpPage() {
  const { t: tr } = useTranslation('mcp')
  const navigate = useNavigate()
  const [queryText, setQueryText] = useState('')
  const [pageSize, setPageSize] = useState(20)
  const [page, setPage] = useState(1)
  const q = useQuery({
    queryKey: ['mcp-servers', queryText, pageSize, page],
    queryFn: () =>
      listMcpServers({
        q: queryText,
        limit: pageSize,
        offset: (page - 1) * pageSize,
      }),
    staleTime: 10_000,
  })
  const servers = q.data?.success ? (q.data.servers ?? []) : []
  const totalCount = q.data?.total_count ?? 0
  const overall = useListTotal(['mcp-servers'], async () => {
    const result = await listMcpServers({ limit: 1 })
    // A partial builtin-only catalog is not a complete server count.
    // 仅含内建能力的降级目录不能作为完整服务器总数。
    return result.success && !result.message ? result.total_count : undefined
  })
  const [editOpen, setEditOpen] = useState(false)
  const [editing, setEditing] = useState<McpServer | null>(null)

  async function onDelete(serverId: string) {
    try {
      const resp = await deleteMcpServer(serverId)
      if (!resp.success) {
        toast.error(resp.message || i18n.t('mcp:message_delete_failed'))
        return
      }
      toast.success(i18n.t('mcp:message_deleted'))
      await Promise.all([q.refetch(), overall.refetch()])
    } catch (e: unknown) {
      toast.error(errMsg(e) || i18n.t('mcp:message_delete_failed'))
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-lg font-semibold">{tr('mcp_servers')}</h1>
          <Button
            size="sm"
            onClick={() => {
              setEditing(null)
              setEditOpen(true)
            }}
          >
            <Plus className="h-4 w-4" />{tr('add')} </Button>
      </div>
      <ListSummary total={overall.data} loading={overall.isPending} error={overall.isError}
        scope={tr('shared:summary.scopes.mcp')} />
      <Card>
        <CardHeader><CardTitle>{tr('server_catalog')}</CardTitle></CardHeader>
        <CardContent>
          {q.data?.message ? (
            <div className="text-sm text-[hsl(var(--muted-foreground))]">{q.data.message}</div>
          ) : null}
          <div className="mb-4">
            <div className="relative w-full max-w-xl">
              <Search className="absolute left-2 top-2.5 h-4 w-4 text-[hsl(var(--muted-foreground))]" />
              <Input
                placeholder={tr('search_by_server_id_display_name_transport_or_target')}
                value={queryText}
                onChange={(event) => {
                  setQueryText(event.target.value)
                  setPage(1)
                }}
                className="pl-8"
              />
            </div>
          </div>
          <div className="overflow-auto rounded-[var(--radius)] border border-[hsl(var(--border))]">
            <table className="w-full text-sm">
              <thead className="bg-[hsl(var(--secondary))]">
                <tr className="text-left">
                  <th className="px-3 py-2">server_id</th>
                  <th className="px-3 py-2">{tr('display')}</th>
                  <th className="px-3 py-2">{tr('transport_372')}</th>
                  <th className="px-3 py-2">{tr('target')}</th>
                  <th className="px-3 py-2">{tr('actions')}</th>
                </tr>
              </thead>
              <tbody>
                {servers.map((s) => (
                  <tr
                    key={s.server_id}
                    className="cursor-pointer border-t border-[hsl(var(--border))] hover:bg-[hsl(var(--accent))]"
                    onClick={() => navigate(`/mcp/${encodeURIComponent(s.server_id)}`)}
                  >
                    <td className="px-3 py-2 font-mono text-xs">{s.server_id}</td>
                    <td className="px-3 py-2">{s.display_name || '-'}</td>
                    <td className="px-3 py-2">{formatMcpTransportLabel(s.transport)}</td>
                    <td className="px-3 py-2 font-mono text-xs">{formatMcpServerTarget(s)}</td>
                    <td className="px-3 py-2">
                      {/* Builtins are selectable per task, not editable servers. / 内建能力按 Task 选择，不可编辑。 */}
                      {s.kind === 'builtin' ? <span>{tr('managed_by_runtime')}</span> : <div className="flex items-center gap-2">
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={(e) => {
                            e.preventDefault()
                            e.stopPropagation()
                            setEditing(s)
                            setEditOpen(true)
                          }}
                        >{tr('quick_edit')} </Button>
                        <Button
                          variant="destructive"
                          size="sm"
                          onClick={(e) => {
                            e.preventDefault()
                            e.stopPropagation()
                            onDelete(s.server_id)
                          }}
                        >
                          <Trash2 className="h-4 w-4" />{tr('delete')} </Button>
                      </div>}
                    </td>
                  </tr>
                ))}
                {servers.length === 0 ? (
                  <tr>
                    <td
                      colSpan={5}
                      className="px-3 py-6 text-center text-sm text-[hsl(var(--muted-foreground))]"
                    >{tr('no_servers')} </td>
                  </tr>
                ) : null}
              </tbody>
            </table>
          </div>
          <ListPagination
            page={page}
            pageSize={pageSize}
            currentCount={servers.length}
            totalCount={totalCount}
            loading={q.isLoading}
            itemLabel="servers"
            onPageChange={setPage}
            onPageSizeChange={(nextPageSize) => {
              setPageSize(nextPageSize)
              setPage(1)
            }}
          />
        </CardContent>
      </Card>

      <McpEditDialog
        open={editOpen}
        onOpenChange={setEditOpen}
        initial={editing}
        onSaved={() => Promise.all([q.refetch(), overall.refetch()])}
      />
    </div>
  )
}
